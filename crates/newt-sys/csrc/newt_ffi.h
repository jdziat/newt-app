#ifndef NEWT_FFI_H
#define NEWT_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32)
#  if defined(NEWT_FFI_BUILD)
#    define NEWT_FFI_API __declspec(dllexport)
#  else
#    define NEWT_FFI_API __declspec(dllimport)
#  endif
#else
#  define NEWT_FFI_API __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct newt_session newt_session;

typedef void (*newt_log_cb)(int32_t level, const char * text, void * user_data);
typedef void (*newt_token_cb)(const char * text, size_t len, bool is_reasoning, void * user_data);

/* Free any heap-allocated UTF-8 string returned by newt_ffi_* functions. */
NEWT_FFI_API void newt_ffi_free_string(char * ptr);

/* Initialize GGML backends (optionally loading dynamic plugins from backend_search_dir) and libllama. */
NEWT_FFI_API int32_t newt_ffi_init(const char * backend_search_dir);

/* Route libllama / ggml log messages into a callback instead of stderr. */
NEWT_FFI_API void newt_ffi_set_log_callback(newt_log_cb cb, void * user_data);

/* Hardware & fit queries (all return newly allocated UTF-8 JSON strings). */
NEWT_FFI_API char * newt_ffi_detect_hardware_json(void);
NEWT_FFI_API char * newt_ffi_check_model_fit_json(const char * gguf_path, uint32_t target_ctx, bool try_llama_fit);
NEWT_FFI_API char * newt_ffi_estimate_fit_from_size_json(uint64_t file_bytes, uint32_t target_ctx);

/* Model discovery, catalog, config, and external server state. */
NEWT_FFI_API char * newt_ffi_discover_models_json(const char * extra_dirs_json, bool include_default_dirs);
NEWT_FFI_API char * newt_ffi_builtin_catalog_json(void);
NEWT_FFI_API char * newt_ffi_resolve_alias(const char * spec);
NEWT_FFI_API char * newt_ffi_remove_model_json(const char * gguf_path);
NEWT_FFI_API char * newt_ffi_load_config_json(const char * path_override);
NEWT_FFI_API char * newt_ffi_save_config_json(const char * config_json, const char * path_override);
NEWT_FFI_API char * newt_ffi_dirs_json(void);
NEWT_FFI_API char * newt_ffi_list_external_servers_json(bool probe_health);
NEWT_FFI_API char * newt_ffi_stop_external_server_json(int64_t pid);

/* GGUF inspector & non-destructive repairer (Doctor). */
NEWT_FFI_API char * newt_ffi_inspect_gguf_json(const char * path, bool scan_weights);
NEWT_FFI_API char * newt_ffi_repair_gguf_json(const char * path, const char * opts_json);
NEWT_FFI_API char * newt_ffi_builtin_chat_template(const char * arch_or_preset);

/* In-process libllama inference & benchmark session. */
NEWT_FFI_API newt_session * newt_ffi_session_load(
    const char * model_path,
    const char * params_json,
    char ** err_out);

NEWT_FFI_API void newt_ffi_session_free(newt_session * session);
NEWT_FFI_API void newt_ffi_session_cancel(newt_session * session);

NEWT_FFI_API char * newt_ffi_session_chat_stream_json(
    newt_session * session,
    const char * request_json,
    newt_token_cb on_token,
    void * user_data);

NEWT_FFI_API char * newt_ffi_session_bench_json(
    newt_session * session,
    uint32_t n_prompt,
    uint32_t n_gen);

#ifdef __cplusplus
}
#endif

#endif /* NEWT_FFI_H */
