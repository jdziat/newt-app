//! Low-level FFI bindings to `../newt` (`libllama`, `ggml`, `common`, `newt-core`).

#[cfg(feature = "native")]
#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code
)]
pub mod raw {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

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

/// Directory containing built `libnewt_ffi` and dynamic GGML backend plugins, if built natively.
pub fn runtime_lib_dir() -> Option<&'static str> {
    option_env!("NEWT_FFI_LIB_DIR")
}
