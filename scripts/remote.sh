#!/usr/bin/env bash
# Sync and run build/test/e2e/bundle tasks on remote nodes (strix, cuda, mbp).
# Keeps the local machine idle so other agents' work is never interrupted.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PARENT_DIR="$(cd "$ROOT_DIR/.." && pwd)"

NEWT_APP_DIR="${NEWT_APP_DIR:-$ROOT_DIR}"
BEVY_UI_DIR="${BEVY_UI_DIR:-$PARENT_DIR/bevy-ui}"
NEWT_DIR="${NEWT_DIR:-$PARENT_DIR/newt}"

NODE="${1:-}"
CMD="${2:-}"
shift $(( $# >= 2 ? 2 : $# )) || true

usage() {
  cat <<'EOF'
Usage: scripts/remote.sh <strix|cuda|mbp|all> <action> [args...]

Actions:
  sync [--full]   Mirror newt-app (and with --full, bevy-ui + newt) to remote ~/newt-workspace
  check           Sync newt-app and run `cargo check --workspace`
  test [args...]  Sync newt-app and run `cargo test --workspace [args...]`
  fmt             Sync newt-app and run `cargo fmt --all --check`
  clippy          Sync newt-app and run `cargo clippy --workspace --all-targets`
  build [args...] Sync newt-app and run `cargo build [args...]`
  e2e             Run GUI E2E / smoke suite on the target node
  bundle          Build native OS bundle on the target node
  run <shell-cmd> Run an arbitrary command inside ~/newt-workspace/newt-app
EOF
  exit 2
}

[ -n "$NODE" ] && [ -n "$CMD" ] || usage

if [ "$NODE" = "all" ]; then
  for n in strix cuda mbp; do
    echo "================ [$n] $CMD $* ================"
    "$0" "$n" "$CMD" "$@"
  done
  exit 0
fi

case "$NODE" in
  strix)
    SSH_HOST="${STRIX_HOST:-jdziat@192.168.16.152}"
    REMOTE_PATH_EXPORT='export PATH="$HOME/.cargo/bin:/opt/rocm/bin:/usr/local/bin:$PATH"'
    ;;
  cuda)
    SSH_HOST="${CUDA_HOST:-jdziat@192.168.48.92}"
    REMOTE_PATH_EXPORT='export PATH="$HOME/.cargo/bin:/usr/local/cuda/bin:/usr/local/bin:$PATH"'
    ;;
  mbp)
    SSH_HOST="${MBP_HOST:-jdziat@192.168.51.246}"
    REMOTE_PATH_EXPORT='export PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"'
    ;;
  *)
    echo "Unknown node: $NODE" >&2
    usage
    ;;
esac

REMOTE_WS='~/newt-workspace'
SSH_OPTS=(-o BatchMode=yes -o ConnectTimeout=10)

remote_exec() {
  local body="$1"
  ssh "${SSH_OPTS[@]}" "$SSH_HOST" "$REMOTE_PATH_EXPORT; mkdir -p $REMOTE_WS/newt-app; cd $REMOTE_WS/newt-app; $body"
}

sync_repo() {
  local src="$1"
  local name="$2"
  shift 2
  ssh "${SSH_OPTS[@]}" "$SSH_HOST" "mkdir -p $REMOTE_WS/$name"
  rsync -az --delete \
    --exclude '/target' \
    --exclude '/build' \
    --exclude '/build-*' \
    --exclude '/dist' \
    --exclude '/.git' \
    --exclude '/.scratch' \
    --exclude '*.gguf' \
    "$@" \
    "$src/" "$SSH_HOST:$REMOTE_WS/$name/"
}

sync_workspace() {
  local full="${1:-0}"
  sync_repo "$NEWT_APP_DIR" "newt-app"
  if [ "$full" = "1" ]; then
    sync_repo "$BEVY_UI_DIR" "bevy-ui"
    sync_repo "$NEWT_DIR" "newt" --exclude '/models' --exclude '/.rocprofv3'
  else
    # Ensure sibling repos exist at least once on the node.
    if ! ssh "${SSH_OPTS[@]}" "$SSH_HOST" "test -f $REMOTE_WS/bevy-ui/Cargo.toml && test -f $REMOTE_WS/newt/CMakeLists.txt"; then
      echo "[$NODE] First-time sync of sibling repos (bevy-ui, newt)..."
      sync_repo "$BEVY_UI_DIR" "bevy-ui"
      sync_repo "$NEWT_DIR" "newt" --exclude '/models' --exclude '/.rocprofv3'
    fi
  fi
}

case "$CMD" in
  sync)
    if [ "${1:-}" = "--full" ]; then
      sync_workspace 1
    else
      sync_workspace 0
    fi
    ;;
  check)
    sync_workspace 0
    remote_exec "cargo check --workspace $*"
    ;;
  test)
    sync_workspace 0
    remote_exec "cargo test --workspace $*"
    ;;
  fmt)
    sync_workspace 0
    remote_exec "cargo fmt --all --check"
    ;;
  clippy)
    sync_workspace 0
    remote_exec "cargo clippy --workspace --all-targets $*"
    ;;
  build)
    sync_workspace 0
    remote_exec "cargo build $*"
    ;;
  e2e)
    sync_workspace 0
    if [ "$NODE" = "mbp" ]; then
      remote_exec "./scripts/smoke/macos.sh $*"
    else
      remote_exec "./scripts/e2e/run.sh $*"
    fi
    ;;
  bundle)
    sync_workspace 0
    if [ "$NODE" = "mbp" ]; then
      remote_exec "./packaging/macos/bundle.sh $*"
    else
      remote_exec "./packaging/linux/bundle.sh $*"
    fi
    ;;
  run)
    sync_workspace 0
    remote_exec "$*"
    ;;
  *)
    usage
    ;;
esac
