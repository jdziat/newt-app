//! Low-level FFI bindings to `../newt` (`libllama`, `ggml`, `common`, `newt-core`).
//!
//! Phase 0 stub; CMake + C99 FFI bridge lands in Phase 1.

/// Returns true when compiled with native `../newt` FFI support enabled.
pub const fn has_native_backend() -> bool {
    cfg!(feature = "native")
}

/// Name of the primary GPU backend compiled into this build.
pub const fn compiled_gpu_backend() -> &'static str {
    if cfg!(feature = "metal") {
        "metal"
    } else if cfg!(feature = "cuda") {
        "cuda"
    } else if cfg!(feature = "rocm") {
        "rocm"
    } else if cfg!(feature = "vulkan") {
        "vulkan"
    } else if cfg!(feature = "dynamic-backends") {
        "dynamic"
    } else {
        "cpu"
    }
}
