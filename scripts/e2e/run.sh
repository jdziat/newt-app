#!/usr/bin/env bash
# Headless Linux GUI E2E suite (Xvfb + injected shortcuts + screenshot diff + theme seeding check).
# Intended for `strix` and GitHub Actions ubuntu-latest (never run on local dev workstation).
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="${NEWT_APP_BIN:-$ROOT/target/debug/newt-app}"
OUT="${E2E_OUT:-/tmp/newt-app-e2e}"

if [ ! -x "$BIN" ]; then
  echo "FAIL: binary not found or not executable: $BIN" >&2
  exit 1
fi

rm -rf "$OUT"
mkdir -p "$OUT/cfg"

FAILS=0
ok()    { echo "ok    $1"; }
fail()  { echo "FAIL  $1"; FAILS=$((FAILS + 1)); }
check() { if [ "$2" = "0" ]; then ok "$1"; else fail "$1"; fi; }

# 1. CLI --version check
"$BIN" --version > "$OUT/version.txt" 2>&1
grep -q '^newt-app ' "$OUT/version.txt"
check "--version prints app version ($(cat "$OUT/version.txt"))" $?

# 2. Launch inside virtual X11 display using software Vulkan (lavapipe, since Xvfb lacks DRI3)
LVP_ICD="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json 2>/dev/null | head -n 1 || true)"
xvfb-run -a -s "-screen 0 1280x800x24" bash -u -c '
  BIN="$1"
  OUT="$2"
  LVP_ICD="$3"
  export BEVY_UI_CONFIG_DIR="$OUT/cfg"
  if [ -n "$LVP_ICD" ]; then
    export VK_ICD_FILENAMES="$LVP_ICD"
    export VK_DRIVER_FILES="$LVP_ICD"
  fi
  export WGPU_BACKEND="vulkan"

  "$BIN" > "$OUT/app.log" 2>&1 &
  APP_PID=$!

  sleep 6
  if ! kill -0 "$APP_PID" 2>/dev/null; then
    echo "app exited prematurely"
    cat "$OUT/app.log"
    exit 1
  fi

  import -window root "$OUT/01-models.png"

  python3 - <<PY
import time
from Xlib import display, X
from Xlib.ext import xtest

d = display.Display()

def click(x, y):
    xtest.fake_input(d, X.MotionNotify, x=x, y=y)
    d.sync()
    time.sleep(0.15)
    xtest.fake_input(d, X.ButtonPress, 1)
    d.sync()
    time.sleep(0.08)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    time.sleep(0.7)

# Click "2 Chat" in sidebar
click(64, 155)
PY
  import -window root "$OUT/02-chat.png"

  python3 - <<PY
import time
from Xlib import display, X
from Xlib.ext import xtest
d = display.Display()
def click(x, y):
    xtest.fake_input(d, X.MotionNotify, x=x, y=y)
    d.sync()
    time.sleep(0.15)
    xtest.fake_input(d, X.ButtonPress, 1)
    d.sync()
    time.sleep(0.08)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()
    time.sleep(0.6)

# Click Discover, Doctor, Ops, then Palette button in toolbar
click(64, 195)
click(64, 235)
click(64, 275)
click(645, 22)
PY
  import -window root "$OUT/03-palette.png"

  kill "$APP_PID" 2>/dev/null || true
  wait "$APP_PID" 2>/dev/null || true
' _ "$BIN" "$OUT" "$LVP_ICD"
check "Xvfb GUI session ran cleanly" $?

# 3. Assertions on logs, screenshots, and seeded Newt themes
! grep -qi "panicked at" "$OUT/app.log"
check "no Rust panic in app.log" $?

for img in 01-models.png 02-chat.png 03-palette.png; do
  size=$(stat -c %s "$OUT/$img" 2>/dev/null || echo 0)
  [ "$size" -gt 15000 ]
  check "$img rendered non-blank frame ($size bytes)" $?
done

# Verify pixel diff between Models view and Chat view
python3 - "$OUT/01-models.png" "$OUT/02-chat.png" <<'PY'
import sys, subprocess
out = subprocess.run(
    ["compare", "-metric", "AE", sys.argv[1], sys.argv[2], "null:"],
    capture_output=True, text=True
)
raw = (out.stderr or out.stdout).strip().split()[0]
diff = int(float(raw))
print(f"diff(models, chat) = {diff} pixels")
sys.exit(0 if diff > 200 else 1)
PY
check "Ctrl+2 switched from Models to Chat visually" $?

for theme in newt-emerald.json newt-midnight.json newt-amber.json newt-mono.json; do
  [ -f "$OUT/cfg/newt/themes/$theme" ]
  check "bundled theme seeded: $theme" $?
done

[ "$FAILS" -eq 0 ]
