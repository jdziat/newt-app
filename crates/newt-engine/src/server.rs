//! Embedded OpenAI-compatible HTTP server backed directly by the in-process `Engine`.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::oneshot;

use crate::Engine;
use crate::types::{ChatMessage, ChatStreamRequest, EngineError};

#[derive(Clone)]
struct ServerState {
    engine: Arc<dyn Engine>,
    model_label: String,
    logs: Arc<Mutex<VecDeque<String>>>,
}

impl ServerState {
    fn log(&self, line: impl Into<String>) {
        if let Ok(mut guard) = self.logs.lock() {
            if guard.len() >= 256 {
                guard.pop_front();
            }
            guard.push_back(line.into());
        }
    }
}

#[derive(Deserialize)]
struct OaiMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct OaiChatRequest {
    #[serde(default)]
    model: Option<String>,
    messages: Vec<OaiMessage>,
    #[serde(default = "default_temp")]
    temperature: f32,
    #[serde(default = "default_max_tokens")]
    max_tokens: i32,
    #[serde(default)]
    stream: bool,
}

fn default_temp() -> f32 {
    0.7
}

fn default_max_tokens() -> i32 {
    1024
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    model: String,
    backend: String,
}

pub struct EmbeddedServer {
    pub host: String,
    pub port: u16,
    pub model_label: String,
    shutdown: Option<oneshot::Sender<()>>,
    logs: Arc<Mutex<VecDeque<String>>>,
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl EmbeddedServer {
    pub fn start(
        engine: Arc<dyn Engine>,
        host: &str,
        port: u16,
        model_label: String,
    ) -> Result<Self, EngineError> {
        let addr: SocketAddr = format!("{host}:{port}")
            .parse()
            .map_err(|e| EngineError::InvalidArg(format!("invalid bind address: {e}")))?;

        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(256)));
        let state = ServerState {
            engine,
            model_label: model_label.clone(),
            logs: Arc::clone(&logs),
        };
        state.log(format!(
            "Starting embedded Newt HTTP server on http://{addr}"
        ));

        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<u16, String>>(1);
        let (stop_tx, stop_rx) = oneshot::channel::<()>();

        let thread = std::thread::Builder::new()
            .name("newt-http-server".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                rt.block_on(async move {
                    let listener = match tokio::net::TcpListener::bind(addr).await {
                        Ok(l) => l,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };
                    let bound_port = listener
                        .local_addr()
                        .map(|a| a.port())
                        .unwrap_or(addr.port());
                    let _ = ready_tx.send(Ok(bound_port));

                    let app = Router::new()
                        .route("/health", get(handle_health))
                        .route("/v1/models", get(handle_models))
                        .route("/v1/chat/completions", post(handle_chat_completions))
                        .with_state(state.clone());

                    let _ = axum::serve(listener, app)
                        .with_graceful_shutdown(async move {
                            let _ = stop_rx.await;
                        })
                        .await;
                    state.log("Embedded Newt HTTP server stopped");
                });
            })
            .map_err(|e| EngineError::Failed(e.to_string()))?;

        let bound_port = ready_rx
            .recv()
            .map_err(|e| EngineError::Failed(e.to_string()))?
            .map_err(EngineError::Failed)?;

        Ok(Self {
            host: host.to_string(),
            port: bound_port,
            model_label,
            shutdown: Some(stop_tx),
            logs,
            _thread: Some(thread),
        })
    }

    pub fn url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }

    pub fn recent_logs(&self, max_lines: usize) -> Vec<String> {
        self.logs
            .lock()
            .map(|g| g.iter().rev().take(max_lines).rev().cloned().collect())
            .unwrap_or_default()
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self._thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for EmbeddedServer {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn handle_health(State(st): State<ServerState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        model: st.model_label.clone(),
        backend: st.engine.backend_label(),
    })
}

async fn handle_models(State(st): State<ServerState>) -> Json<serde_json::Value> {
    let created = unix_ts();
    Json(json!({
        "object": "list",
        "data": [{
            "id": st.model_label,
            "object": "model",
            "created": created,
            "owned_by": "newt"
        }]
    }))
}

