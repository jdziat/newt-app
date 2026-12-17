//! Application state shared across all 5 Newt desktop views.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use bevy::prelude::*;
use bevy_ui_app::dialogs::Pending;
use bevy_ui_app::kit::toast::{Spec as ToastSpec, Toasts};
use newt_engine::{
    CatalogEntry, ChatMessage, EmbeddedServer, Engine, ExternalServerRecord, GgufInspection,
    GgufRepairOptions, GgufRepairResult, HardwareInfo, HfGgufFile, HfModelSummary, LocalModel,
    ModelLaunchProfile, NewtConfig, NewtDirs, SessionLoadParams,
};

use crate::jobs::{WorkerBridge, WorkerEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Models,
    Chat,
    Discover,
    Doctor,
    Ops,
}

impl View {
    pub const ALL: [View; 5] = [
        View::Models,
        View::Chat,
        View::Discover,
        View::Doctor,
        View::Ops,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Models => 0,
            Self::Chat => 1,
            Self::Discover => 2,
            Self::Doctor => 3,
            Self::Ops => 4,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Models,
            1 => Self::Chat,
            2 => Self::Discover,
            3 => Self::Doctor,
            _ => Self::Ops,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Models => "Models",
            Self::Chat => "Chat",
            Self::Discover => "Discover",
            Self::Doctor => "Doctor",
            Self::Ops => "Ops",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelSort {
    #[default]
    Fit,
    Name,
    Size,
    Quant,
}

impl ModelSort {
    pub const ALL: [ModelSort; 4] = [
        ModelSort::Fit,
        ModelSort::Name,
        ModelSort::Size,
        ModelSort::Quant,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fit => "Fit",
            Self::Name => "Name",
            Self::Size => "Size",
            Self::Quant => "Quant",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatTab {
    pub id: u64,
    pub title: String,
    pub messages: Vec<ChatMessage>,
    pub draft: String,
    pub system_prompt: String,
    pub temperature: f32,
    pub top_p: f32,
    pub max_tokens: i32,
    pub enable_thinking: bool,
    pub streaming: bool,
    pub streaming_content: String,
    pub streaming_thinking: String,
    pub expanded_thinking: BTreeMap<usize, bool>,
}

impl ChatTab {
    pub fn new(id: u64, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            messages: Vec::new(),
            draft: String::new(),
            system_prompt: String::new(),
            temperature: 0.7,
            top_p: 0.95,
            max_tokens: 1024,
            enable_thinking: true,
            streaming: false,
            streaming_content: String::new(),
            streaming_thinking: String::new(),
            expanded_thinking: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActivePull {
    pub id: u64,
    pub repo_id: String,
    pub filename: String,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub status: String,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePickPurpose {
    OpenModelForDoctor,
    AddModelFolder,
    OpenModelForChat,
}

#[derive(Resource)]
pub struct AppState {
    pub active_view: View,
    pub engine: Arc<dyn Engine>,
    pub worker: WorkerBridge,

    pub hardware: Option<HardwareInfo>,
    pub models: Vec<LocalModel>,
    pub catalog: Vec<CatalogEntry>,
    pub config: NewtConfig,
    pub dirs: NewtDirs,

    // Models view
    pub model_filter: String,
    pub model_sort: ModelSort,
    pub selected_model_path: Option<String>,
    pub loading_model_path: Option<String>,
    pub loaded_model_path: Option<String>,
    pub bench_in_progress: Option<String>,
    pub launch_config_path: Option<String>,
    pub launch_draft: ModelLaunchProfile,
    pub confirm_delete_path: Option<String>,

    // Chat view
    pub tabs: Vec<ChatTab>,
    pub active_tab_id: u64,
    pub next_tab_id: u64,
    pub chat_settings_open: bool,

    // Discover view
    pub hf_query: String,
    pub hf_searching: bool,
    pub hf_results: Vec<HfModelSummary>,
    pub hf_repo_sheet: Option<String>,
    pub hf_repo_loading: bool,
    pub hf_repo_files: Vec<HfGgufFile>,
    pub pulls: Vec<ActivePull>,
    pub next_pull_id: u64,

    // Doctor view
    pub doctor_path: String,
    pub doctor_scan_weights: bool,
    pub doctor_busy: bool,
    pub doctor_inspection: Option<GgufInspection>,
    pub doctor_repair_opts: GgufRepairOptions,
    pub doctor_repair_result: Option<GgufRepairResult>,
    pub doctor_show_kv: bool,
    pub doctor_show_tensors: bool,

    // Ops view
    pub ops_host: String,
    pub ops_port: String,
    pub ops_model_path: Option<String>,
    pub embedded_server: Option<EmbeddedServer>,
    pub external_servers: Vec<ExternalServerRecord>,
    pub log_filter: String,

    // Global overlays & dialogs
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_highlight: usize,
    pub appearance_open: bool,
    pub shortcuts_open: bool,
    pub scanning_models: bool,
    pub toasts: Toasts,
    pub pending_pick: Option<(Pending, FilePickPurpose)>,
}

impl AppState {
    /// Non-blocking startup for the live GUI: opens the window immediately while hardware detection,
    /// model discovery, and catalog loading complete on a background thread.
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        let worker = WorkerBridge::new(Arc::clone(&engine));
        let config = engine.load_config(None).unwrap_or_default();
        let dirs = engine.dirs().unwrap_or_default();
        let catalog = engine.builtin_catalog().unwrap_or_default();
        worker.spawn_bootstrap();

        Self {
            active_view: View::Models,
            engine,
            worker,
            hardware: None,
            models: Vec::new(),
            catalog,
            ops_host: config.default_host.clone(),
            ops_port: config.default_port.to_string(),
            config,
            dirs,
            model_filter: String::new(),
            model_sort: ModelSort::Fit,
            selected_model_path: None,
            loading_model_path: None,
            loaded_model_path: None,
            bench_in_progress: None,
            launch_config_path: None,
            launch_draft: ModelLaunchProfile::default(),
            confirm_delete_path: None,
            tabs: vec![ChatTab::new(1, "Chat 1")],
            active_tab_id: 1,
            next_tab_id: 2,
            chat_settings_open: false,
            hf_query: String::new(),
            hf_searching: false,
            hf_results: Vec::new(),
            hf_repo_sheet: None,
            hf_repo_loading: false,
            hf_repo_files: Vec::new(),
            pulls: Vec::new(),
            next_pull_id: 1,
            doctor_path: String::new(),
            doctor_scan_weights: false,
            doctor_busy: false,
            doctor_inspection: None,
            doctor_repair_opts: GgufRepairOptions::default(),
            doctor_repair_result: None,
            doctor_show_kv: false,
            doctor_show_tensors: false,
            ops_model_path: None,
            embedded_server: None,
            external_servers: Vec::new(),
            log_filter: String::new(),
            palette_open: false,
            palette_query: String::new(),
            palette_highlight: 0,
            appearance_open: false,
            shortcuts_open: false,
            scanning_models: true,
            toasts: Toasts::default(),
            pending_pick: None,
        }
    }

    /// Synchronous constructor used in unit tests with `MockEngine`.
    pub fn new_sync(engine: Arc<dyn Engine>) -> Self {
        let mut st = Self::new(Arc::clone(&engine));
        st.hardware = engine.detect_hardware().ok();
        st.models = engine
            .discover_models(&st.config.extra_dirs, true)
            .unwrap_or_default();
        st.selected_model_path = st.models.first().map(|m| m.path.clone());
        st.ops_model_path = st.selected_model_path.clone();
        st.doctor_path = st.selected_model_path.clone().unwrap_or_default();
        st.scanning_models = false;
        st
    }

    pub fn has_active_work(&self) -> bool {
        self.scanning_models
            || self.loading_model_path.is_some()
            || self.bench_in_progress.is_some()
            || self.hf_searching
            || self.hf_repo_loading
            || self.doctor_busy
            || !self.pulls.is_empty()
            || self.tabs.iter().any(|t| t.streaming)
            || self.pending_pick.is_some()
    }

    pub fn push_toast(&mut self, msg: impl Into<String>, _now: f64) {
        self.toasts.push(ToastSpec::info(msg.into()));
    }

    pub fn active_tab(&self) -> Option<&ChatTab> {
        self.tabs.iter().find(|t| t.id == self.active_tab_id)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut ChatTab> {
        let id = self.active_tab_id;
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn new_chat_tab(&mut self) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(ChatTab::new(id, format!("Chat {id}")));
        self.active_tab_id = id;
    }

    pub fn session_params_for(&self, path: &str) -> SessionLoadParams {
        let profile = self.config.model_profiles.get(path);
        let fit = self.models.iter().find(|m| m.path == path).map(|m| &m.fit);
        let n_ctx = profile
            .map(|p| p.ctx_size)
            .filter(|&c| c > 0)
            .or_else(|| fit.map(|f| f.context_length).filter(|&c| c > 0))
            .unwrap_or(4096);
        let n_gpu_layers = profile
            .map(|p| p.n_gpu_layers)
            .filter(|&l| l >= 0)
            .or_else(|| fit.map(|f| f.n_gpu_layers))
            .unwrap_or(999);
        let flash_attn = profile.map(|p| p.flash_attn).unwrap_or(-1);
        let n_threads = fit.map(|f| f.recommended_threads).unwrap_or(0);
        SessionLoadParams {
            n_ctx,
            n_gpu_layers,
            flash_attn,
            n_threads,
        }
    }

    pub fn start_loading_model(&mut self, path: String) {
        let params = self.session_params_for(&path);
        self.loading_model_path = Some(path.clone());
        self.selected_model_path = Some(path.clone());
        self.ops_model_path = Some(path.clone());
        self.worker.spawn_load_model(path, params);
    }

    pub fn start_pull(&mut self, repo_id: String, filename: String) {
        let id = self.next_pull_id;
        self.next_pull_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let dest = if self.dirs.models.is_empty() {
            PathBuf::from(".")
        } else {
            PathBuf::from(&self.dirs.models)
        };
        self.pulls.push(ActivePull {
            id,
            repo_id: repo_id.clone(),
            filename: filename.clone(),
            bytes_downloaded: 0,
            total_bytes: 0,
            status: "starting".into(),
            cancel: Arc::clone(&cancel),
        });
        self.worker
            .spawn_hf_pull(id, repo_id, filename, dest, cancel);
    }

    pub fn drain_worker_events(&mut self, now: f64) {
        for ev in self.worker.drain() {
            match ev {
                WorkerEvent::Bootstrap {
                    hardware,
                    models,
                    catalog,
                    config,
                    dirs,
                } => {
                    self.scanning_models = false;
                    self.config = config;
                    self.dirs = dirs;
                    if let Ok(hw) = hardware {
                        self.hardware = Some(hw);
                    }
                    if let Ok(list) = models {
                        self.models = list;
                    }
                    if let Ok(cat) = catalog {
                        self.catalog = cat;
                    }
                }
                WorkerEvent::ModelsRefreshed { hardware, models } => {
                    self.scanning_models = false;
                    if let Ok(hw) = hardware {
                        self.hardware = Some(hw);
                    }
                    match models {
                        Ok(list) => {
                            self.models = list;
                            self.push_toast(
                                format!("Refreshed {} local models", self.models.len()),
                                now,
                            );
                        }
                        Err(e) => self.push_toast(format!("Scan failed: {e}"), now),
                    }
                }
                WorkerEvent::ExactFitDone { path, result } => match result {
                    Ok(fit) => {
                        if let Some(m) = self.models.iter_mut().find(|m| m.path == path) {
                            m.fit = fit;
                        }
                        self.push_toast("Exact fit check updated", now);
                    }
                    Err(e) => self.push_toast(format!("Exact fit failed: {e}"), now),
                },
                WorkerEvent::ModelLoaded { path, result } => {
                    self.loading_model_path = None;
                    match result {
                        Ok(()) => {
                            self.loaded_model_path = Some(path.clone());
                            let leaf = std::path::Path::new(&path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&path);
                            self.push_toast(format!("Loaded {leaf}"), now);
                        }
                        Err(e) => self.push_toast(format!("Load failed: {e}"), now),
                    }
                }
                WorkerEvent::ChatToken { tab_id, delta } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if delta.is_reasoning {
                            tab.streaming_thinking.push_str(&delta.text);
                        } else {
                            tab.streaming_content.push_str(&delta.text);
                        }
                    }
                }
                WorkerEvent::ChatFinished { tab_id, result } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        tab.streaming = false;
                        match result {
                            Ok(res) if res.ok => {
                                let content = if res.content.is_empty() {
                                    std::mem::take(&mut tab.streaming_content)
                                } else {
                                    tab.streaming_content.clear();
                                    res.content
                                };
                                let thinking = if res.thinking.is_empty() {
                                    std::mem::take(&mut tab.streaming_thinking)
                                } else {
                                    tab.streaming_thinking.clear();
                                    res.thinking
                                };
                                tab.messages.push(ChatMessage {
                                    role: "assistant".into(),
                                    content,
                                    thinking,
                                    tok_per_sec: res.tok_per_sec,
                                    completion_tokens: res.completion_tokens,
                                    elapsed_sec: res.elapsed_sec,
                                });
                            }
                            Ok(res) => {
                                tab.streaming_content.clear();
                                tab.streaming_thinking.clear();
                                self.push_toast(format!("Chat error: {}", res.error), now);
                            }
                            Err(e) => {
                                tab.streaming_content.clear();
                                tab.streaming_thinking.clear();
                                self.push_toast(format!("Chat failed: {e}"), now);
                            }
                        }
                    }
                }
                WorkerEvent::BenchFinished { path, result } => {
                    self.bench_in_progress = None;
                    match result {
                        Ok(b) if b.ok => {
                            let file_size = self
                                .models
                                .iter()
                                .find(|m| m.path == path)
                                .map(|m| m.info.file_size)
                                .unwrap_or(0);
                            self.config.bench_cache.insert(
                                path.clone(),
                                newt_engine::BenchCacheEntry {
                                    pp_tps: b.pp_tps,
                                    tg_tps: b.tg_tps,
                                    file_size,
                                    timestamp: "just now".into(),
                                },
                            );
                            let _ = self.engine.save_config(&self.config, None);
                            self.push_toast(
                                format!(
                                    "Bench: {:.1} pp tok/s, {:.1} tg tok/s",
                                    b.pp_tps, b.tg_tps
                                ),
                                now,
                            );
                        }
                        Ok(b) => self.push_toast(format!("Bench error: {}", b.error), now),
                        Err(e) => self.push_toast(format!("Bench failed: {e}"), now),
                    }
                }
                WorkerEvent::ModelRemoved { path, result } => match result {
                    Ok(res) if res.ok => {
                        self.models.retain(|m| m.path != path);
                        if self.selected_model_path.as_deref() == Some(path.as_str()) {
                            self.selected_model_path = self.models.first().map(|m| m.path.clone());
                        }
                        self.push_toast(
                            format!(
                                "Removed {} file(s), freed {}",
                                res.files_removed,
                                newt_engine::format_bytes(res.bytes_freed)
                            ),
                            now,
                        );
                    }
                    Ok(res) => self.push_toast(format!("Delete failed: {}", res.error), now),
                    Err(e) => self.push_toast(format!("Delete failed: {e}"), now),
                },
                WorkerEvent::HfSearchDone { result, .. } => {
                    self.hf_searching = false;
                    match result {
                        Ok(rows) => self.hf_results = rows,
                        Err(e) => self.push_toast(e, now),
                    }
                }
                WorkerEvent::HfRepoFilesDone { result, .. } => {
                    self.hf_repo_loading = false;
                    match result {
                        Ok(files) => self.hf_repo_files = files,
                        Err(e) => self.push_toast(e, now),
                    }
                }
                WorkerEvent::PullUpdated { id, progress } => {
                    if let Some(p) = self.pulls.iter_mut().find(|p| p.id == id) {
                        p.bytes_downloaded = progress.bytes_downloaded;
                        p.total_bytes = progress.total_bytes;
                        p.status = progress.status;
                    }
                }
                WorkerEvent::PullFinished {
                    id,
                    filename,
                    result,
                    ..
                } => {
                    self.pulls.retain(|p| p.id != id);
                    match result {
                        Ok(path) => {
                            self.push_toast(
                                format!("Downloaded {filename} to {}", path.display()),
                                now,
                            );
                            self.scanning_models = true;
                            self.worker
                                .spawn_refresh_models(self.config.extra_dirs.clone());
                        }
                        Err(e) => self.push_toast(format!("Pull {filename}: {e}"), now),
                    }
                }
                WorkerEvent::GgufInspected { result } => {
                    self.doctor_busy = false;
                    match result {
                        Ok(insp) => {
                            self.doctor_path = insp.path.clone();
                            self.doctor_inspection = Some(insp);
                        }
                        Err(e) => self.push_toast(format!("Inspect failed: {e}"), now),
                    }
                }
                WorkerEvent::GgufRepaired { path, result } => {
                    self.doctor_busy = false;
                    match result {
                        Ok(res) => {
                            let ok = res.ok;
                            let err = res.error.clone();
                            self.doctor_repair_result = Some(res);
                            if ok {
                                self.push_toast("GGUF repair completed", now);
                                self.doctor_busy = true;
                                self.worker
                                    .spawn_inspect_gguf(path, self.doctor_scan_weights);
                            } else {
                                self.push_toast(format!("Repair failed: {err}"), now);
                            }
                        }
                        Err(e) => self.push_toast(format!("Repair error: {e}"), now),
                    }
                }
                WorkerEvent::ExternalServersRefreshed { result } => {
                    if let Ok(list) = result {
                        self.external_servers = list;
                    }
                }
                WorkerEvent::ExternalServerStopped { pid, result } => match result {
                    Ok(()) => {
                        self.push_toast(format!("Stopped server PID {pid}"), now);
                        self.worker.spawn_refresh_external_servers();
                    }
                    Err(e) => self.push_toast(format!("Stop server failed: {e}"), now),
                },
            }
        }
    }
}
