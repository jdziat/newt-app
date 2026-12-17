#!/usr/bin/env bash
# Build and verify Newt.app and Newt-<version>-macos-<arch>.dmg on macOS.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(uname -m)"
APP="$ROOT/dist/Newt.app"
DMG="$ROOT/dist/Newt-${VERSION}-macos-${ARCH}.dmg"
SIGN_ID="${MACOS_SIGN_IDENTITY:--}"

echo "==> Building release newt-app (Metal)..."
NEWT_PORTABLE=1 cargo build --release -p newt-app --features metal

rm -rf "$APP" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources"

cp "$ROOT/target/release/newt-app" "$APP/Contents/MacOS/newt-app"
chmod +x "$APP/Contents/MacOS/newt-app"

# Locate built libnewt_ffi.dylib from release build outputs
FFI_DYLIB=""
if [ -f "$ROOT/target/release/libnewt_ffi.dylib" ]; then
  FFI_DYLIB="$ROOT/target/release/libnewt_ffi.dylib"
else
  FFI_DYLIB="$(find "$ROOT/target/release/build" -name 'libnewt_ffi.dylib' | head -n 1)"
fi
[ -n "$FFI_DYLIB" ] && [ -f "$FFI_DYLIB" ] || { echo "FAIL: libnewt_ffi.dylib not found" >&2; exit 1; }
cp "$FFI_DYLIB" "$APP/Contents/Frameworks/libnewt_ffi.dylib"

sed "s/__VERSION__/${VERSION}/g" "$ROOT/packaging/macos/Info.plist" > "$APP/Contents/Info.plist"
cp "$ROOT/assets/icons/newt.svg" "$APP/Contents/Resources/newt.svg"

echo "==> Codesigning ($SIGN_ID)..."
if [ "$SIGN_ID" = "-" ]; then
  codesign --force --sign - "$APP/Contents/Frameworks/libnewt_ffi.dylib"
  codesign --force --sign - "$APP/Contents/MacOS/newt-app"
  codesign --force --sign - "$APP"
else
  codesign --force --options runtime --timestamp --sign "$SIGN_ID" "$APP/Contents/Frameworks/libnewt_ffi.dylib"
  codesign --force --options runtime --timestamp --entitlements "$ROOT/packaging/macos/entitlements.plist" --sign "$SIGN_ID" "$APP/Contents/MacOS/newt-app"
  codesign --force --options runtime --timestamp --entitlements "$ROOT/packaging/macos/entitlements.plist" --sign "$SIGN_ID" "$APP"
fi

echo "==> Running clean-room bundle audit..."
"$ROOT/scripts/verify-bundle.sh" "$APP"

echo "==> Creating DMG: $DMG"
STAGING="$(mktemp -d)"
trap 'rm -rf "$STAGING"' EXIT
cp -R "$APP" "$STAGING/Newt.app"
ln -s /Applications "$STAGING/Applications"
hdiutil create -volname "Newt ${VERSION}" -srcfolder "$STAGING" -ov -format UDZO "$DMG"

ls -lh "$DMG"
echo "PASS: macOS bundle ready at $DMG"
