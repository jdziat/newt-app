# Newt App

Cross-platform native desktop GUI for [Newt](https://github.com/jdziat/newt), built with Rust, Bevy 0.18, [`bevy-ui`](https://github.com/jdziat/bevy-ui), and in-process `libllama`/`newt-core` FFI.

## Workspace Layout

- `crates/newt-sys` — CMake + C99 FFI bindings to `../newt` (`libllama`, `ggml`, `common`, `newt-core`)
- `crates/newt-engine` — Safe Rust domain types, worker pool, in-process inference & embedded OpenAI-compatible HTTP server, plus `MockEngine` for fast tests
- `crates/newt-ui` — Bevy + `bevy-ui` views (Models, Chat, Discover, Doctor, Ops, Command Palette, Appearance)
- `crates/newt-app` — Bundled desktop binary

## Remote Development & Validation

Builds and tests run on dedicated hardware nodes via `scripts/remote.sh`:

```sh
./scripts/remote.sh strix check     # Linux AMD Strix Halo (ROCm + Vulkan + Xvfb E2E)
./scripts/remote.sh cuda check      # Linux NVIDIA RTX PRO 6000 Blackwell (CUDA)
./scripts/remote.sh mbp check       # macOS Apple M5 Pro (Metal + .app/.dmg)
```
