#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN="$REPO_ROOT/target/release/voxlet"
PUB_DIR="$SCRIPT_DIR/public"
BUILD_ONLY=0

if [[ "${1:-}" == "--build-only" ]]; then
  BUILD_ONLY=1
elif [[ -n "${1:-}" ]]; then
  echo "Usage: $0 [--build-only]" >&2
  exit 1
fi

if [[ ! -x "$BIN" ]]; then
  echo "Building voxlet CLI (release)..."
  (cd "$REPO_ROOT" && cargo build --release -p voxlet-cli)
fi

mkdir -p "$PUB_DIR"

echo "Compiling official Playground .vxc bundles into apps/studio/public/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/deepseek-whale-stage/scene.json" \
  --out "$PUB_DIR/deepseek-whale-stage.vxc"
"$BIN" build "$REPO_ROOT/examples/scenes/qingming-rainbow-bridge/scene.json" \
  --out "$PUB_DIR/qingming-rainbow-bridge.vxc"
"$BIN" build "$REPO_ROOT/examples/scenes/waterside-tavern/scene.json" \
  --out "$PUB_DIR/waterside-tavern.vxc"

if [[ -d "$REPO_ROOT/packages/web/wasm" ]] && [[ -f "$REPO_ROOT/packages/web/wasm/voxlet_ffi.js" ]]; then
  rm -rf "$PUB_DIR/wasm"
  mkdir -p "$PUB_DIR/wasm"
  cp -R "$REPO_ROOT/packages/web/wasm/." "$PUB_DIR/wasm/"
  echo "Copied WebGPU WASM glue -> apps/studio/public/wasm/"
else
  echo "Note: packages/web/wasm/voxlet_ffi.js not found. Playground will auto-enable Metal GPU preview fallback (install wasm-bindgen-cli and run 'pnpm run build:wasm' for live browser WebGPU)."
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  echo "Playground bundles ready in $PUB_DIR"
  exit 0
fi

cd "$REPO_ROOT"
exec pnpm --filter @voxlet/studio dev
