#!/usr/bin/env bash
# macOS GUI smoke test (run on MacBook Pro or macos-latest CI).
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
if [ -n "${NEWT_APP_BIN:-}" ]; then
  BIN="$NEWT_APP_BIN"
elif [ -x "$ROOT/dist/Newt.app/Contents/MacOS/newt-app" ]; then
  BIN="$ROOT/dist/Newt.app/Contents/MacOS/newt-app"
elif [ -x "$ROOT/target/release/newt-app" ]; then
  BIN="$ROOT/target/release/newt-app"
else
  BIN="$ROOT/target/debug/newt-app"
fi

OUT="${SMOKE_OUT:-/tmp/newt-app-smoke}"
rm -rf "$OUT"
mkdir -p "$OUT/cfg"

FAILS=0
ok()    { echo "ok    $1"; }
fail()  { echo "FAIL  $1"; FAILS=$((FAILS + 1)); }
check() { if [ "$2" = "0" ]; then ok "$1"; else fail "$1"; fi; }

"$BIN" --version > "$OUT/version.txt" 2>&1
grep -q '^newt-app ' "$OUT/version.txt"
check "--version prints version ($(cat "$OUT/version.txt"))" $?

BEVY_UI_CONFIG_DIR="$OUT/cfg" "$BIN" > "$OUT/app.log" 2>&1 &
PID=$!
sleep 8

kill -0 "$PID" 2>/dev/null
check "newt-app is alive after 8s" $?

screencapture -x "$OUT/newt-app.png" 2>"$OUT/cap.err" || true
kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true

! grep -qi "panicked at" "$OUT/app.log"
check "no Rust panic in app.log" $?

for theme in newt-emerald.json newt-midnight.json newt-amber.json newt-mono.json; do
  [ -f "$OUT/cfg/newt/themes/$theme" ]
  check "bundled theme seeded: $theme" $?
done

if [ -f "$OUT/newt-app.png" ]; then
  size=$(stat -f %z "$OUT/newt-app.png" 2>/dev/null || echo 0)
  [ "$size" -gt 20000 ]
  check "screencapture captured non-blank screen ($size bytes)" $?
else
  echo "note  screencapture skipped (no GUI session / screen recording permission over headless SSH)"
fi

[ "$FAILS" -eq 0 ]