async fn handle_chat_completions(
    State(st): State<ServerState>,
    Json(body): Json<OaiChatRequest>,
) -> axum::response::Response {
    let model = body.model.unwrap_or_else(|| st.model_label.clone());
    st.log(format!(
        "POST /v1/chat/completions model={model} stream={} msgs={}",
        body.stream,
        body.messages.len()
    ));

    let req = ChatStreamRequest {
        messages: body
            .messages
            .into_iter()
            .map(|m| ChatMessage {
                role: m.role,
                content: m.content,
                thinking: String::new(),
                tok_per_sec: 0.0,
                completion_tokens: 0,
                elapsed_sec: 0.0,
            })
            .collect(),
        temperature: body.temperature,
        max_tokens: body.max_tokens,
        ..Default::default()
    };

    if body.stream {
        let (tx, rx) =
            tokio::sync::mpsc::unbounded_channel::<Result<Event, std::convert::Infallible>>();
        let engine = Arc::clone(&st.engine);
        let model_id = model.clone();
        let created = unix_ts();

        tokio::task::spawn_blocking(move || {
            let mut on_tok = |delta: crate::types::TokenDelta| {
                let chunk = if delta.is_reasoning {
                    json!({
                        "id": format!("chatcmpl-{created}"),
                        "object": "chat.completion.chunk",
                        "created": created,
                        "model": model_id,
                        "choices": [{
                            "index": 0,
                            "delta": { "reasoning_content": delta.text },
                            "finish_reason": null
                        }]
                    })
                } else {
                    json!({
                        "id": format!("chatcmpl-{created}"),
                        "object": "chat.completion.chunk",
                        "created": created,
                        "model": model_id,
                        "choices": [{
                            "index": 0,
                            "delta": { "content": delta.text },
                            "finish_reason": null
                        }]
                    })
                };
                let _ = tx.send(Ok(Event::default().data(chunk.to_string())));
            };
            let _ = engine.stream_chat(&req, &mut on_tok);
            let done_chunk = json!({
                "id": format!("chatcmpl-{created}"),
                "object": "chat.completion.chunk",
                "created": created,
                "model": model_id,
                "choices": [{
                    "index": 0,
                    "delta": {},
                    "finish_reason": "stop"
                }]
            });
            let _ = tx.send(Ok(Event::default().data(done_chunk.to_string())));
            let _ = tx.send(Ok(Event::default().data("[DONE]")));
        });

        let stream = async_stream_from_rx(rx);
        Sse::new(stream)
            .keep_alive(KeepAlive::default())
            .into_response()
    } else {
        let engine = Arc::clone(&st.engine);
        let res = tokio::task::spawn_blocking(move || {
            let mut sink = |_d| {};
            engine.stream_chat(&req, &mut sink)
        })
        .await;

        match res {
            Ok(Ok(out)) if out.ok => {
                let created = unix_ts();
                Json(json!({
                    "id": format!("chatcmpl-{created}"),
                    "object": "chat.completion",
                    "created": created,
                    "model": model,
                    "choices": [{
                        "index": 0,
                        "message": {
                            "role": "assistant",
                            "content": out.content,
                            "reasoning_content": out.thinking
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": {
                        "prompt_tokens": out.prompt_tokens,
                        "completion_tokens": out.completion_tokens,
                        "total_tokens": out.prompt_tokens + u64::from(out.completion_tokens)
                    }
                }))
                .into_response()
            }
            Ok(Ok(out)) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": out.error })),
            )
                .into_response(),
            Ok(Err(e)) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        }
    }
}

fn async_stream_from_rx(
    rx: tokio::sync::mpsc::UnboundedReceiver<Result<Event, std::convert::Infallible>>,
) -> impl futures_core::Stream<Item = Result<Event, std::convert::Infallible>> {
    struct RxStream(tokio::sync::mpsc::UnboundedReceiver<Result<Event, std::convert::Infallible>>);
    impl futures_core::Stream for RxStream {
        type Item = Result<Event, std::convert::Infallible>;
        fn poll_next(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<Self::Item>> {
            self.0.poll_recv(cx)
        }
    }
    RxStream(rx)
}

fn unix_ts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
