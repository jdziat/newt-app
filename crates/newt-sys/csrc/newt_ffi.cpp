#include "newt_ffi.h"

#include "chat.h"
#include "common.h"
#include "download.h"
#include "ggml-backend.h"
#include "llama.h"
#include "newt-chat.h"
#include "newt-config.h"
#include "newt-gguf.h"
#include "newt-hardware.h"
#include "newt-models.h"
#include "newt-runner.h"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <stdexcept>
#include <string>
#include <vector>

#ifndef LLAMA_USE_HTTPLIB
// Provide the missing stub when common is compiled with LLAMA_HTTPLIB=OFF;
// newt-engine performs all HTTPS Hugging Face calls in pure-Rust TLS.
std::pair<long, std::vector<char>> common_remote_get_content(
    const std::string & /* url */,
    const common_remote_params & /* params */) {
    throw std::runtime_error("C++ HTTP client is disabled; use Rust newt-engine::hf");
}
#endif

using json = nlohmann::json;

struct newt_session {
    llama_model * model = nullptr;
    llama_context * ctx = nullptr;
    common_chat_templates_ptr templates;
    std::string model_path;
    uint32_t n_ctx = 4096;
    std::atomic<bool> cancel{false};
    std::mutex mu;
};

namespace {

std::mutex g_log_mu;
newt_log_cb g_log_cb = nullptr;
void * g_log_user_data = nullptr;
std::once_flag g_init_once;

char * dup_cstr(const std::string & s) {
    char * out = static_cast<char *>(std::malloc(s.size() + 1));
    if (!out) {
        return nullptr;
    }
    std::memcpy(out, s.data(), s.size());
    out[s.size()] = '\0';
    return out;
}

void set_err(char ** err_out, const std::string & msg) {
    if (err_out) {
        *err_out = dup_cstr(msg);
    }
}

void llama_log_trampoline(enum ggml_log_level level, const char * text, void * /* user_data */) {
    std::lock_guard<std::mutex> lock(g_log_mu);
    if (g_log_cb && text) {
        g_log_cb(static_cast<int32_t>(level), text, g_log_user_data);
    }
}

std::string fit_verdict_to_str(newt::fit_verdict v) {
    switch (v) {
        case newt::fit_verdict::FITS_GPU:        return "FitsGpu";
        case newt::fit_verdict::PARTIAL_OFFLOAD: return "PartialOffload";
        case newt::fit_verdict::CPU_ONLY:        return "CpuOnly";
        case newt::fit_verdict::WONT_FIT:        return "WontFit";
        case newt::fit_verdict::BROKEN_GGUF:     return "BrokenGguf";
    }
    return "WontFit";
}

std::string severity_to_str(newt::gguf_issue_severity s) {
    switch (s) {
        case newt::gguf_issue_severity::INFO:    return "Info";
        case newt::gguf_issue_severity::WARNING: return "Warning";
        case newt::gguf_issue_severity::ERR:     return "Error";
    }
    return "Info";
}

json hw_to_json(const newt::hardware_info & hw) {
    json devices = json::array();
    for (const auto & d : hw.devices) {
        devices.push_back({
            {"name", d.name},
            {"description", d.description},
            {"device_type", d.type},
            {"memory_total", d.memory_total},
            {"memory_free", d.memory_free},
            {"mmap_support", d.mmap_support},
            {"is_gpu", d.is_gpu},
            {"is_integrated", d.is_integrated},
        });
    }
    return {
        {"devices", std::move(devices)},
        {"cpu_threads", hw.cpu_threads},
        {"cpu_physical_cores", hw.cpu_physical_cores},
        {"host_ram_total", hw.host_ram_total},
        {"host_ram_available", hw.host_ram_available},
        {"total_vram", hw.total_vram},
        {"free_vram", hw.free_vram},
        {"unified_memory", hw.unified_memory},
        {"os_name", hw.os_name},
        {"arch_name", hw.arch_name},
        {"backend_summary", hw.backend_summary},
    };
}

json fit_to_json(const newt::model_fit_report & fit) {
    return {
        {"verdict", fit_verdict_to_str(fit.verdict)},
        {"headline", fit.headline},
        {"advice", fit.advice},
        {"model_bytes", fit.model_bytes},
        {"kv_cache_bytes", fit.kv_cache_bytes},
        {"overhead_bytes", fit.overhead_bytes},
        {"total_required_bytes", fit.total_required_bytes},
        {"context_length", fit.context_length},
        {"n_gpu_layers", fit.n_gpu_layers},
        {"total_layers", fit.total_layers},
        {"use_flash_attn", fit.use_flash_attn},
        {"offload_ple_to_cpu", fit.offload_ple_to_cpu},
        {"recommended_threads", fit.recommended_threads},
        {"vram_usage_pct", fit.vram_usage_pct},
        {"ram_usage_pct", fit.ram_usage_pct},
        {"est_tok_per_sec", fit.est_tok_per_sec},
        {"used_llama_fit", fit.used_llama_fit},
        {"recommended_args", fit.recommended_args},
    };
}

json inspection_to_json(const newt::gguf_inspection & info, bool include_tensors) {
    json issues = json::array();
    for (const auto & iss : info.issues) {
        issues.push_back({
            {"severity", severity_to_str(iss.severity)},
            {"code", iss.code},
            {"message", iss.message},
            {"suggestion", iss.suggestion},
            {"auto_repairable", iss.auto_repairable},
        });
    }
    json kv = json::array();
    for (const auto & p : info.kv_preview) {
        kv.push_back({p.first, p.second});
    }
    json tensors = json::array();
    if (include_tensors) {
        const size_t limit = std::min<size_t>(info.tensors.size(), 512);
        for (size_t i = 0; i < limit; ++i) {
            const auto & t = info.tensors[i];
            tensors.push_back({
                {"name", t.name},
                {"dims", t.dims},
                {"type_id", t.type},
                {"type_name", newt::gguf_tensor_type_name(t.type)},
                {"offset", t.offset},
                {"byte_size", t.byte_size},
            });
        }
    }
    return {
        {"path", info.path},
        {"file_size", info.file_size},
        {"total_shards_size", info.total_shards_size},
        {"magic_ok", info.magic_ok},
        {"big_endian", info.big_endian},
        {"version", info.version},
        {"n_tensors", info.n_tensors},
        {"n_kv", info.n_kv},
        {"alignment", info.alignment},
        {"alignment_explicit", info.alignment_explicit},
        {"header_end", info.header_end},
        {"data_offset", info.data_offset},
        {"expected_min_size", info.expected_min_size},
        {"architecture", info.architecture},
        {"model_name", info.model_name},
        {"quant_label", info.quant_label},
        {"file_type", info.file_type},
        {"has_file_type", info.has_file_type},
        {"param_count", info.param_count},
        {"n_layers", info.n_layers},
        {"context_length", info.context_length},
        {"embedding_length", info.embedding_length},
        {"head_count", info.head_count},
        {"head_count_kv", info.head_count_kv},
        {"expert_count", info.expert_count},
        {"expert_used_count", info.expert_used_count},
        {"has_chat_template", info.has_chat_template},
        {"chat_template", info.chat_template},
        {"has_zaya_diff", info.has_zaya_diff},
        {"is_mtp_only", info.is_mtp_only},
        {"ple_weight_bytes", info.ple_weight_bytes},
        {"split_no", info.split_no},
        {"split_count", info.split_count},
        {"shard_paths", info.shard_paths},
        {"missing_shards", info.missing_shards},
        {"kv_preview", std::move(kv)},
        {"tensors", std::move(tensors)},
        {"issues", std::move(issues)},
        {"valid", info.valid()},
        {"has_warnings", info.has_warnings()},
        {"has_auto_repairable", info.has_auto_repairable()},
    };
}

json local_model_to_json(const newt::local_model & m) {
    return {
        {"name", m.name},
        {"source", m.source},
        {"path", m.path},
        {"mmproj_path", m.mmproj_path},
        {"mtp_draft_path", m.mtp_draft_path},
        {"mtp_draft_bytes", m.mtp_draft_bytes},
        {"info", inspection_to_json(m.info, false)},
        {"fit", fit_to_json(m.fit)},
    };
}

json config_to_json(const newt::newt_config & cfg) {
    json profiles = json::object();
    for (const auto & kv : cfg.model_profiles) {
        const auto & p = kv.second;
        profiles[kv.first] = {
            {"ctx_size", p.ctx_size},
            {"n_gpu_layers", p.n_gpu_layers},
            {"flash_attn", p.flash_attn},
            {"ple_offload", p.ple_offload},
            {"spec_mode", p.spec_mode},
            {"draft_max", p.draft_max},
            {"reasoning_budget", p.reasoning_budget},
            {"temperature", p.temperature},
            {"host", p.host},
            {"port", p.port},
        };
    }
    json bench = json::object();
    for (const auto & kv : cfg.bench_cache) {
        const auto & b = kv.second;
        bench[kv.first] = {
            {"pp_tps", b.pp_tps},
            {"tg_tps", b.tg_tps},
            {"file_size", b.file_size},
            {"timestamp", b.timestamp},
        };
    }
    return {
        {"theme", cfg.theme},
        {"sort_mode", cfg.sort_mode},
        {"default_host", cfg.default_host},
        {"default_port", cfg.default_port},
        {"default_ctx", cfg.default_ctx},
        {"show_thinking", cfg.show_thinking},
        {"extra_dirs", cfg.extra_dirs},
        {"model_profiles", std::move(profiles)},
        {"bench_cache", std::move(bench)},
    };
}

newt::newt_config config_from_json(const json & j) {
    newt::newt_config cfg;
    cfg.theme = j.value("theme", cfg.theme);
    cfg.sort_mode = j.value("sort_mode", cfg.sort_mode);
    cfg.default_host = j.value("default_host", cfg.default_host);
    cfg.default_port = j.value("default_port", cfg.default_port);
    cfg.default_ctx = j.value("default_ctx", cfg.default_ctx);
    cfg.show_thinking = j.value("show_thinking", cfg.show_thinking);
    if (j.contains("extra_dirs") && j["extra_dirs"].is_array()) {
        for (const auto & d : j["extra_dirs"]) {
            if (d.is_string()) {
                cfg.extra_dirs.push_back(d.get<std::string>());
            }
        }
    }
    if (j.contains("model_profiles") && j["model_profiles"].is_object()) {
        for (auto it = j["model_profiles"].begin(); it != j["model_profiles"].end(); ++it) {
            if (!it.value().is_object()) continue;
            const auto & pj = it.value();
            newt::model_launch_profile p;
            p.ctx_size = pj.value("ctx_size", p.ctx_size);
            p.n_gpu_layers = pj.value("n_gpu_layers", p.n_gpu_layers);
            p.flash_attn = pj.value("flash_attn", p.flash_attn);
            p.ple_offload = pj.value("ple_offload", p.ple_offload);
            p.spec_mode = pj.value("spec_mode", p.spec_mode);
            p.draft_max = pj.value("draft_max", p.draft_max);
            p.reasoning_budget = pj.value("reasoning_budget", p.reasoning_budget);
            p.temperature = pj.value("temperature", p.temperature);
            p.host = pj.value("host", p.host);
            p.port = pj.value("port", p.port);
            cfg.model_profiles[it.key()] = std::move(p);
        }
    }
    if (j.contains("bench_cache") && j["bench_cache"].is_object()) {
        for (auto it = j["bench_cache"].begin(); it != j["bench_cache"].end(); ++it) {
            if (!it.value().is_object()) continue;
            const auto & bj = it.value();
            newt::bench_cache_entry b;
            b.pp_tps = bj.value("pp_tps", b.pp_tps);
            b.tg_tps = bj.value("tg_tps", b.tg_tps);
            b.file_size = bj.value("file_size", b.file_size);
            b.timestamp = bj.value("timestamp", b.timestamp);
            cfg.bench_cache[it.key()] = std::move(b);
        }
    }
    return cfg;
}

void ensure_init(const char * backend_search_dir) {
    std::string dir = backend_search_dir ? std::string(backend_search_dir) : std::string();
    std::call_once(g_init_once, [dir]() {
        llama_log_set(llama_log_trampoline, nullptr);
        if (!dir.empty()) {
            ggml_backend_load_all_from_path(dir.c_str());
        } else {
            ggml_backend_load_all();
        }
        llama_backend_init();
    });
}

} // namespace

