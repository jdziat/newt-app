#!/usr/bin/env bash
# Clean-room dynamic-library audit for macOS (.app) and Linux bundles.
set -euo pipefail

TARGET="${1:-}"
[ -n "$TARGET" ] || { echo "Usage: $0 <path-to-Newt.app-or-linux-bundle-dir>" >&2; exit 2; }

OS="$(uname -s)"
FAILS=0

if [ "$OS" = "Darwin" ]; then
  BIN="$TARGET/Contents/MacOS/newt-app"
  FW="$TARGET/Contents/Frameworks/libnewt_ffi.dylib"
  for f in "$BIN" "$FW"; do
    echo "=== otool -L $f ==="
    deps="$(otool -L "$f")"
    echo "$deps"
    if echo "$deps" | tail -n +2 | grep -E '/opt/homebrew|/usr/local|/Users/|libssl|libcrypto'; then
      echo "FAIL: forbidden external library reference in $f" >&2
      FAILS=$((FAILS + 1))
    fi
  done
  echo "=== --version smoke ==="
  "$BIN" --version
else
  BIN="$(find "$TARGET" -maxdepth 3 -type f -name 'newt-app' -perm -111 | head -n 1)"
  [ -n "$BIN" ] || { echo "FAIL: newt-app binary not found under $TARGET" >&2; exit 1; }
  TARGET_ABS="$(cd "$TARGET" && pwd)"
  echo "=== ldd $BIN ==="
  deps="$(ldd "$BIN")"
  echo "$deps"
  if echo "$deps" | grep -vF "$TARGET_ABS" | grep -E 'not found|/home/'; then
    echo "FAIL: missing or host-path library in $BIN" >&2
    FAILS=$((FAILS + 1))
  fi
  echo "=== --version smoke ==="
  "$BIN" --version
fi

[ "$FAILS" -eq 0 ]
echo "PASS: clean-room bundle audit succeeded."
