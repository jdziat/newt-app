//! Background worker bridge so C++ FFI, inference, GGUF repair, and HF downloads never block Bevy's UI thread.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};
use newt_engine::{
    BenchResult, CatalogEntry, ChatStreamRequest, ChatStreamResult, Engine, ExternalServerRecord,
    GgufInspection, GgufRepairOptions, GgufRepairResult, HardwareInfo, HfGgufFile, HfModelSummary,
    LocalModel, ModelFitReport, NewtConfig, NewtDirs, PullProgress, RemoveModelResult,
    SessionLoadParams, TokenDelta, hf,
};

#[derive(Debug)]
pub enum WorkerEvent {
    Bootstrap {
        hardware: Result<HardwareInfo, String>,
        models: Result<Vec<LocalModel>, String>,
        catalog: Result<Vec<CatalogEntry>, String>,
        config: NewtConfig,
        dirs: NewtDirs,
    },
    ModelsRefreshed {
        hardware: Result<HardwareInfo, String>,
        models: Result<Vec<LocalModel>, String>,
    },
    ExactFitDone {
        path: String,
        result: Result<ModelFitReport, String>,
    },
    ModelLoaded {
        path: String,
        result: Result<(), String>,
    },
    ChatToken {
        tab_id: u64,
        delta: TokenDelta,
    },
    ChatFinished {
        tab_id: u64,
        result: Result<ChatStreamResult, String>,
    },
    BenchFinished {
        path: String,
        result: Result<BenchResult, String>,
    },
    ModelRemoved {
        path: String,
        result: Result<RemoveModelResult, String>,
    },
    HfSearchDone {
        query: String,
        result: Result<Vec<HfModelSummary>, String>,
    },
    HfRepoFilesDone {
        repo_id: String,
        result: Result<Vec<HfGgufFile>, String>,
    },
    PullUpdated {
        id: u64,
        progress: PullProgress,
    },
    PullFinished {
        id: u64,
        repo_id: String,
        filename: String,
        result: Result<PathBuf, String>,
    },
    GgufInspected {
        result: Result<GgufInspection, String>,
    },
    GgufRepaired {
        path: String,
        result: Result<GgufRepairResult, String>,
    },
    ExternalServersRefreshed {
        result: Result<Vec<ExternalServerRecord>, String>,
    },
    ExternalServerStopped {
        pid: i64,
        result: Result<(), String>,
    },
}

pub struct WorkerBridge {
    engine: Arc<dyn Engine>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl WorkerBridge {
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        let (tx, rx) = unbounded();
        Self { engine, tx, rx }
    }

    pub fn drain(&self) -> Vec<WorkerEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn spawn_bootstrap(&self) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-bootstrap".into())
            .spawn(move || {
                let config = engine.load_config(None).unwrap_or_default();
                let dirs = engine.dirs().unwrap_or_default();
                let hardware = engine.detect_hardware().map_err(|e| e.to_string());
                let models = engine
                    .discover_models(&config.extra_dirs, true)
                    .map_err(|e| e.to_string());
                let catalog = engine.builtin_catalog().map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::Bootstrap {
                    hardware,
                    models,
                    catalog,
                    config,
                    dirs,
                });
            });
    }

    pub fn spawn_refresh_models(&self, extra_dirs: Vec<String>) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-scan".into())
            .spawn(move || {
                let hardware = engine.detect_hardware().map_err(|e| e.to_string());
                let models = engine
                    .discover_models(&extra_dirs, true)
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ModelsRefreshed { hardware, models });
            });
    }

    pub fn spawn_exact_fit(&self, path: String, target_ctx: u32) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-fit".into())
            .spawn(move || {
                let result = engine
                    .check_model_fit(&path, target_ctx, true)
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ExactFitDone { path, result });
            });
    }

    pub fn spawn_load_model(&self, path: String, params: SessionLoadParams) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-load".into())
            .spawn(move || {
                let result = engine
                    .load_session(&path, &params)
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ModelLoaded { path, result });
            });
    }

    pub fn spawn_stream_chat(&self, tab_id: u64, req: ChatStreamRequest) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-chat".into())
            .spawn(move || {
                let mut on_delta = |delta: TokenDelta| {
                    let _ = tx.send(WorkerEvent::ChatToken { tab_id, delta });
                };
                let result = engine
                    .stream_chat(&req, &mut on_delta)
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ChatFinished { tab_id, result });
            });
    }

    pub fn spawn_bench(&self, path: String, params: SessionLoadParams) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-bench".into())
            .spawn(move || {
                let need_load = engine.loaded_model_path().as_deref() != Some(path.as_str());
                let result = if need_load {
                    match engine.load_session(&path, &params) {
                        Ok(()) => engine.bench_session(128, 32).map_err(|e| e.to_string()),
                        Err(e) => Err(e.to_string()),
                    }
                } else {
                    engine.bench_session(128, 32).map_err(|e| e.to_string())
                };
                let _ = tx.send(WorkerEvent::BenchFinished { path, result });
            });
    }

    pub fn spawn_remove_model(&self, path: String) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-rm".into())
            .spawn(move || {
                let result = engine.remove_model(&path).map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ModelRemoved { path, result });
            });
    }

    pub fn spawn_hf_search(&self, query: String) {
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-hf-search".into())
            .spawn(move || {
                let result = hf::search_hf_models(&query, 24).map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::HfSearchDone { query, result });
            });
    }

    pub fn spawn_hf_repo_files(&self, repo_id: String) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-hf-files".into())
            .spawn(move || {
                let result =
                    hf::list_hf_ggufs(&repo_id, engine.as_ref()).map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::HfRepoFilesDone { repo_id, result });
            });
    }

    pub fn spawn_hf_pull(
        &self,
        id: u64,
        repo_id: String,
        filename: String,
        dest_dir: PathBuf,
        cancel: Arc<AtomicBool>,
    ) {
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-hf-pull".into())
            .spawn(move || {
                let tx_prog = tx.clone();
                let result =
                    hf::pull_hf_file(&repo_id, &filename, &dest_dir, &cancel, |progress| {
                        let _ = tx_prog.send(WorkerEvent::PullUpdated { id, progress });
                    })
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::PullFinished {
                    id,
                    repo_id,
                    filename,
                    result,
                });
            });
    }

    pub fn spawn_inspect_gguf(&self, path: String, scan_weights: bool) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-inspect".into())
            .spawn(move || {
                let result = engine
                    .inspect_gguf(&path, scan_weights)
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::GgufInspected { result });
            });
    }

    pub fn spawn_repair_gguf(&self, path: String, opts: GgufRepairOptions) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-repair".into())
            .spawn(move || {
                let result = engine.repair_gguf(&path, &opts).map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::GgufRepaired { path, result });
            });
    }

    pub fn spawn_refresh_external_servers(&self) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-servers".into())
            .spawn(move || {
                let result = engine
                    .list_external_servers(true)
                    .map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ExternalServersRefreshed { result });
            });
    }

    pub fn spawn_stop_external_server(&self, pid: i64) {
        let engine = Arc::clone(&self.engine);
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("newt-stop-srv".into())
            .spawn(move || {
                let result = engine.stop_external_server(pid).map_err(|e| e.to_string());
                let _ = tx.send(WorkerEvent::ExternalServerStopped { pid, result });
            });
    }
}
