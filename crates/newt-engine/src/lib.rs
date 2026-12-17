//! Safe Rust engine abstraction over `newt-sys` plus `MockEngine`, HF Hub client, and embedded HTTP server.

pub mod hf;
pub mod mock;
#[cfg(feature = "native")]
pub mod real;
pub mod server;
pub mod types;

use std::sync::Arc;

pub use mock::MockEngine;
#[cfg(feature = "native")]
pub use real::RealEngine;
pub use server::EmbeddedServer;
pub use types::*;

pub trait Engine: Send + Sync {
    fn backend_label(&self) -> String;
    fn detect_hardware(&self) -> Result<HardwareInfo, EngineError>;
    fn discover_models(
        &self,
        extra_dirs: &[String],
        include_default_dirs: bool,
    ) -> Result<Vec<LocalModel>, EngineError>;
    fn check_model_fit(
        &self,
        path: &str,
        target_ctx: u32,
        try_llama_fit: bool,
    ) -> Result<ModelFitReport, EngineError>;
    fn estimate_fit_from_size(
        &self,
        file_bytes: u64,
        target_ctx: u32,
    ) -> Result<ModelFitReport, EngineError>;
    fn builtin_catalog(&self) -> Result<Vec<CatalogEntry>, EngineError>;
    fn resolve_alias(&self, spec: &str) -> String;
    fn remove_model(&self, path: &str) -> Result<RemoveModelResult, EngineError>;

    fn inspect_gguf(&self, path: &str, scan_weights: bool) -> Result<GgufInspection, EngineError>;
    fn repair_gguf(
        &self,
        path: &str,
        opts: &GgufRepairOptions,
    ) -> Result<GgufRepairResult, EngineError>;
    fn builtin_chat_template(&self, preset: &str) -> String;

    fn load_config(&self, path_override: Option<&str>) -> Result<NewtConfig, EngineError>;
    fn save_config(&self, cfg: &NewtConfig, path_override: Option<&str>)
    -> Result<(), EngineError>;
    fn dirs(&self) -> Result<NewtDirs, EngineError>;
    fn list_external_servers(
        &self,
        probe_health: bool,
    ) -> Result<Vec<ExternalServerRecord>, EngineError>;
    fn stop_external_server(&self, pid: i64) -> Result<(), EngineError>;

    fn load_session(&self, model_path: &str, params: &SessionLoadParams)
    -> Result<(), EngineError>;
    fn unload_session(&self);
    fn loaded_model_path(&self) -> Option<String>;
    fn cancel_chat(&self);
    fn stream_chat(
        &self,
        req: &ChatStreamRequest,
        on_token: &mut dyn FnMut(TokenDelta),
    ) -> Result<ChatStreamResult, EngineError>;
    fn bench_session(&self, n_prompt: u32, n_gen: u32) -> Result<BenchResult, EngineError>;

    fn recent_logs(&self, max_lines: usize) -> Vec<String>;
}

