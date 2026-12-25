#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STUDIO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$STUDIO_DIR/../.." && pwd)"
BIN="$REPO_ROOT/target/release/voxlet"
PUB_DIR="$STUDIO_DIR/public"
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

# Remove obsolete scene bundles and any legacy public/wasm copy (Vite serves /voxlet-wasm directly).
rm -f "$PUB_DIR/waterside-tavern.vxc"
rm -rf "$PUB_DIR/wasm"

echo "Compiling deepseek-whale-stage.vxc (128f RGBA8) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/deepseek-whale-stage/scene.json" \
  --out "$PUB_DIR/deepseek-whale-stage.vxc"

echo "Compiling 10 ShanHai VoxDex official MIT creatures -> $PUB_DIR/ ..."
for creature in jiuwei bifang danfeng feiyi huodou yinglong dijiang kun feifei baize; do
  "$BIN" build "$REPO_ROOT/examples/packs/shanhai-dex/creatures/$creature/scene.json" \
    --out "$PUB_DIR/shanhai-${creature}.vxc"
done

echo "Compiling voxbot-3d-stage.vxc (7-bone animated 3D voxel) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/voxbot-3d-stage/scene.json" \
  --out "$PUB_DIR/voxbot-3d-stage.vxc"

echo "Compiling voxbot-stack-stage.vxc (35-slice 2.5D sprite stack) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/voxbot-stack-stage/scene.json" \
  --out "$PUB_DIR/voxbot-stack-stage.vxc"

echo "Compiling voxbot-turntable-stage.vxc (4-dir _dir4 turntable) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/voxbot-turntable-stage/scene.json" \
  --out "$PUB_DIR/voxbot-turntable-stage.vxc"

echo "Compiling qingming-rainbow-bridge.vxc (68-actor macro 3D world) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/qingming-rainbow-bridge/scene.json" \
  --out "$PUB_DIR/qingming-rainbow-bridge.vxc"

if [[ ! -f "$REPO_ROOT/packages/web/wasm/voxlet_ffi.js" ]]; then
  echo "Note: packages/web/wasm/voxlet_ffi.js not found. Run 'pnpm run build:wasm' for live browser WebGPU."
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  echo "Studio bundle ready in $PUB_DIR"
  exit 0
fi

cd "$REPO_ROOT"
exec pnpm --filter @voxlet/studio dev
