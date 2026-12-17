use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("engine unavailable: {0}")]
    Unavailable(String),
    #[error("invalid argument: {0}")]
    InvalidArg(String),
    #[error("ffi error: {0}")]
    Ffi(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("operation failed: {0}")]
    Failed(String),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum FitVerdict {
    FitsGpu,
    PartialOffload,
    CpuOnly,
    #[default]
    WontFit,
    BrokenGguf,
}

impl FitVerdict {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::FitsGpu => "GPU",
            Self::PartialOffload => "Partial",
            Self::CpuOnly => "CPU",
            Self::WontFit => "Too Big",
            Self::BrokenGguf => "Broken",
        }
    }

    pub const fn sort_rank(self) -> u8 {
        match self {
            Self::FitsGpu => 0,
            Self::PartialOffload => 1,
            Self::CpuOnly => 2,
            Self::WontFit => 3,
            Self::BrokenGguf => 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HardwareDevice {
    pub name: String,
    pub description: String,
    pub device_type: String,
    pub memory_total: u64,
    pub memory_free: u64,
    #[serde(default)]
    pub mmap_support: bool,
    pub is_gpu: bool,
    pub is_integrated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HardwareInfo {
    pub devices: Vec<HardwareDevice>,
    pub cpu_threads: i32,
    pub cpu_physical_cores: i32,
    pub host_ram_total: u64,
    pub host_ram_available: u64,
    pub total_vram: u64,
    pub free_vram: u64,
    pub unified_memory: bool,
    pub os_name: String,
    pub arch_name: String,
    pub backend_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelFitReport {
    pub verdict: FitVerdict,
    pub headline: String,
    pub advice: String,
    pub model_bytes: u64,
    pub kv_cache_bytes: u64,
    pub overhead_bytes: u64,
    pub total_required_bytes: u64,
    pub context_length: u32,
    pub n_gpu_layers: i32,
    pub total_layers: u32,
    pub use_flash_attn: bool,
    pub offload_ple_to_cpu: bool,
    pub recommended_threads: i32,
    pub vram_usage_pct: f64,
    pub ram_usage_pct: f64,
    pub est_tok_per_sec: f64,
    pub used_llama_fit: bool,
    #[serde(default)]
    pub recommended_args: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum GgufIssueSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GgufIssue {
    pub severity: GgufIssueSeverity,
    pub code: String,
    pub message: String,
    pub suggestion: String,
    pub auto_repairable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GgufTensorRecord {
    pub name: String,
    pub dims: Vec<i64>,
    pub type_id: u32,
    #[serde(default)]
    pub type_name: String,
    pub offset: u64,
    pub byte_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GgufInspection {
    pub path: String,
    pub file_size: u64,
    pub total_shards_size: u64,
    pub magic_ok: bool,
    pub big_endian: bool,
    pub version: u32,
    pub n_tensors: u64,
    pub n_kv: u64,
    pub alignment: u64,
    pub alignment_explicit: bool,
    pub header_end: u64,
    pub data_offset: u64,
    pub expected_min_size: u64,
    pub architecture: String,
    pub model_name: String,
    pub quant_label: String,
    pub file_type: u32,
    pub has_file_type: bool,
    pub param_count: u64,
    pub n_layers: u32,
    pub context_length: u32,
    pub embedding_length: u32,
    pub head_count: u32,
    pub head_count_kv: u32,
    pub expert_count: u32,
    pub expert_used_count: u32,
    pub has_chat_template: bool,
    pub chat_template: String,
    pub has_zaya_diff: bool,
    pub is_mtp_only: bool,
    pub ple_weight_bytes: u64,
    pub split_no: u32,
    pub split_count: u32,
    #[serde(default)]
    pub shard_paths: Vec<String>,
    #[serde(default)]
    pub missing_shards: Vec<String>,
    #[serde(default)]
    pub kv_preview: Vec<(String, String)>,
    #[serde(default)]
    pub tensors: Vec<GgufTensorRecord>,
    #[serde(default)]
    pub issues: Vec<GgufIssue>,
    pub valid: bool,
    pub has_warnings: bool,
    pub has_auto_repairable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GgufRepairOptions {
    pub output_path: String,
    pub create_backup: bool,
    pub dry_run: bool,
    pub fix_alignment: bool,
    pub strip_trailing: bool,
    pub fix_duplicates: bool,
    pub fix_architecture: bool,
    pub inject_chat_template: bool,
    pub chat_template_spec: String,
    pub set_kv_str: Vec<(String, String)>,
    pub remove_keys: Vec<String>,
}

impl Default for GgufRepairOptions {
    fn default() -> Self {
        Self {
            output_path: String::new(),
            create_backup: true,
            dry_run: false,
            fix_alignment: true,
            strip_trailing: true,
            fix_duplicates: true,
            fix_architecture: true,
            inject_chat_template: false,
            chat_template_spec: "auto".into(),
            set_kv_str: Vec::new(),
            remove_keys: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GgufRepairResult {
    pub ok: bool,
    pub modified: bool,
    pub output_path: String,
    pub backup_path: String,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CatalogEntry {
    pub alias: String,
    pub hf_repo: String,
    pub default_quant: String,
    pub size_hint: String,
    pub approx_bytes: u64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LocalModel {
    pub name: String,
    pub source: String,
    pub path: String,
    #[serde(default)]
    pub mmproj_path: String,
    #[serde(default)]
    pub mtp_draft_path: String,
    #[serde(default)]
    pub mtp_draft_bytes: u64,
    pub info: GgufInspection,
    pub fit: ModelFitReport,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HfModelSummary {
    pub repo_id: String,
    pub downloads: u64,
    pub likes: u64,
    pub pipeline_tag: String,
    pub last_modified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HfGgufFile {
    pub repo_id: String,
    pub filename: String,
    pub quant_label: String,
    pub size_bytes: u64,
    pub shard_count: u32,
    pub is_mmproj: bool,
    pub fit: ModelFitReport,
}

#[derive(Debug, Clone)]
pub struct PullProgress {
    pub repo_id: String,
    pub filename: String,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelLaunchProfile {
    pub ctx_size: u32,
    pub n_gpu_layers: i32,
    pub flash_attn: i32,
    pub ple_offload: i32,
    pub spec_mode: String,
    pub draft_max: i32,
    pub reasoning_budget: i32,
    pub temperature: f64,
    pub host: String,
    pub port: i32,
}

impl Default for ModelLaunchProfile {
    fn default() -> Self {
        Self {
            ctx_size: 0,
            n_gpu_layers: -1,
            flash_attn: -1,
            ple_offload: -1,
            spec_mode: "auto".into(),
            draft_max: 0,
            reasoning_budget: -1,
            temperature: 0.7,
            host: "127.0.0.1".into(),
            port: 8080,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BenchCacheEntry {
    pub pp_tps: f64,
    pub tg_tps: f64,
    pub file_size: u64,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewtConfig {
    pub theme: String,
    pub sort_mode: String,
    pub default_host: String,
    pub default_port: i32,
    pub default_ctx: u32,
    pub show_thinking: bool,
    #[serde(default)]
    pub extra_dirs: Vec<String>,
    #[serde(default)]
    pub model_profiles: BTreeMap<String, ModelLaunchProfile>,
    #[serde(default)]
    pub bench_cache: BTreeMap<String, BenchCacheEntry>,
}

impl Default for NewtConfig {
    fn default() -> Self {
        Self {
            theme: "emerald".into(),
            sort_mode: "fit".into(),
            default_host: "127.0.0.1".into(),
            default_port: 8080,
            default_ctx: 0,
            show_thinking: true,
            extra_dirs: Vec::new(),
            model_profiles: BTreeMap::new(),
            bench_cache: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NewtDirs {
    pub home: String,
    pub newt_home: String,
    pub models: String,
    pub logs: String,
    pub config: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RemoveModelResult {
    pub ok: bool,
    #[serde(default)]
    pub files_removed: u64,
    #[serde(default)]
    pub bytes_freed: u64,
    #[serde(default)]
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExternalServerRecord {
    pub pid: i64,
    pub model_name: String,
    pub model_path: String,
    pub host: String,
    pub port: i32,
    pub url: String,
    pub log_path: String,
    pub started_at: String,
    pub alive: bool,
    pub healthy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionLoadParams {
    pub n_ctx: u32,
    pub n_gpu_layers: i32,
    pub flash_attn: i32,
    pub n_threads: i32,
}

impl Default for SessionLoadParams {
    fn default() -> Self {
        Self {
            n_ctx: 4096,
            n_gpu_layers: 999,
            flash_attn: -1,
            n_threads: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub thinking: String,
    #[serde(default)]
    pub tok_per_sec: f64,
    #[serde(default)]
    pub completion_tokens: u32,
    #[serde(default)]
    pub elapsed_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatStreamRequest {
    pub messages: Vec<ChatMessage>,
    pub temperature: f32,
    pub top_p: f32,
    pub min_p: f32,
    pub max_tokens: i32,
    pub enable_thinking: bool,
}

impl Default for ChatStreamRequest {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            temperature: 0.7,
            top_p: 0.95,
            min_p: 0.05,
            max_tokens: 1024,
            enable_thinking: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TokenDelta {
    pub text: String,
    pub is_reasoning: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChatStreamResult {
    pub ok: bool,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub thinking: String,
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u32,
    #[serde(default)]
    pub prompt_tps: f64,
    #[serde(default)]
    pub tok_per_sec: f64,
    #[serde(default)]
    pub elapsed_sec: f64,
    #[serde(default)]
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BenchResult {
    pub ok: bool,
    #[serde(default)]
    pub pp_tps: f64,
    #[serde(default)]
    pub tg_tps: f64,
    #[serde(default)]
    pub error: String,
}

/// Human-readable byte formatter (GiB / MiB / KiB).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Human-readable parameter count formatter (e.g., 7.6B, 135M).
pub fn format_params(params: u64) -> String {
    if params >= 1_000_000_000 {
        format!("{:.1}B", params as f64 / 1e9)
    } else if params >= 1_000_000 {
        format!("{:.0}M", params as f64 / 1e6)
    } else if params > 0 {
        format!("{params}")
    } else {
        "—".into()
    }
}