/// Creates the native `RealEngine` when compiled with `feature = "native"`, falling back to `MockEngine` otherwise.
pub fn create_default_engine() -> Result<Arc<dyn Engine>, EngineError> {
    #[cfg(feature = "native")]
    {
        Ok(Arc::new(RealEngine::new()?))
    }
    #[cfg(not(feature = "native"))]
    {
        Ok(Arc::new(MockEngine::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_engine_reports_hardware_and_streams_chat() {
        let engine = MockEngine::default();
        let hw = engine.detect_hardware().expect("mock hardware");
        assert_eq!(hw.devices.len(), 1);
        assert!(hw.total_vram > 0);

        let mut tokens = Vec::new();
        let res = engine
            .stream_chat(
                &ChatStreamRequest {
                    messages: vec![ChatMessage {
                        role: "user".into(),
                        content: "ping".into(),
                        thinking: String::new(),
                        tok_per_sec: 0.0,
                        completion_tokens: 0,
                        elapsed_sec: 0.0,
                    }],
                    ..Default::default()
                },
                &mut |d| tokens.push(d),
            )
            .expect("stream chat");
        assert!(res.ok);
        assert!(!tokens.is_empty());
        assert!(tokens.iter().any(|t| t.is_reasoning));
        assert!(tokens.iter().any(|t| !t.is_reasoning));
    }

    #[test]
    fn embedded_server_serves_health_models_and_chat() {
        let engine: Arc<dyn Engine> = Arc::new(MockEngine::default());
        let mut srv =
            EmbeddedServer::start(Arc::clone(&engine), "127.0.0.1", 0, "mock-qwen3".into())
                .expect("start embedded server");
        let base = srv.url();

        let health: serde_json::Value = ureq::get(&format!("{base}/health"))
            .call()
            .expect("GET /health")
            .body_mut()
            .read_json()
            .expect("health json");
        assert_eq!(health["status"], "ok");
        assert_eq!(health["model"], "mock-qwen3");

        let chat: serde_json::Value = ureq::post(&format!("{base}/v1/chat/completions"))
            .send_json(serde_json::json!({
                "model": "mock-qwen3",
                "messages": [{"role": "user", "content": "hello"}],
                "stream": false
            }))
            .expect("POST /v1/chat/completions")
            .body_mut()
            .read_json()
            .expect("chat json");
        let reply = chat["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("");
        assert!(reply.contains("hello"));

        srv.stop();
    }

    #[cfg(feature = "native")]
    #[test]
    fn native_engine_detects_real_hardware_and_inspects_gguf() {
        let engine = RealEngine::new().expect("real engine init");
        let hw = engine.detect_hardware().expect("detect_hardware");
        eprintln!(
            "DETECTED HW: os={} arch={} backend={} unified={} vram={}/{} devices={:?}",
            hw.os_name,
            hw.arch_name,
            hw.backend_summary,
            hw.unified_memory,
            format_bytes(hw.free_vram),
            format_bytes(hw.total_vram),
            hw.devices
                .iter()
                .map(|d| format!(
                    "{} ({}, {})",
                    d.name,
                    d.device_type,
                    format_bytes(d.memory_total)
                ))
                .collect::<Vec<_>>()
        );
        assert!(hw.cpu_threads > 0);
        assert!(hw.host_ram_total > 0);
        assert!(!hw.backend_summary.is_empty());

        let catalog = engine.builtin_catalog().expect("catalog");
        assert!(!catalog.is_empty());

        // Inspect a synthetic broken GGUF file in temp dir: must NEVER crash, must flag magic error.
        let tmp = std::env::temp_dir().join("newt_app_test_bad.gguf");
        std::fs::write(&tmp, b"NOT_A_GGUF_FILE").expect("write bad gguf");
        let insp = engine
            .inspect_gguf(&tmp.to_string_lossy(), false)
            .expect("inspect_gguf");
        let _ = std::fs::remove_file(&tmp);
        assert!(!insp.magic_ok);
        assert!(!insp.valid);
        assert!(!insp.issues.is_empty());

        if let Ok(model_path) = std::env::var("NEWT_TEST_MODEL") {
            if !model_path.is_empty() && std::path::Path::new(&model_path).exists() {
                let good = engine
                    .inspect_gguf(&model_path, false)
                    .expect("inspect real gguf");
                assert!(good.magic_ok);
                engine
                    .load_session(
                        &model_path,
                        &SessionLoadParams {
                            n_ctx: 1024,
                            n_gpu_layers: 999,
                            flash_attn: -1,
                            n_threads: 4,
                        },
                    )
                    .expect("load real model");
                let mut streamed = String::new();
                let res = engine
                    .stream_chat(
                        &ChatStreamRequest {
                            messages: vec![ChatMessage {
                                role: "user".into(),
                                content: "Say hello in three words.".into(),
                                thinking: String::new(),
                                tok_per_sec: 0.0,
                                completion_tokens: 0,
                                elapsed_sec: 0.0,
                            }],
                            temperature: 0.2,
                            top_p: 0.9,
                            min_p: 0.05,
                            max_tokens: 32,
                            enable_thinking: false,
                        },
                        &mut |d| streamed.push_str(&d.text),
                    )
                    .expect("real stream_chat");
                eprintln!(
                    "REAL CHAT: ok={} tok={} tps={:.1} out={:?}",
                    res.ok, res.completion_tokens, res.tok_per_sec, streamed
                );
                assert!(res.ok);
                assert!(res.completion_tokens > 0);

                let bench = engine.bench_session(64, 16).expect("real bench");
                eprintln!(
                    "REAL BENCH: ok={} pp={:.1} tg={:.1}",
                    bench.ok, bench.pp_tps, bench.tg_tps
                );
                assert!(bench.ok);
                assert!(bench.tg_tps > 0.0);

                engine.unload_session();
            }
        }
    }
}
