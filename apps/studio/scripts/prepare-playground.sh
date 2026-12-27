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
rm -f "$PUB_DIR/waterside-tavern.vxc" "$PUB_DIR/qingming-rainbow-bridge.vxc" \
  "$PUB_DIR/voxbot-stack-stage.vxc"
rm -rf "$PUB_DIR/wasm"

if [[ -s "$REPO_ROOT/showcase/factory/out/bundles/deepseek_whale.vxc" ]]; then
  echo "Using full 480f Indexed-Delta deepseek_whale.vxc -> $PUB_DIR/deepseek-whale-stage.vxc ..."
  cp "$REPO_ROOT/showcase/factory/out/bundles/deepseek_whale.vxc" "$PUB_DIR/deepseek-whale-stage.vxc"
else
  echo "Compiling deepseek-whale-stage.vxc (128f Indexed-Delta) -> $PUB_DIR/ ..."
  "$BIN" build "$REPO_ROOT/showcase/scenes/deepseek-whale-stage/scene.json" \
    --out "$PUB_DIR/deepseek-whale-stage.vxc"
fi

if [[ -s "$REPO_ROOT/showcase/factory/out/factory-report.json" ]]; then
  echo "Syncing factory Surfel 3D & sprite bundles -> $PUB_DIR/factory/ ..."
  rm -rf "$PUB_DIR/factory"
  mkdir -p "$PUB_DIR/factory/bundles" "$PUB_DIR/factory/qa"
  cp "$REPO_ROOT/showcase/factory/out/factory-report.json" "$PUB_DIR/factory/factory-report.json"
  cp -f "$REPO_ROOT/showcase/factory/out/bundles/"*.vxc "$PUB_DIR/factory/bundles/" 2>/dev/null || true
  cp -f "$REPO_ROOT/showcase/factory/out/qa/"*.png "$PUB_DIR/factory/qa/" 2>/dev/null || true
fi

echo "Compiling 10 ShanHai VoxDex official MIT creatures -> $PUB_DIR/ ..."
for creature in jiuwei bifang danfeng feiyi huodou yinglong dijiang kun feifei baize; do
  "$BIN" build "$REPO_ROOT/examples/packs/shanhai-dex/creatures/$creature/scene.json" \
    --out "$PUB_DIR/shanhai-${creature}.vxc"
done

echo "Compiling voxbot-turntable-stage.vxc (4-dir _dir4 turntable) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/voxbot-turntable-stage/scene.json" \
  --out "$PUB_DIR/voxbot-turntable-stage.vxc"

echo "Compiling voxbot-3d-stage.vxc (articulated rig with accessories) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/voxbot-3d-stage/scene.json" \
  --out "$PUB_DIR/voxbot-3d-stage.vxc"

VOXLET_BIN="$BIN" node "$SCRIPT_DIR/prepare-gallery.mjs"

VIDEO_SHOWCASE_DIR="${VOXLET_VIDEO_SHOWCASE_DIR:-$PUB_DIR/video-showcase}"
VIDEO_RELEASE_TAG="${VOXLET_VIDEO_SHOWCASE_TAG:-studio-media-v1}"
VIDEO_RELEASE_BASE="https://github.com/zhangjiadi225/voxlet/releases/download/${VIDEO_RELEASE_TAG}"
VIDEO_FILES=(
  "manifest.json"
  "thumb_20s_60fps.png"
  "source_20s_1080p60.mp4"
  "particle_reconstructed_20s_1080p60.mp4"
)
missing_video=0
for vf in "${VIDEO_FILES[@]}"; do
  if [[ ! -s "$VIDEO_SHOWCASE_DIR/$vf" ]]; then
    missing_video=1
    break
  fi
done
if [[ "$missing_video" -eq 1 ]]; then
  echo "Fetching Studio video-showcase assets from GitHub Release '${VIDEO_RELEASE_TAG}' -> $VIDEO_SHOWCASE_DIR/ ..."
  mkdir -p "$VIDEO_SHOWCASE_DIR"
  for vf in "${VIDEO_FILES[@]}"; do
    dst="$VIDEO_SHOWCASE_DIR/$vf"
    if [[ -s "$dst" ]]; then
      continue
    fi
    tmp="${dst}.tmp"
    if curl -fsSL "${VIDEO_RELEASE_BASE}/${vf}" -o "$tmp"; then
      mv "$tmp" "$dst"
    else
      rm -f "$tmp"
      echo "Warning: failed to download ${VIDEO_RELEASE_BASE}/${vf} (skipping offline video showcase asset)." >&2
    fi
  done
fi

if [[ ! -f "$STUDIO_DIR/wasm/voxlet_ffi.js" && ! -f "$REPO_ROOT/packages/web/wasm/voxlet_ffi.js" ]]; then
  echo "Note: Studio WASM not found. Run 'pnpm --filter @voxlet/studio run build:wasm' for live browser WebGPU + Pixel Lab (or 'pnpm run build:wasm' for slim render-only)."
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  echo "Studio bundle ready in $PUB_DIR"
  exit 0
fi

cd "$REPO_ROOT"
exec pnpm --filter @voxlet/studio dev
