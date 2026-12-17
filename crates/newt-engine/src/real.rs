//! Native in-process engine backed by `newt-sys` (`libllama`, `ggml`, `newt-core`).

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Engine;
use crate::types::{
    BenchResult, CatalogEntry, ChatStreamRequest, ChatStreamResult, EngineError,
    ExternalServerRecord, GgufInspection, GgufRepairOptions, GgufRepairResult, HardwareInfo,
    LocalModel, ModelFitReport, NewtConfig, NewtDirs, RemoveModelResult, SessionLoadParams,
    TokenDelta,
};

static LOG_RING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn log_ring() -> &'static Mutex<VecDeque<String>> {
    LOG_RING.get_or_init(|| Mutex::new(VecDeque::with_capacity(512)))
}

unsafe extern "C" fn log_trampoline(level: i32, text: *const c_char, _user_data: *mut c_void) {
    if text.is_null() {
        return;
    }
    let raw = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return;
    }
    let prefix = match level {
        4 => "[err]",
        3 => "[warn]",
        2 => "[info]",
        _ => "[dbg]",
    };
    if let Ok(mut guard) = log_ring().lock() {
        for line in trimmed.lines() {
            if guard.len() >= 512 {
                guard.pop_front();
            }
            guard.push_back(format!("{prefix} {line}"));
        }
    }
}

struct OwnedSession {
    ptr: *mut newt_sys::raw::newt_session,
    path: String,
}

// `newt_session` protects mutable operations internally with `std::mutex` and atomic cancel flag.
unsafe impl Send for OwnedSession {}
unsafe impl Sync for OwnedSession {}

impl Drop for OwnedSession {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                newt_sys::raw::newt_ffi_session_free(self.ptr);
            }
            self.ptr = ptr::null_mut();
        }
    }
}

pub struct RealEngine {
    session: Mutex<Option<OwnedSession>>,
}

impl RealEngine {
    pub fn new() -> Result<Self, EngineError> {
        let search_dir = resolve_backend_search_dir();
        let c_dir = search_dir.as_deref().and_then(|s| CString::new(s).ok());
        unsafe {
            newt_sys::raw::newt_ffi_set_log_callback(Some(log_trampoline), ptr::null_mut());
            let rc =
                newt_sys::raw::newt_ffi_init(c_dir.as_ref().map_or(ptr::null(), |c| c.as_ptr()));
            if rc != 0 {
                return Err(EngineError::Ffi(format!("newt_ffi_init failed ({rc})")));
            }
        }
        Ok(Self {
            session: Mutex::new(None),
        })
    }
}

fn resolve_backend_search_dir() -> Option<String> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Inside macOS .app: Contents/MacOS/../Frameworks
            let frameworks = dir.join("../Frameworks");
            if frameworks.is_dir() {
                return Some(frameworks.to_string_lossy().into_owned());
            }
            // Linux AppImage/tarball: usr/bin/../lib
            let sibling_lib = dir.join("../lib");
            if sibling_lib.is_dir() {
                return Some(sibling_lib.to_string_lossy().into_owned());
            }
            // Windows or dev target/debug: next to executable
            if has_ggml_plugin(dir) {
                return Some(dir.to_string_lossy().into_owned());
            }
        }
    }
    newt_sys::runtime_lib_dir().map(str::to_string)
}

fn has_ggml_plugin(dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|e| e.file_name().to_str().is_some_and(|n| n.contains("ggml-")))
}

fn take_c_string(ptr: *mut c_char) -> Result<String, EngineError> {
    if ptr.is_null() {
        return Err(EngineError::Ffi("FFI returned null string".into()));
    }
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { newt_sys::raw::newt_ffi_free_string(ptr) };
    Ok(s)
}

fn parse_ffi_json<T: DeserializeOwned>(ptr: *mut c_char) -> Result<T, EngineError> {
    let raw = take_c_string(ptr)?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| EngineError::Ffi(format!("invalid JSON from FFI: {e} ({raw})")))?;
    if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
        if !err.is_empty() && val.get("ok").is_none() {
            return Err(EngineError::Ffi(err.to_string()));
        }
    }
    serde_json::from_value(val).map_err(|e| EngineError::Ffi(format!("JSON decode mismatch: {e}")))
}

#[derive(Deserialize)]
struct OkErr {
    ok: bool,
    #[serde(default)]
    error: String,
}

fn cstr_arg(s: &str) -> Result<CString, EngineError> {
    CString::new(s).map_err(|_| EngineError::InvalidArg("string contains NUL byte".into()))
}

struct TokenBridge<'a> {
    cb: &'a mut dyn FnMut(TokenDelta),
}

