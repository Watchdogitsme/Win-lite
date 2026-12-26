#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-0.4.6}"
ARCH="${2:-all}"
SUITE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/win-lite-target}"
BIN_DIR="$SUITE_DIR/bin"
DIST_DIR="$SUITE_DIR/dist"
SUITE_BINS=(quicksearch.exe rust-explorer.exe rust-taskbar.exe win-lite-settings.exe)

SHIM_DIR="$TARGET_DIR/.tool-shims"
mkdir -p "$SHIM_DIR"
for tool in x86_64-w64-mingw32-dlltool i686-w64-mingw32-dlltool; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf '#!/bin/sh\nexec zig dlltool "$@"\n' > "$SHIM_DIR/$tool"
    chmod +x "$SHIM_DIR/$tool"
  fi
done
export PATH="$SHIM_DIR:$PATH"

cd "$SUITE_DIR"

LOCAL_SIGN=0
if [[ -n "${SIGN_CERT_PFX:-}" || ( -n "${SIGN_CERT_FILE:-}" && -n "${SIGN_KEY_FILE:-}" ) ]]; then
  LOCAL_SIGN=1
fi

mkdir -p "$DIST_DIR"
rm -f "$DIST_DIR/SHA256SUMS.txt"

ARCH_LIST=()
case "$ARCH" in
  all) ARCH_LIST=(x64 x86 arm64) ;;
  x64|x86|arm64) ARCH_LIST=("$ARCH") ;;
  *)
    echo "Usage: $0 [VERSION] [x64|x86|arm64|all]" >&2
    exit 1
    ;;
esac

SUM_FILES=()

package_arch() {
  local arch="$1"
  local target=""
  local payload_dir=""
  local portable_label=""
  case "$arch" in
    x64)
      target="x86_64-pc-windows-gnu"
      payload_dir="$BIN_DIR"
      portable_label="win64"
      ;;
    x86)
      target="i686-pc-windows-gnullvm"
      payload_dir="$BIN_DIR/x86"
      portable_label="win32"
      ;;
    arm64)
      target="aarch64-pc-windows-gnullvm"
      payload_dir="$BIN_DIR/arm64"
      portable_label="arm64"
      ;;
  esac

  echo "==> Building Win-Lite suite binaries ($arch)..."
  bash "$SUITE_DIR/scripts/build_all.sh" "$arch"

  if [[ "$LOCAL_SIGN" -eq 1 ]]; then
    echo "==> Signing inner suite binaries ($arch) locally before bundling..."
    bash "$SUITE_DIR/scripts/sign_local.sh" \
      "$payload_dir/quicksearch.exe" \
      "$payload_dir/rust-explorer.exe" \
      "$payload_dir/rust-taskbar.exe" \
      "$payload_dir/win-lite-settings.exe"
  fi

  echo "==> Building self-contained WinLite-Setup.exe (v${VERSION}, ${arch})..."
  CARGO_TARGET_DIR="$TARGET_DIR" WINLITE_PAYLOAD_DIR="$payload_dir" \
    cargo zigbuild --release --target "$target" -p win-lite-installer

  local setup_name="WinLite-Setup-v${VERSION}-${arch}.exe"
  local portable_name="WinLite-v${VERSION}-${portable_label}-portable.zip"
  local setup_src="$TARGET_DIR/$target/release/WinLite-Setup.exe"
  local setup_out="$DIST_DIR/$setup_name"
  local portable_out="$DIST_DIR/$portable_name"

  rm -f "$setup_out" "$portable_out"
  cp -f "$setup_src" "$setup_out"

  if [[ "$LOCAL_SIGN" -eq 1 ]]; then
    echo "==> Signing $setup_name locally..."
    bash "$SUITE_DIR/scripts/sign_local.sh" "$setup_out"
  fi

  if [[ "$arch" == "x64" ]]; then
    cp -f "$setup_out" "$BIN_DIR/WinLite-Setup.exe"
  fi

  echo "==> Packaging portable ZIP ($portable_name)..."
  local stage
  stage="$(mktemp -d)"
  mkdir -p "$stage/win-lite/bin" "$stage/win-lite/scripts" \
    "$stage/win-lite/quicksearch/scripts" \
    "$stage/win-lite/rust-explorer/scripts" \
    "$stage/win-lite/rust-taskbar/scripts"

  for exe in "${SUITE_BINS[@]}"; do
    cp -f "$payload_dir/$exe" "$stage/win-lite/bin/$exe"
  done
  cp -f "$SUITE_DIR/scripts/install_all.ps1" "$stage/win-lite/scripts/"
  cp -f "$SUITE_DIR/quicksearch/scripts/integrate_windows.ps1" "$stage/win-lite/quicksearch/scripts/"
  cp -f "$SUITE_DIR/rust-explorer/scripts/set_default_explorer.ps1" "$stage/win-lite/rust-explorer/scripts/"
  cp -f "$SUITE_DIR/rust-taskbar/scripts/integrate_taskbar.ps1" "$stage/win-lite/rust-taskbar/scripts/"
  cp -f "$SUITE_DIR/README.md" "$stage/win-lite/"
  if [[ -f "$SUITE_DIR/CODE_SIGNING.md" ]]; then
    cp -f "$SUITE_DIR/CODE_SIGNING.md" "$stage/win-lite/"
  fi

  (cd "$stage" && zip -r -9 "$portable_out" win-lite >/dev/null)
  rm -rf "$stage"

  SUM_FILES+=("$setup_name" "$portable_name")
}

for a in "${ARCH_LIST[@]}"; do
  package_arch "$a"
done

(cd "$DIST_DIR" && sha256sum "${SUM_FILES[@]}" | sort -k2 > SHA256SUMS.txt)

echo ""
echo "==> Release artifacts ready in $DIST_DIR:"
ls -lh "$DIST_DIR"
echo ""
echo "Checksum verification:"
cat "$DIST_DIR/SHA256SUMS.txt"
