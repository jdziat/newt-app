# Changelog

All notable changes to `newt-app` are documented in this file.

This project follows [Semantic Versioning](https://semver.org/) and [Conventional Commits](https://www.conventionalcommits.org/).

## [Unreleased]

### Added
- 4-crate Cargo workspace (`newt-sys`, `newt-engine`, `newt-ui`, `newt-app`) built on Rust edition 2024, Bevy 0.18, and `bevy-ui`.
- In-process C99 FFI bridge (`newt-sys`) compiling `libnewt_ffi` directly against `../newt` (`libllama`, `ggml`, `common`, and `newt-core`) with Metal (embedded shader library), Vulkan, ROCm/HIP, CUDA, and `GGML_BACKEND_DL` dynamic backend plugin support and zero external OpenSSL dependencies.
- Safe Rust engine (`newt-engine`) with `RealEngine`, deterministic `MockEngine`, pure-Rust TLS Hugging Face Hub search/quant-listing/cancellable pull (`ureq` + `rustls`), and an embedded OpenAI-compatible HTTP server (`axum`).
- Complete 5-view native desktop GUI (`newt-ui`): Models, Live Streaming Chat (multi-tab, markdown/code highlight, collapsible `<think>`), Discover & Pull, Doctor (non-destructive GGUF v2/v3 inspector & repairer), and Ops (GPU/RAM telemetry, embedded + external server management, live logs), plus `Cmd/Ctrl+K` Command Palette, Appearance sheet, and 4 bundled Newt JSON themes (`emerald`, `midnight`, `amber`, `mono`).
- Cross-platform GUI E2E & smoke suites (`scripts/e2e/run.sh`, `scripts/smoke/macos.sh`, `scripts/smoke/windows.ps1`), clean-room dynamic library auditor (`scripts/verify-bundle.sh`), and remote node orchestration (`scripts/remote.sh`).
- Native OS bundlers (`packaging/macos/bundle.sh` for `.app` + `.dmg`, `packaging/linux/bundle.sh` for `.tar.gz` + `.deb` + AppImage, `packaging/windows/bundle.ps1` for `.zip` + NSIS installer) and GitHub Actions CI & Release workflows (`.github/workflows/{ci,release}.yml`).
