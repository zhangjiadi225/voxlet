#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STUDIO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$STUDIO_DIR/../.." && pwd)"
BIN="${VOXLET_BIN:-$REPO_ROOT/target/debug/voxlet}"
PUB_DIR="$STUDIO_DIR/public"
BUILD_ONLY=0

if [[ "${1:-}" == "--build-only" ]]; then
  BUILD_ONLY=1
elif [[ -n "${1:-}" ]]; then
  echo "Usage: $0 [--build-only]" >&2
  exit 1
fi

if [[ ! -x "$BIN" ]]; then
  if [[ -n "${VOXLET_BIN:-}" ]]; then
    echo "VOXLET_BIN is not executable: $BIN" >&2
    exit 1
  fi
  echo "Building voxlet CLI (development)..."
  (cd "$REPO_ROOT" && cargo build --locked -p voxlet-cli)
fi

mkdir -p "$PUB_DIR"

# Remove obsolete scene bundles and any legacy public/wasm copy (Vite serves /voxlet-wasm directly).
rm -f "$PUB_DIR/juniper-stage.vxc" "$PUB_DIR/playground/featured-shanhai.vxc" "$PUB_DIR/playground/featured-shanhai.png" \
  "$PUB_DIR/waterside-tavern.vxc" "$PUB_DIR/qingming-rainbow-bridge.vxc" \
  "$PUB_DIR/voxbot-stack-stage.vxc" "$PUB_DIR/voxbot-3d-stage.vxc" "$PUB_DIR/voxbot-turntable-stage.vxc"
# Old gallery builds also copied alternate lighting stills into the public tree.
rm -f "$PUB_DIR/playground/"{deepseek-whale,shanhai-*,bianhe-particles,study-*}.night.png
rm -rf "$PUB_DIR/wasm"

if [[ -s "$REPO_ROOT/showcase/factory/out/bundles/deepseek_whale.vxc" ]]; then
  echo "Using factory bundle deepseek_whale.vxc -> $PUB_DIR/deepseek-whale-stage.vxc ..."
  "$BIN" build "$REPO_ROOT/showcase/factory/out/bundles/deepseek_whale.vxc" --compact --out "$PUB_DIR/deepseek-whale-stage.vxc"
else
  echo "Compiling deepseek-whale-stage.vxc from the checked-in pack -> $PUB_DIR/ ..."
  "$BIN" build "$REPO_ROOT/showcase/scenes/deepseek-whale-stage/scene.json" \
    --compact --out "$PUB_DIR/deepseek-whale-stage.vxc"
fi

if [[ -s "$REPO_ROOT/showcase/factory/out/factory-report.json" ]]; then
  echo "Syncing factory Surfel 3D & sprite bundles -> $PUB_DIR/factory/ ..."
  rm -rf "$PUB_DIR/factory"
  mkdir -p "$PUB_DIR/factory/bundles" "$PUB_DIR/factory/qa"
  cp "$REPO_ROOT/showcase/factory/out/factory-report.json" "$PUB_DIR/factory/factory-report.json"
  for bundle in "$REPO_ROOT/showcase/factory/out/bundles/"*.vxc; do
    [[ -f "$bundle" ]] || continue
    "$BIN" build "$bundle" --compact --out "$PUB_DIR/factory/bundles/${bundle##*/}"
  done
  cp -f "$REPO_ROOT/showcase/factory/out/qa/"*.png "$PUB_DIR/factory/qa/" 2>/dev/null || true
fi

echo "Compiling 10 ShanHai VoxDex official MIT creatures -> $PUB_DIR/ ..."
VOXLET_BIN="$BIN" node --experimental-strip-types "$SCRIPT_DIR/bestiary/index.mjs"

VOXLET_BIN="$BIN" node "$SCRIPT_DIR/prepare-gallery.mjs"
VOXLET_BIN="$BIN" node --experimental-strip-types "$SCRIPT_DIR/featured/index.mjs"

VOXLET_BIN="$BIN" node "$SCRIPT_DIR/prepare-video-showcase.mjs"

if [[ ! -f "$STUDIO_DIR/wasm/voxlet_ffi.js" && ! -f "$REPO_ROOT/packages/web/wasm/voxlet_ffi.js" ]]; then
  echo "Note: Studio WASM not found. Run 'pnpm --filter @voxlet/studio run build:wasm' for live browser WebGPU + Pixel Lab (or 'pnpm run build:wasm' for slim render-only)."
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  echo "Studio bundle ready in $PUB_DIR"
  exit 0
fi

cd "$REPO_ROOT"
exec pnpm --filter @voxlet/studio dev
