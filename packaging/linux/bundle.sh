#!/usr/bin/env bash
# Build and verify Linux release tarball (.tar.gz), .deb package, and AppImage (if appimagetool is available).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(uname -m)"
BACKEND="${NEWT_BACKEND:-vulkan}"
FEATURES="${BACKEND},dynamic-backends"
STAGE_NAME="newt-app-${VERSION}-linux-${ARCH}-${BACKEND}"
STAGE_DIR="$ROOT/dist/${STAGE_NAME}"

echo "==> Building release newt-app (${FEATURES})..."
NEWT_PORTABLE="${NEWT_PORTABLE:-1}" cargo build --release -p newt-app --features "$FEATURES"

rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/bin" "$STAGE_DIR/lib" "$STAGE_DIR/share/applications" "$STAGE_DIR/share/icons/hicolor/scalable/apps"

cp "$ROOT/target/release/newt-app" "$STAGE_DIR/bin/newt-app"
chmod +x "$STAGE_DIR/bin/newt-app"

# Copy libnewt_ffi.so + dynamic ggml/llama shared libs from release build
LIB_SRC="$(find "$ROOT/target/release/build" -type d -path '*/newt-sys/*/out/lib' | head -n 1 || true)"
if [ -n "$LIB_SRC" ] && [ -d "$LIB_SRC" ]; then
  cp -a "$LIB_SRC"/*.so* "$STAGE_DIR/lib/" 2>/dev/null || true
else
  cp -a "$ROOT/target/release"/lib*.so* "$STAGE_DIR/lib/" 2>/dev/null || true
fi

cp "$ROOT/packaging/linux/newt-app.desktop" "$STAGE_DIR/share/applications/newt-app.desktop"
cp "$ROOT/assets/icons/newt.svg" "$STAGE_DIR/share/icons/hicolor/scalable/apps/newt-app.svg"

echo "==> Running clean-room bundle audit..."
"$ROOT/scripts/verify-bundle.sh" "$STAGE_DIR"

TARBALL="$ROOT/dist/${STAGE_NAME}.tar.gz"
tar -C "$ROOT/dist" -czf "$TARBALL" "$STAGE_NAME"
echo "ok    tarball: $TARBALL"

# Build .deb package if dpkg-deb is installed
if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_ARCH="amd64"
  [ "$ARCH" = "aarch64" ] && DEB_ARCH="arm64"
  DEB_ROOT="$ROOT/dist/deb-${BACKEND}"
  rm -rf "$DEB_ROOT"
  mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/usr/bin" "$DEB_ROOT/usr/lib/newt-app" "$DEB_ROOT/usr/share/applications" "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps"
  cp "$STAGE_DIR/bin/newt-app" "$DEB_ROOT/usr/lib/newt-app/newt-app"
  cp -a "$STAGE_DIR/lib/"*.so* "$DEB_ROOT/usr/lib/newt-app/"
  ln -sf ../lib/newt-app/newt-app "$DEB_ROOT/usr/bin/newt-app"
  cp "$STAGE_DIR/share/applications/newt-app.desktop" "$DEB_ROOT/usr/share/applications/newt-app.desktop"
  cp "$STAGE_DIR/share/icons/hicolor/scalable/apps/newt-app.svg" "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/newt-app.svg"
  cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: newt-app
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Depends: libxkbcommon-x11-0
Maintainer: Jordan Dziat <jdziat@users.noreply.github.com>
Description: Native desktop GUI for Newt local LLM inference and GGUF diagnostics (${BACKEND})
EOF
  DEB_OUT="$ROOT/dist/newt-app_${VERSION}_${DEB_ARCH}_${BACKEND}.deb"
  dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB_OUT"
  echo "ok    deb: $DEB_OUT"
fi

# Build AppImage if appimagetool is available
if command -v appimagetool >/dev/null 2>&1; then
  APPDIR="$ROOT/dist/Newt.AppDir"
  rm -rf "$APPDIR"
  mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib"
  cp "$STAGE_DIR/bin/newt-app" "$APPDIR/usr/bin/newt-app"
  cp -a "$STAGE_DIR/lib/"*.so* "$APPDIR/usr/lib/"
  cp "$ROOT/packaging/linux/AppRun" "$APPDIR/AppRun"
  chmod +x "$APPDIR/AppRun"
  cp "$ROOT/packaging/linux/newt-app.desktop" "$APPDIR/newt-app.desktop"
  cp "$ROOT/assets/icons/newt.svg" "$APPDIR/newt-app.svg"
  APPIMG="$ROOT/dist/Newt-${VERSION}-${ARCH}-${BACKEND}.AppImage"
  ARCH="$ARCH" appimagetool "$APPDIR" "$APPIMG"
  echo "ok    AppImage: $APPIMG"
fi

ls -lh "$ROOT/dist"
