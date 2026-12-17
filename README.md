# Newt App

Cross-platform, self-contained native desktop GUI for [Newt](https://github.com/jdziat/newt), built with Rust (edition 2024), Bevy 0.18, [`bevy-ui`](https://github.com/jdziat/bevy-ui), and in-process `libllama`/`newt-core` FFI.

## Features

- **In-Process Engine (`newt-sys` + `newt-engine`)**: Links `libllama`, `ggml`, `common`, and `newt-core` directly via a pure-C99 ABI (`libnewt_ffi`) with Metal, Vulkan, ROCm/HIP, CUDA, and `GGML_BACKEND_DL` dynamic GPU plugins—zero external `llama-server` or OpenSSL dependencies.
- **5 Native Desktop Views (`newt-ui`)**:
  1. **Models** — Auto-discovers `~/.newt/models`, HF cache, Ollama, LM Studio, and custom folders; displays live hardware fit badges, VRAM/RAM gauges, Launch Configurator, Exact Fit (`llama_params_fit`), in-process Benchmark, and safe Delete.
  2. **Chat** — Multi-tab streaming chat with markdown & code highlighting, collapsible `<think>` reasoning, live `tok/s` telemetry, sampling controls, and instant Stop/Cancel.
  3. **Discover** — Pre-scored Starter Catalog + live Hugging Face GGUF search (pure-Rust TLS), quant drill-down sheet with pre-download fit badges, and cancellable background downloads.
  4. **Doctor** — Safe GGUF v2/v3 inspector (even on corrupt/truncated headers), NaN/Inf weight scanning, non-destructive streaming repair with `.bak` backups, and chat template injection.
  5. **Ops** — Live GPU/iGPU/RAM telemetry, embedded OpenAI-compatible HTTP server (`/health`, `/v1/models`, `/v1/chat/completions`), external `~/.newt/state.json` server probes, and live log tail.
- **Native OS Look & Customization**: `ChromeMode::Unified` titlebar, live OS light/dark/accent/reduced-motion following, `Cmd/Ctrl+K` Command Palette, Appearance sheet, and 4 bundled hot-reloadable Newt themes (`emerald`, `midnight`, `amber`, `mono`).

## Workspace Layout

- `crates/newt-sys` — CMake + `bindgen` C99 FFI crate (`NEWT_SRC_DIR`, `NEWT_BUILD_DIR` caching)
- `crates/newt-engine` — Safe Rust wrapper (`RealEngine`, `MockEngine`), HF Hub client, embedded `axum` server
- `crates/newt-ui` — Bevy + `bevy-ui` views, worker bridge, Command Palette, bundled themes
- `crates/newt-app` — Desktop binary with platform rpath configuration
- `packaging/{macos,linux,windows}` — Native `.app`/`.dmg`, `.tar.gz`/`.deb`/AppImage, and `.zip`/NSIS bundlers
- `scripts/` — `remote.sh`, `e2e/run.sh`, `smoke/{macos.sh,windows.ps1}`, `verify-bundle.sh`

## Remote Validation & Bundling

```sh
./scripts/remote.sh strix test      # Fast workspace tests on Linux AMD Strix Halo
./scripts/remote.sh strix e2e       # Headless Xvfb GUI E2E suite
./scripts/remote.sh strix bundle    # Linux Vulkan .tar.gz + .deb (+ AppImage)
./scripts/remote.sh cuda bundle     # Linux CUDA .tar.gz + .deb
./scripts/remote.sh mbp e2e         # macOS Metal GUI smoke suite
./scripts/remote.sh mbp bundle      # Signed Newt.app + Newt-<ver>-macos-arm64.dmg
```