extern "C" {

void newt_ffi_free_string(char * ptr) {
    std::free(ptr);
}

int32_t newt_ffi_init(const char * backend_search_dir) {
    ensure_init(backend_search_dir);
    return 0;
}

void newt_ffi_set_log_callback(newt_log_cb cb, void * user_data) {
    std::lock_guard<std::mutex> lock(g_log_mu);
    g_log_cb = cb;
    g_log_user_data = user_data;
}

char * newt_ffi_detect_hardware_json(void) {
    try {
        ensure_init(nullptr);
        auto hw = newt::detect_hardware(true);
        return dup_cstr(hw_to_json(hw).dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_check_model_fit_json(const char * gguf_path, uint32_t target_ctx, bool try_llama_fit) {
    try {
        ensure_init(nullptr);
        const std::string path = gguf_path ? gguf_path : "";
        auto hw = newt::detect_hardware(true);
        auto info = newt::inspect_gguf(path, false);
        auto fit = newt::check_model_fit(info, hw, target_ctx > 0 ? target_ctx : 4096, try_llama_fit);
        return dup_cstr(fit_to_json(fit).dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_estimate_fit_from_size_json(uint64_t file_bytes, uint32_t target_ctx) {
    try {
        ensure_init(nullptr);
        auto hw = newt::detect_hardware(true);
        auto fit = newt::estimate_fit_from_size(file_bytes, hw, target_ctx > 0 ? target_ctx : 4096);
        return dup_cstr(fit_to_json(fit).dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_discover_models_json(const char * extra_dirs_json, bool include_default_dirs) {
    try {
        ensure_init(nullptr);
        std::vector<std::string> extra;
        if (extra_dirs_json && extra_dirs_json[0] != '\0') {
            auto parsed = json::parse(extra_dirs_json);
            if (parsed.is_array()) {
                for (const auto & item : parsed) {
                    if (item.is_string()) {
                        extra.push_back(item.get<std::string>());
                    }
                }
            }
        }
        auto hw = newt::detect_hardware(true);
        auto models = newt::discover_local_models(hw, extra, include_default_dirs);
        json arr = json::array();
        for (const auto & m : models) {
            arr.push_back(local_model_to_json(m));
        }
        return dup_cstr(arr.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_builtin_catalog_json(void) {
    try {
        json arr = json::array();
        for (const auto & c : newt::builtin_catalog()) {
            arr.push_back({
                {"alias", c.alias},
                {"hf_repo", c.hf_repo},
                {"default_quant", c.default_quant},
                {"size_hint", c.size_hint},
                {"approx_bytes", c.approx_bytes},
                {"description", c.description},
            });
        }
        return dup_cstr(arr.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_resolve_alias(const char * spec) {
    try {
        return dup_cstr(newt::resolve_model_alias(spec ? spec : ""));
    } catch (const std::exception &) {
        return dup_cstr(spec ? spec : "");
    }
}

char * newt_ffi_remove_model_json(const char * gguf_path) {
    try {
        ensure_init(nullptr);
        auto hw = newt::detect_hardware(true);
        auto model = newt::load_local_model_info(gguf_path ? gguf_path : "", hw);
        size_t files_removed = 0;
        uint64_t bytes_freed = 0;
        std::string err;
        bool ok = newt::remove_local_model(model, files_removed, bytes_freed, err);
        return dup_cstr(json{
            {"ok", ok},
            {"files_removed", files_removed},
            {"bytes_freed", bytes_freed},
            {"error", err},
        }.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"ok", false}, {"error", e.what()}}.dump());
    }
}

char * newt_ffi_load_config_json(const char * path_override) {
    try {
        auto cfg = newt::load_config(path_override ? path_override : "");
        return dup_cstr(config_to_json(cfg).dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_save_config_json(const char * config_json, const char * path_override) {
    try {
        auto parsed = json::parse(config_json ? config_json : "{}");
        auto cfg = config_from_json(parsed);
        bool ok = newt::save_config(cfg, path_override ? path_override : "");
        return dup_cstr(json{{"ok", ok}, {"error", ok ? "" : "failed to write config"}}.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"ok", false}, {"error", e.what()}}.dump());
    }
}

char * newt_ffi_dirs_json(void) {
    try {
        return dup_cstr(json{
            {"home", newt::get_home_dir()},
            {"newt_home", newt::get_newt_home_dir()},
            {"models", newt::get_newt_models_dir()},
            {"logs", newt::get_newt_logs_dir()},
            {"config", newt::get_newt_config_path()},
        }.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_list_external_servers_json(bool probe_health) {
    try {
        auto servers = newt::list_servers(probe_health);
        json arr = json::array();
        for (const auto & s : servers) {
            arr.push_back({
                {"pid", s.pid},
                {"model_name", s.model_name},
                {"model_path", s.model_path},
                {"host", s.host},
                {"port", s.port},
                {"url", s.url},
                {"log_path", s.log_path},
                {"started_at", s.started_at},
                {"alive", s.alive},
                {"healthy", s.healthy},
            });
        }
        return dup_cstr(arr.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_stop_external_server_json(int64_t pid) {
    try {
        std::string err;
        bool ok = newt::stop_server(pid, err);
        return dup_cstr(json{{"ok", ok}, {"error", err}}.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"ok", false}, {"error", e.what()}}.dump());
    }
}

char * newt_ffi_inspect_gguf_json(const char * path, bool scan_weights) {
    try {
        auto info = newt::inspect_gguf(path ? path : "", scan_weights);
        return dup_cstr(inspection_to_json(info, true).dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"error", e.what()}}.dump());
    }
}

char * newt_ffi_repair_gguf_json(const char * path, const char * opts_json) {
    try {
        newt::gguf_repair_options opts;
        if (opts_json && opts_json[0] != '\0') {
            auto j = json::parse(opts_json);
            opts.output_path = j.value("output_path", opts.output_path);
            opts.create_backup = j.value("create_backup", opts.create_backup);
            opts.dry_run = j.value("dry_run", opts.dry_run);
            opts.fix_alignment = j.value("fix_alignment", opts.fix_alignment);
            opts.strip_trailing = j.value("strip_trailing", opts.strip_trailing);
            opts.fix_duplicates = j.value("fix_duplicates", opts.fix_duplicates);
            opts.fix_architecture = j.value("fix_architecture", opts.fix_architecture);
            opts.inject_chat_template = j.value("inject_chat_template", opts.inject_chat_template);
            opts.chat_template_spec = j.value("chat_template_spec", opts.chat_template_spec);
            if (j.contains("set_kv_str") && j["set_kv_str"].is_array()) {
                for (const auto & kv : j["set_kv_str"]) {
                    if (kv.is_array() && kv.size() == 2 && kv[0].is_string() && kv[1].is_string()) {
                        opts.set_kv_str.emplace_back(kv[0].get<std::string>(), kv[1].get<std::string>());
                    }
                }
            }
            if (j.contains("remove_keys") && j["remove_keys"].is_array()) {
                for (const auto & k : j["remove_keys"]) {
                    if (k.is_string()) {
                        opts.remove_keys.push_back(k.get<std::string>());
                    }
                }
            }
        }
        auto res = newt::repair_gguf(path ? path : "", opts);
        return dup_cstr(json{
            {"ok", res.ok},
            {"modified", res.modified},
            {"output_path", res.output_path},
            {"backup_path", res.backup_path},
            {"actions", res.actions},
            {"error", res.error},
        }.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"ok", false}, {"error", e.what()}}.dump());
    }
}

char * newt_ffi_builtin_chat_template(const char * arch_or_preset) {
    try {
        return dup_cstr(newt::builtin_chat_template(arch_or_preset ? arch_or_preset : "chatml"));
    } catch (const std::exception &) {
        return dup_cstr("");
    }
}

newt_session * newt_ffi_session_load(
    const char * model_path,
    const char * params_json,
    char ** err_out) {
    try {
        ensure_init(nullptr);
        if (!model_path || model_path[0] == '\0') {
            set_err(err_out, "model_path is empty");
            return nullptr;
        }

        uint32_t n_ctx = 4096;
        int32_t n_gpu_layers = 999;
        int32_t flash_attn = -1;
        int32_t n_threads = 0;

        if (params_json && params_json[0] != '\0') {
            auto j = json::parse(params_json);
            n_ctx = j.value("n_ctx", n_ctx);
            n_gpu_layers = j.value("n_gpu_layers", n_gpu_layers);
            flash_attn = j.value("flash_attn", flash_attn);
            n_threads = j.value("n_threads", n_threads);
        }

        llama_model_params mparams = llama_model_default_params();
        mparams.n_gpu_layers = n_gpu_layers < 0 ? 999 : n_gpu_layers;

        llama_model * model = llama_model_load_from_file(model_path, mparams);
        if (!model) {
            set_err(err_out, std::string("failed to load model: ") + model_path);
            return nullptr;
        }

        llama_context_params cparams = llama_context_default_params();
        cparams.n_ctx = n_ctx > 0 ? n_ctx : 4096;
        cparams.n_batch = std::min<uint32_t>(cparams.n_ctx, 2048);
        if (n_threads > 0) {
            cparams.n_threads = n_threads;
            cparams.n_threads_batch = n_threads;
        }
        if (flash_attn == 0) {
            cparams.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_DISABLED;
        } else if (flash_attn == 1) {
            cparams.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_ENABLED;
        } else {
            cparams.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_AUTO;
        }

        llama_context * ctx = llama_init_from_model(model, cparams);
        if (!ctx) {
            llama_model_free(model);
            set_err(err_out, "failed to initialize llama_context");
            return nullptr;
        }

        auto * sess = new newt_session();
        sess->model = model;
        sess->ctx = ctx;
        sess->templates = common_chat_templates_init(model, "");
        sess->model_path = model_path;
        sess->n_ctx = llama_n_ctx(ctx);
        return sess;
    } catch (const std::exception & e) {
        set_err(err_out, e.what());
        return nullptr;
    }
}

void newt_ffi_session_free(newt_session * session) {
    if (!session) return;
    session->cancel.store(true);
    std::lock_guard<std::mutex> lock(session->mu);
    session->templates.reset();
    if (session->ctx) {
        llama_free(session->ctx);
        session->ctx = nullptr;
    }
    if (session->model) {
        llama_model_free(session->model);
        session->model = nullptr;
    }
    delete session;
}

void newt_ffi_session_cancel(newt_session * session) {
    if (session) {
        session->cancel.store(true);
    }
}

char * newt_ffi_session_chat_stream_json(
    newt_session * session,
    const char * request_json,
    newt_token_cb on_token,
    void * user_data) {
    if (!session || !session->model || !session->ctx) {
        return dup_cstr(json{{"ok", false}, {"error", "session not loaded"}}.dump());
    }

    std::lock_guard<std::mutex> lock(session->mu);
    session->cancel.store(false);

    try {
        auto req = json::parse(request_json ? request_json : "{}");
        const float temperature = req.value("temperature", 0.7f);
        const float top_p = req.value("top_p", 0.95f);
        const float min_p = req.value("min_p", 0.05f);
        const int32_t max_tokens = req.value("max_tokens", 1024);
        const bool enable_thinking = req.value("enable_thinking", true);

        common_chat_templates_inputs inputs;
        inputs.add_generation_prompt = true;
        inputs.use_jinja = true;
        inputs.enable_thinking = enable_thinking;

        if (req.contains("messages") && req["messages"].is_array()) {
            for (const auto & mj : req["messages"]) {
                common_chat_msg m;
                m.role = mj.value("role", "user");
                m.content = mj.value("content", "");
                inputs.messages.push_back(std::move(m));
            }
        }

        std::string prompt;
        if (session->templates && !inputs.messages.empty()) {
            try {
                auto params = common_chat_templates_apply(session->templates.get(), inputs);
                prompt = std::move(params.prompt);
            } catch (...) {
                // Fallback plain prompt formatting if a model's template fails
                for (const auto & m : inputs.messages) {
                    prompt += m.role + ": " + m.content + "\n";
                }
                prompt += "assistant: ";
            }
        } else {
            for (const auto & m : inputs.messages) {
                prompt += m.role + ": " + m.content + "\n";
            }
            prompt += "assistant: ";
        }

        const llama_vocab * vocab = llama_model_get_vocab(session->model);
        llama_memory_clear(llama_get_memory(session->ctx), true);

        const int n_prompt = -llama_tokenize(
            vocab, prompt.c_str(), static_cast<int32_t>(prompt.size()),
            nullptr, 0, true, true);
        if (n_prompt <= 0) {
            return dup_cstr(json{{"ok", false}, {"error", "failed to tokenize prompt"}}.dump());
        }
        std::vector<llama_token> tokens(static_cast<size_t>(n_prompt));
        if (llama_tokenize(
                vocab, prompt.c_str(), static_cast<int32_t>(prompt.size()),
                tokens.data(), static_cast<int32_t>(tokens.size()), true, true) < 0) {
            return dup_cstr(json{{"ok", false}, {"error", "tokenization error"}}.dump());
        }

        const int32_t n_ctx = static_cast<int32_t>(llama_n_ctx(session->ctx));
        if (static_cast<int32_t>(tokens.size()) >= n_ctx) {
            return dup_cstr(json{{"ok", false}, {"error", "prompt exceeds context window"}}.dump());
        }

        llama_sampler * smpl = llama_sampler_chain_init(llama_sampler_chain_default_params());
        if (temperature <= 0.0f) {
            llama_sampler_chain_add(smpl, llama_sampler_init_greedy());
        } else {
            llama_sampler_chain_add(smpl, llama_sampler_init_top_p(top_p, 1));
            llama_sampler_chain_add(smpl, llama_sampler_init_min_p(min_p, 1));
            llama_sampler_chain_add(smpl, llama_sampler_init_temp(temperature));
            llama_sampler_chain_add(smpl, llama_sampler_init_dist(LLAMA_DEFAULT_SEED));
        }

        const auto t_start = std::chrono::steady_clock::now();

        // Decode prompt in chunks <= n_batch
        const int32_t n_batch = static_cast<int32_t>(llama_n_batch(session->ctx));
        for (size_t pos = 0; pos < tokens.size(); pos += static_cast<size_t>(n_batch)) {
            if (session->cancel.load()) {
                llama_sampler_free(smpl);
                return dup_cstr(json{{"ok", true}, {"cancelled", true}, {"content", ""}, {"thinking", ""}}.dump());
            }
            const int32_t chunk = static_cast<int32_t>(std::min<size_t>(static_cast<size_t>(n_batch), tokens.size() - pos));
            llama_batch batch = llama_batch_get_one(tokens.data() + pos, chunk);
            if (llama_decode(session->ctx, batch) != 0) {
                llama_sampler_free(smpl);
                return dup_cstr(json{{"ok", false}, {"error", "prompt decode failed"}}.dump());
            }
        }

        const auto t_prompt_done = std::chrono::steady_clock::now();

        std::string raw_output;
        bool in_think = false;
        int32_t n_gen = 0;
        bool cancelled = false;
        const int32_t budget = std::min<int32_t>(max_tokens, n_ctx - static_cast<int32_t>(tokens.size()) - 1);

        for (int32_t i = 0; i < budget; ++i) {
            if (session->cancel.load()) {
                cancelled = true;
                break;
            }
            llama_token tok = llama_sampler_sample(smpl, session->ctx, -1);
            if (llama_vocab_is_eog(vocab, tok)) {
                break;
            }
            char buf[256];
            int n = llama_token_to_piece(vocab, tok, buf, sizeof(buf), 0, true);
            std::string piece;
            if (n > 0) {
                piece.assign(buf, static_cast<size_t>(n));
            } else if (n < 0) {
                std::vector<char> big(static_cast<size_t>(-n));
                int n2 = llama_token_to_piece(vocab, tok, big.data(), static_cast<int32_t>(big.size()), 0, true);
                if (n2 > 0) {
                    piece.assign(big.data(), static_cast<size_t>(n2));
                }
            }

            if (!piece.empty()) {
                raw_output += piece;
                if (piece.find("<think>") != std::string::npos) {
                    in_think = true;
                }
                if (on_token) {
                    on_token(piece.data(), piece.size(), in_think, user_data);
                }
                if (piece.find("</think>") != std::string::npos) {
                    in_think = false;
                }
            }

            ++n_gen;
            llama_batch next = llama_batch_get_one(&tok, 1);
            if (llama_decode(session->ctx, next) != 0) {
                break;
            }
        }

        llama_sampler_free(smpl);
        const auto t_end = std::chrono::steady_clock::now();

        const double prompt_sec = std::chrono::duration<double>(t_prompt_done - t_start).count();
        const double gen_sec = std::chrono::duration<double>(t_end - t_prompt_done).count();
        const double total_sec = std::chrono::duration<double>(t_end - t_start).count();
        const double prompt_tps = prompt_sec > 1e-6 ? static_cast<double>(tokens.size()) / prompt_sec : 0.0;
        const double gen_tps = gen_sec > 1e-6 ? static_cast<double>(n_gen) / gen_sec : 0.0;

        std::string thinking;
        std::string answer;
        newt::split_inline_think_tags(raw_output, thinking, answer);

        return dup_cstr(json{
            {"ok", true},
            {"cancelled", cancelled},
            {"content", answer},
            {"thinking", thinking},
            {"prompt_tokens", tokens.size()},
            {"completion_tokens", n_gen},
            {"prompt_tps", prompt_tps},
            {"tok_per_sec", gen_tps},
            {"elapsed_sec", total_sec},
            {"error", ""},
        }.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"ok", false}, {"error", e.what()}}.dump());
    }
}

char * newt_ffi_session_bench_json(
    newt_session * session,
    uint32_t n_prompt,
    uint32_t n_gen) {
    if (!session || !session->model || !session->ctx) {
        return dup_cstr(json{{"ok", false}, {"error", "session not loaded"}}.dump());
    }
    std::lock_guard<std::mutex> lock(session->mu);
    session->cancel.store(false);

    try {
        const llama_vocab * vocab = llama_model_get_vocab(session->model);
        const llama_token bos = llama_vocab_bos(vocab);
        const uint32_t ctx_cap = llama_n_ctx(session->ctx);
        const uint32_t pp = std::min<uint32_t>(n_prompt > 0 ? n_prompt : 128, ctx_cap / 2);
        const uint32_t tg = std::min<uint32_t>(n_gen > 0 ? n_gen : 32, ctx_cap / 4);

        llama_memory_clear(llama_get_memory(session->ctx), true);
        std::vector<llama_token> prompt(pp, bos >= 0 ? bos : 1);

        const auto t0 = std::chrono::steady_clock::now();
        const uint32_t n_batch = std::max<uint32_t>(1, llama_n_batch(session->ctx));
        for (uint32_t pos = 0; pos < pp; pos += n_batch) {
            const int32_t chunk = static_cast<int32_t>(std::min<uint32_t>(n_batch, pp - pos));
            llama_batch batch = llama_batch_get_one(prompt.data() + pos, chunk);
            if (llama_decode(session->ctx, batch) != 0) {
                return dup_cstr(json{{"ok", false}, {"error", "bench prompt decode failed"}}.dump());
            }
        }
        const auto t1 = std::chrono::steady_clock::now();

        llama_token tok = bos >= 0 ? bos : 1;
        for (uint32_t i = 0; i < tg; ++i) {
            if (session->cancel.load()) break;
            llama_batch batch = llama_batch_get_one(&tok, 1);
            if (llama_decode(session->ctx, batch) != 0) {
                return dup_cstr(json{{"ok", false}, {"error", "bench gen decode failed"}}.dump());
            }
        }
        const auto t2 = std::chrono::steady_clock::now();

        const double pp_sec = std::chrono::duration<double>(t1 - t0).count();
        const double tg_sec = std::chrono::duration<double>(t2 - t1).count();
        return dup_cstr(json{
            {"ok", true},
            {"pp_tps", pp_sec > 1e-6 ? static_cast<double>(pp) / pp_sec : 0.0},
            {"tg_tps", tg_sec > 1e-6 ? static_cast<double>(tg) / tg_sec : 0.0},
            {"error", ""},
        }.dump());
    } catch (const std::exception & e) {
        return dup_cstr(json{{"ok", false}, {"error", e.what()}}.dump());
    }
}

} // extern "C"
