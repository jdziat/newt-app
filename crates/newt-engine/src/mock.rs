//! Deterministic mock engine for fast UI, server, and unit tests without GPU/GGUF deps.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Engine;
use crate::types::{
    BenchResult, CatalogEntry, ChatStreamRequest, ChatStreamResult, EngineError,
    ExternalServerRecord, FitVerdict, GgufInspection, GgufIssue, GgufIssueSeverity,
    GgufRepairOptions, GgufRepairResult, GgufTensorRecord, HardwareDevice, HardwareInfo,
    LocalModel, ModelFitReport, NewtConfig, NewtDirs, RemoveModelResult, SessionLoadParams,
    TokenDelta,
};

#[derive(Debug)]
pub struct MockEngine {
    loaded_model: Mutex<Option<String>>,
    config: Mutex<NewtConfig>,
    logs: Mutex<VecDeque<String>>,
    cancel: AtomicBool,
}

impl Default for MockEngine {
    fn default() -> Self {
        let mut logs = VecDeque::new();
        logs.push_back("[info] mock engine initialized".into());
        Self {
            loaded_model: Mutex::new(None),
            config: Mutex::new(NewtConfig::default()),
            logs: Mutex::new(logs),
            cancel: AtomicBool::new(false),
        }
    }
}

impl MockEngine {
    fn push_log(&self, line: impl Into<String>) {
        if let Ok(mut guard) = self.logs.lock() {
            if guard.len() >= 256 {
                guard.pop_front();
            }
            guard.push_back(line.into());
        }
    }
}

impl Engine for MockEngine {
    fn backend_label(&self) -> String {
        format!("mock ({})", newt_sys::compiled_gpu_backend())
    }

    fn detect_hardware(&self) -> Result<HardwareInfo, EngineError> {
        Ok(HardwareInfo {
            devices: vec![HardwareDevice {
                name: "Mock GPU 0".into(),
                description: "Simulated Accelerator".into(),
                device_type: "GPU".into(),
                memory_total: 24 * 1024 * 1024 * 1024,
                memory_free: 22 * 1024 * 1024 * 1024,
                mmap_support: true,
                is_gpu: true,
                is_integrated: false,
            }],
            cpu_threads: 16,
            cpu_physical_cores: 8,
            host_ram_total: 64 * 1024 * 1024 * 1024,
            host_ram_available: 48 * 1024 * 1024 * 1024,
            total_vram: 24 * 1024 * 1024 * 1024,
            free_vram: 22 * 1024 * 1024 * 1024,
            unified_memory: false,
            os_name: std::env::consts::OS.into(),
            arch_name: std::env::consts::ARCH.into(),
            backend_summary: "Mock".into(),
        })
    }