unsafe extern "C" fn token_trampoline(
    text: *const c_char,
    len: usize,
    is_reasoning: bool,
    user_data: *mut c_void,
) {
    if text.is_null() || len == 0 || user_data.is_null() {
        return;
    }
    let bytes = unsafe { std::slice::from_raw_parts(text as *const u8, len) };
    let piece = String::from_utf8_lossy(bytes).into_owned();
    let bridge = unsafe { &mut *(user_data as *mut TokenBridge<'_>) };
    (bridge.cb)(TokenDelta {
        text: piece,
        is_reasoning,
    });
}

impl Engine for RealEngine {
    fn backend_label(&self) -> String {
        format!("native ({})", newt_sys::compiled_gpu_backend())
    }

    fn detect_hardware(&self) -> Result<HardwareInfo, EngineError> {
        let ptr = unsafe { newt_sys::raw::newt_ffi_detect_hardware_json() };
        parse_ffi_json(ptr)
    }

    fn discover_models(
        &self,
        extra_dirs: &[String],
        include_default_dirs: bool,
    ) -> Result<Vec<LocalModel>, EngineError> {
        let extra_json =
            serde_json::to_string(extra_dirs).map_err(|e| EngineError::Failed(e.to_string()))?;
        let c_extra = cstr_arg(&extra_json)?;
        let ptr = unsafe {
            newt_sys::raw::newt_ffi_discover_models_json(c_extra.as_ptr(), include_default_dirs)
        };
        parse_ffi_json(ptr)
    }

    fn check_model_fit(
        &self,
        path: &str,
        target_ctx: u32,
        try_llama_fit: bool,
    ) -> Result<ModelFitReport, EngineError> {
        let c_path = cstr_arg(path)?;
        let ptr = unsafe {
            newt_sys::raw::newt_ffi_check_model_fit_json(c_path.as_ptr(), target_ctx, try_llama_fit)
        };
        parse_ffi_json(ptr)
    }

    fn estimate_fit_from_size(
        &self,
        file_bytes: u64,
        target_ctx: u32,
    ) -> Result<ModelFitReport, EngineError> {
        let ptr =
            unsafe { newt_sys::raw::newt_ffi_estimate_fit_from_size_json(file_bytes, target_ctx) };
        parse_ffi_json(ptr)
    }

    fn builtin_catalog(&self) -> Result<Vec<CatalogEntry>, EngineError> {
        let ptr = unsafe { newt_sys::raw::newt_ffi_builtin_catalog_json() };
        parse_ffi_json(ptr)
    }

    fn resolve_alias(&self, spec: &str) -> String {
        let Ok(c_spec) = cstr_arg(spec) else {
            return spec.to_string();
        };
        let ptr = unsafe { newt_sys::raw::newt_ffi_resolve_alias(c_spec.as_ptr()) };
        take_c_string(ptr).unwrap_or_else(|_| spec.to_string())
    }

    fn remove_model(&self, path: &str) -> Result<RemoveModelResult, EngineError> {
        let c_path = cstr_arg(path)?;
        let ptr = unsafe { newt_sys::raw::newt_ffi_remove_model_json(c_path.as_ptr()) };
        parse_ffi_json(ptr)
    }

    fn inspect_gguf(&self, path: &str, scan_weights: bool) -> Result<GgufInspection, EngineError> {
        let c_path = cstr_arg(path)?;
        let ptr =
            unsafe { newt_sys::raw::newt_ffi_inspect_gguf_json(c_path.as_ptr(), scan_weights) };
        parse_ffi_json(ptr)
    }

    fn repair_gguf(
        &self,
        path: &str,
        opts: &GgufRepairOptions,
    ) -> Result<GgufRepairResult, EngineError> {
        let c_path = cstr_arg(path)?;
        let opts_json =
            serde_json::to_string(opts).map_err(|e| EngineError::Failed(e.to_string()))?;
        let c_opts = cstr_arg(&opts_json)?;
        let ptr =
            unsafe { newt_sys::raw::newt_ffi_repair_gguf_json(c_path.as_ptr(), c_opts.as_ptr()) };
        parse_ffi_json(ptr)
    }

    fn builtin_chat_template(&self, preset: &str) -> String {
        let Ok(c_preset) = cstr_arg(preset) else {
            return String::new();
        };
        let ptr = unsafe { newt_sys::raw::newt_ffi_builtin_chat_template(c_preset.as_ptr()) };
        take_c_string(ptr).unwrap_or_default()
    }

    fn load_config(&self, path_override: Option<&str>) -> Result<NewtConfig, EngineError> {
        let c_override = path_override.map(cstr_arg).transpose()?;
        let ptr = unsafe {
            newt_sys::raw::newt_ffi_load_config_json(
                c_override.as_ref().map_or(ptr::null(), |c| c.as_ptr()),
            )
        };
        parse_ffi_json(ptr)
    }

    fn save_config(
        &self,
        cfg: &NewtConfig,
        path_override: Option<&str>,
    ) -> Result<(), EngineError> {
        let cfg_json =
            serde_json::to_string(cfg).map_err(|e| EngineError::Failed(e.to_string()))?;
        let c_cfg = cstr_arg(&cfg_json)?;
        let c_override = path_override.map(cstr_arg).transpose()?;
        let ptr = unsafe {
            newt_sys::raw::newt_ffi_save_config_json(
                c_cfg.as_ptr(),
                c_override.as_ref().map_or(ptr::null(), |c| c.as_ptr()),
            )
        };
        let res: OkErr = parse_ffi_json(ptr)?;
        if res.ok {
            Ok(())
        } else {
            Err(EngineError::Failed(res.error))
        }
    }

    fn dirs(&self) -> Result<NewtDirs, EngineError> {
        let ptr = unsafe { newt_sys::raw::newt_ffi_dirs_json() };
        parse_ffi_json(ptr)
    }

    fn list_external_servers(
        &self,
        probe_health: bool,
    ) -> Result<Vec<ExternalServerRecord>, EngineError> {
        let ptr = unsafe { newt_sys::raw::newt_ffi_list_external_servers_json(probe_health) };
        parse_ffi_json(ptr)
    }

    fn stop_external_server(&self, pid: i64) -> Result<(), EngineError> {
        let ptr = unsafe { newt_sys::raw::newt_ffi_stop_external_server_json(pid) };
        let res: OkErr = parse_ffi_json(ptr)?;
        if res.ok {
            Ok(())
        } else {
            Err(EngineError::Failed(res.error))
        }
    }

    fn load_session(
        &self,
        model_path: &str,
        params: &SessionLoadParams,
    ) -> Result<(), EngineError> {
        // Free existing session first so GPU VRAM is reclaimed before loading the next model.
        self.unload_session();
        let canonical = PathBuf::from(model_path);
        let c_path = cstr_arg(&canonical.to_string_lossy())?;
        let params_json =
            serde_json::to_string(params).map_err(|e| EngineError::Failed(e.to_string()))?;
        let c_params = cstr_arg(&params_json)?;
        let mut err_ptr: *mut c_char = ptr::null_mut();
        let sess_ptr = unsafe {
            newt_sys::raw::newt_ffi_session_load(c_path.as_ptr(), c_params.as_ptr(), &mut err_ptr)
        };
        if sess_ptr.is_null() {
            let err = if !err_ptr.is_null() {
                take_c_string(err_ptr).unwrap_or_else(|_| "session load failed".into())
            } else {
                "session load failed".into()
            };
            return Err(EngineError::Failed(err));
        }
        if !err_ptr.is_null() {
            unsafe { newt_sys::raw::newt_ffi_free_string(err_ptr) };
        }
        let mut guard = self
            .session
            .lock()
            .map_err(|_| EngineError::Failed("session lock poisoned".into()))?;
        *guard = Some(OwnedSession {
            ptr: sess_ptr,
            path: model_path.to_string(),
        });
        Ok(())
    }

    fn unload_session(&self) {
        if let Ok(mut guard) = self.session.lock() {
            *guard = None;
        }
    }

    fn loaded_model_path(&self) -> Option<String> {
        self.session
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.path.clone()))
    }

    fn cancel_chat(&self) {
        if let Ok(guard) = self.session.lock() {
            if let Some(sess) = guard.as_ref() {
                unsafe {
                    newt_sys::raw::newt_ffi_session_cancel(sess.ptr);
                }
            }
        }
    }

    fn stream_chat(
        &self,
        req: &ChatStreamRequest,
        on_token: &mut dyn FnMut(TokenDelta),
    ) -> Result<ChatStreamResult, EngineError> {
        let sess_ptr = {
            let guard = self
                .session
                .lock()
                .map_err(|_| EngineError::Failed("session lock poisoned".into()))?;
            let Some(sess) = guard.as_ref() else {
                return Err(EngineError::Unavailable("no model loaded".into()));
            };
            sess.ptr
        };
        let req_json =
            serde_json::to_string(req).map_err(|e| EngineError::Failed(e.to_string()))?;
        let c_req = cstr_arg(&req_json)?;
        let mut bridge = TokenBridge { cb: on_token };
        let res_ptr = unsafe {
            newt_sys::raw::newt_ffi_session_chat_stream_json(
                sess_ptr,
                c_req.as_ptr(),
                Some(token_trampoline),
                (&mut bridge as *mut TokenBridge<'_>).cast::<c_void>(),
            )
        };
        parse_ffi_json(res_ptr)
    }

    fn bench_session(&self, n_prompt: u32, n_gen: u32) -> Result<BenchResult, EngineError> {
        let sess_ptr = {
            let guard = self
                .session
                .lock()
                .map_err(|_| EngineError::Failed("session lock poisoned".into()))?;
            let Some(sess) = guard.as_ref() else {
                return Err(EngineError::Unavailable("no model loaded".into()));
            };
            sess.ptr
        };
        let res_ptr =
            unsafe { newt_sys::raw::newt_ffi_session_bench_json(sess_ptr, n_prompt, n_gen) };
        parse_ffi_json(res_ptr)
    }

    fn recent_logs(&self, max_lines: usize) -> Vec<String> {
        log_ring()
            .lock()
            .map(|g| g.iter().rev().take(max_lines).rev().cloned().collect())
            .unwrap_or_default()
    }
}