    fn discover_models(
        &self,
        _extra_dirs: &[String],
        _include_default_dirs: bool,
    ) -> Result<Vec<LocalModel>, EngineError> {
        let m1 = LocalModel {
            name: "qwen3-8b-q4_k_m.gguf".into(),
            source: "newt".into(),
            path: "/mock/models/qwen3-8b-q4_k_m.gguf".into(),
            info: GgufInspection {
                path: "/mock/models/qwen3-8b-q4_k_m.gguf".into(),
                file_size: 4_900_000_000,
                total_shards_size: 4_900_000_000,
                magic_ok: true,
                version: 3,
                n_tensors: 399,
                n_kv: 34,
                alignment: 32,
                architecture: "qwen3".into(),
                model_name: "Qwen3 8B Instruct".into(),
                quant_label: "Q4_K_M".into(),
                param_count: 8_190_000_000,
                n_layers: 36,
                context_length: 40960,
                embedding_length: 4096,
                has_chat_template: true,
                split_count: 1,
                valid: true,
                ..Default::default()
            },
            fit: ModelFitReport {
                verdict: FitVerdict::FitsGpu,
                headline: "Fits comfortably on GPU".into(),
                advice: "Offload all 36 layers with Flash Attention.".into(),
                model_bytes: 4_900_000_000,
                kv_cache_bytes: 536_870_912,
                overhead_bytes: 350_000_000,
                total_required_bytes: 5_786_870_912,
                context_length: 8192,
                n_gpu_layers: 999,
                total_layers: 36,
                use_flash_attn: true,
                recommended_threads: 8,
                vram_usage_pct: 24.5,
                ram_usage_pct: 4.0,
                est_tok_per_sec: 92.4,
                used_llama_fit: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let m2 = LocalModel {
            name: "llama-3.2-3b-q8_0.gguf".into(),
            source: "ollama".into(),
            path: "/mock/models/llama-3.2-3b-q8_0.gguf".into(),
            info: GgufInspection {
                path: "/mock/models/llama-3.2-3b-q8_0.gguf".into(),
                file_size: 3_420_000_000,
                total_shards_size: 3_420_000_000,
                magic_ok: true,
                version: 3,
                n_tensors: 255,
                n_kv: 29,
                alignment: 32,
                architecture: "llama".into(),
                model_name: "Llama 3.2 3B Instruct".into(),
                quant_label: "Q8_0".into(),
                param_count: 3_210_000_000,
                n_layers: 28,
                context_length: 131072,
                embedding_length: 3072,
                has_chat_template: true,
                split_count: 1,
                valid: true,
                ..Default::default()
            },
            fit: ModelFitReport {
                verdict: FitVerdict::FitsGpu,
                headline: "Fits comfortably on GPU".into(),
                model_bytes: 3_420_000_000,
                kv_cache_bytes: 268_435_456,
                overhead_bytes: 256_000_000,
                total_required_bytes: 3_944_435_456,
                context_length: 8192,
                n_gpu_layers: 999,
                total_layers: 28,
                use_flash_attn: true,
                recommended_threads: 8,
                vram_usage_pct: 16.8,
                ram_usage_pct: 3.1,
                est_tok_per_sec: 148.0,
                ..Default::default()
            },
            ..Default::default()
        };
        Ok(vec![m1, m2])
    }

    fn check_model_fit(
        &self,
        _path: &str,
        target_ctx: u32,
        try_llama_fit: bool,
    ) -> Result<ModelFitReport, EngineError> {
        Ok(ModelFitReport {
            verdict: FitVerdict::FitsGpu,
            headline: "Exact fit confirmed".into(),
            context_length: target_ctx,
            n_gpu_layers: 999,
            total_layers: 36,
            use_flash_attn: true,
            recommended_threads: 8,
            vram_usage_pct: 25.0,
            ram_usage_pct: 4.0,
            est_tok_per_sec: 95.0,
            used_llama_fit: try_llama_fit,
            ..Default::default()
        })
    }

    fn estimate_fit_from_size(
        &self,
        file_bytes: u64,
        target_ctx: u32,
    ) -> Result<ModelFitReport, EngineError> {
        let vram = 22 * 1024 * 1024 * 1024_u64;
        let verdict = if file_bytes + 512 * 1024 * 1024 <= vram {
            FitVerdict::FitsGpu
        } else if file_bytes <= 48 * 1024 * 1024 * 1024 {
            FitVerdict::PartialOffload
        } else {
            FitVerdict::WontFit
        };
        Ok(ModelFitReport {
            verdict,
            headline: verdict.badge().into(),
            model_bytes: file_bytes,
            context_length: target_ctx,
            vram_usage_pct: (file_bytes as f64 / vram as f64 * 100.0).min(100.0),
            ..Default::default()
        })
    }

    fn builtin_catalog(&self) -> Result<Vec<CatalogEntry>, EngineError> {
        Ok(vec![
            CatalogEntry {
                alias: "qwen3".into(),
                hf_repo: "Qwen/Qwen3-8B-GGUF".into(),
                default_quant: "Q4_K_M".into(),
                size_hint: "5.0 GB".into(),
                approx_bytes: 5_000_000_000,
                description: "Qwen3 8B reasoning + chat model".into(),
            },
            CatalogEntry {
                alias: "llama3.2".into(),
                hf_repo: "bartowski/Llama-3.2-3B-Instruct-GGUF".into(),
                default_quant: "Q4_K_M".into(),
                size_hint: "2.0 GB".into(),
                approx_bytes: 2_000_000_000,
                description: "Fast compact Llama 3.2 3B Instruct".into(),
            },
        ])
    }

    fn resolve_alias(&self, spec: &str) -> String {
        match spec {
            "qwen3" => "Qwen/Qwen3-8B-GGUF:Q4_K_M".into(),
            "llama3.2" => "bartowski/Llama-3.2-3B-Instruct-GGUF:Q4_K_M".into(),
            other => other.to_string(),
        }
    }

    fn remove_model(&self, path: &str) -> Result<RemoveModelResult, EngineError> {
        self.push_log(format!("[info] mock removed {path}"));
        Ok(RemoveModelResult {
            ok: true,
            files_removed: 1,
            bytes_freed: 1024,
            error: String::new(),
        })
    }

    fn inspect_gguf(&self, path: &str, _scan_weights: bool) -> Result<GgufInspection, EngineError> {
        Ok(GgufInspection {
            path: path.into(),
            file_size: 4_900_000_000,
            total_shards_size: 4_900_000_000,
            magic_ok: true,
            version: 3,
            n_tensors: 2,
            n_kv: 2,
            alignment: 32,
            alignment_explicit: true,
            architecture: "qwen3".into(),
            model_name: "Mock Inspected Model".into(),
            quant_label: "Q4_K_M".into(),
            param_count: 8_000_000_000,
            n_layers: 36,
            context_length: 40960,
            has_chat_template: true,
            split_count: 1,
            kv_preview: vec![
                ("general.architecture".into(), "qwen3".into()),
                ("general.name".into(), "Mock Inspected Model".into()),
            ],
            tensors: vec![GgufTensorRecord {
                name: "token_embd.weight".into(),
                dims: vec![4096, 151936],
                type_id: 12,
                type_name: "Q4_K".into(),
                offset: 0,
                byte_size: 350_000_000,
            }],
            issues: vec![GgufIssue {
                severity: GgufIssueSeverity::Info,
                code: "GGUF_OK".into(),
                message: "GGUF header and tensors look healthy".into(),
                suggestion: String::new(),
                auto_repairable: false,
            }],
            valid: true,
            has_warnings: false,
            has_auto_repairable: false,
            ..Default::default()
        })
    }

    fn repair_gguf(
        &self,
        path: &str,
        opts: &GgufRepairOptions,
    ) -> Result<GgufRepairResult, EngineError> {
        Ok(GgufRepairResult {
            ok: true,
            modified: !opts.dry_run,
            output_path: if opts.output_path.is_empty() {
                path.into()
            } else {
                opts.output_path.clone()
            },
            backup_path: if opts.create_backup && !opts.dry_run {
                format!("{path}.bak")
            } else {
                String::new()
            },
            actions: vec!["verified alignment and metadata".into()],
            error: String::new(),
        })
    }

    fn builtin_chat_template(&self, preset: &str) -> String {
        format!("{{{{/* mock template for {preset} */}}}}")
    }

    fn load_config(&self, _path_override: Option<&str>) -> Result<NewtConfig, EngineError> {
        Ok(self.config.lock().map(|c| c.clone()).unwrap_or_default())
    }

    fn save_config(
        &self,
        cfg: &NewtConfig,
        _path_override: Option<&str>,
    ) -> Result<(), EngineError> {
        if let Ok(mut guard) = self.config.lock() {
            *guard = cfg.clone();
        }
        Ok(())
    }

    fn dirs(&self) -> Result<NewtDirs, EngineError> {
        Ok(NewtDirs {
            home: "/mock".into(),
            newt_home: "/mock/.newt".into(),
            models: "/mock/.newt/models".into(),
            logs: "/mock/.newt/logs".into(),
            config: "/mock/.newt/config.json".into(),
        })
    }

    fn list_external_servers(
        &self,
        _probe_health: bool,
    ) -> Result<Vec<ExternalServerRecord>, EngineError> {
        Ok(Vec::new())
    }

    fn stop_external_server(&self, _pid: i64) -> Result<(), EngineError> {
        Ok(())
    }

    fn load_session(
        &self,
        model_path: &str,
        _params: &SessionLoadParams,
    ) -> Result<(), EngineError> {
        if let Ok(mut guard) = self.loaded_model.lock() {
            *guard = Some(model_path.to_string());
        }
        self.push_log(format!("[info] mock loaded session: {model_path}"));
        Ok(())
    }

    fn unload_session(&self) {
        if let Ok(mut guard) = self.loaded_model.lock() {
            *guard = None;
        }
    }

    fn loaded_model_path(&self) -> Option<String> {
        self.loaded_model.lock().ok().and_then(|g| g.clone())
    }

    fn cancel_chat(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    fn stream_chat(
        &self,
        req: &ChatStreamRequest,
        on_token: &mut dyn FnMut(TokenDelta),
    ) -> Result<ChatStreamResult, EngineError> {
        self.cancel.store(false, Ordering::SeqCst);
        let prompt = req
            .messages
            .last()
            .map(|m| m.content.as_str())
            .unwrap_or("hello");
        let thinking = format!("Thinking about: {prompt}");
        let answer = format!("Mock response to \"{prompt}\".");

        if req.enable_thinking {
            for word in thinking.split_inclusive(' ') {
                if self.cancel.load(Ordering::SeqCst) {
                    return Ok(ChatStreamResult {
                        ok: true,
                        cancelled: true,
                        ..Default::default()
                    });
                }
                on_token(TokenDelta {
                    text: word.into(),
                    is_reasoning: true,
                });
            }
        }
        for word in answer.split_inclusive(' ') {
            if self.cancel.load(Ordering::SeqCst) {
                return Ok(ChatStreamResult {
                    ok: true,
                    cancelled: true,
                    content: answer,
                    thinking,
                    ..Default::default()
                });
            }
            on_token(TokenDelta {
                text: word.into(),
                is_reasoning: false,
            });
        }
        Ok(ChatStreamResult {
            ok: true,
            cancelled: false,
            content: answer,
            thinking: if req.enable_thinking {
                thinking
            } else {
                String::new()
            },
            prompt_tokens: 16,
            completion_tokens: 8,
            prompt_tps: 420.0,
            tok_per_sec: 88.5,
            elapsed_sec: 0.09,
            error: String::new(),
        })
    }

    fn bench_session(&self, _n_prompt: u32, _n_gen: u32) -> Result<BenchResult, EngineError> {
        Ok(BenchResult {
            ok: true,
            pp_tps: 512.0,
            tg_tps: 96.4,
            error: String::new(),
        })
    }

    fn recent_logs(&self, max_lines: usize) -> Vec<String> {
        self.logs
            .lock()
            .map(|g| g.iter().rev().take(max_lines).rev().cloned().collect())
            .unwrap_or_default()
    }
}
