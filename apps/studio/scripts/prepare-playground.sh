#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STUDIO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$STUDIO_DIR/../.." && pwd)"
PUB_DIR="$STUDIO_DIR/public"
MODE="${1:-dev}"

if [[ "$MODE" != "dev" && "$MODE" != "--build-only" && "$MODE" != "--pages" ]]; then
  echo "Usage: $0 [--build-only | --pages]" >&2
  exit 1
fi

cd "$REPO_ROOT"
# The workspace packages export dist/, even when served by Vite in development.
pnpm -r --filter @voxlet/protocol --filter @voxlet/web run build

# xtask packages the binary in this repository's target/ tree.
export CARGO_TARGET_DIR="$REPO_ROOT/target"
if [[ "$MODE" == "--pages" ]]; then
  cargo build --release -p voxlet-cli
  BIN="$CARGO_TARGET_DIR/release/voxlet"
else
  cargo build -p voxlet-cli
  BIN="$CARGO_TARGET_DIR/debug/voxlet"
fi

if command -v wasm-bindgen >/dev/null && [[ -d "$(rustc --print target-libdir --target wasm32-unknown-unknown)" ]]; then
  if [[ "$MODE" == "--pages" ]]; then
    pnpm run build:wasm:studio
  else
    cargo build -p voxlet-ffi --target wasm32-unknown-unknown --features web-compiler
    wasm-bindgen --target web --out-dir "$STUDIO_DIR/wasm" \
      "$CARGO_TARGET_DIR/wasm32-unknown-unknown/debug/voxlet_ffi.wasm"
  fi
else
  echo "Studio requires wasm32-unknown-unknown and wasm-bindgen-cli matching Cargo.lock for live editing." >&2
  # A standalone preparation must not report success with stale compiler files.
  if [[ "$MODE" != "dev" ]]; then
    exit 1
  fi
  echo "Using the existing render-only Web package, or Metal previews when unavailable." >&2
  # Never silently pick up a previous checkout's Studio compiler.
  export VOXLET_STUDIO_RENDER_ONLY=1
fi

# Vite maps only current catalog entries, even if an old build left files in public/.
mkdir -p "$PUB_DIR/authoring/vessel" "$PUB_DIR/authoring/flex"
# Keep the inspector's tool names, descriptions and parameter schemas in sync with this CLI.
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | "$BIN" mcp | node -e '
  const { result } = JSON.parse(require("node:fs").readFileSync(0, "utf8"));
  if (!result?.tools?.length) throw new Error("Empty MCP tool catalog");
  process.stdout.write(JSON.stringify(result.tools));
' > "$PUB_DIR/mcp-tools.json"
node examples/authoring/vessel/points.mjs > "$PUB_DIR/authoring/vessel/entity.json"
# The flexible sleeve demonstrates binding without a check policy.
echo '{}' > "$PUB_DIR/authoring/flex/checks.json"

if [[ -s "$REPO_ROOT/examples/factory/out/bundles/deepseek_whale.vxc" ]]; then
  echo "Using full 480f Indexed-Delta deepseek_whale.vxc -> $PUB_DIR/deepseek-whale-stage.vxc ..."
  cp "$REPO_ROOT/examples/factory/out/bundles/deepseek_whale.vxc" "$PUB_DIR/deepseek-whale-stage.vxc"
else
  echo "Compiling deepseek-whale-stage.vxc (128f Indexed-Delta) -> $PUB_DIR/ ..."
  "$BIN" build "$REPO_ROOT/examples/scenes/deepseek-whale-stage/scene.json" \
    --out "$PUB_DIR/deepseek-whale-stage.vxc"
fi

echo "Compiling ShanHai VoxDex creatures -> $PUB_DIR/ ..."
CREATURES="$(node -p "require('./apps/studio/src/registries/catalog.json').shanhai.map(item => item.id).join(' ')")"
for creature in $CREATURES; do
  "$BIN" build "$REPO_ROOT/examples/packs/shanhai-dex/creatures/$creature/scene.json" \
    --out "$PUB_DIR/shanhai-${creature}.vxc"
done

echo "Compiling voxbot-turntable-stage.vxc (4-dir _dir4 turntable) -> $PUB_DIR/ ..."
"$BIN" build "$REPO_ROOT/examples/scenes/voxbot-turntable-stage/scene.json" \
  --out "$PUB_DIR/voxbot-turntable-stage.vxc"

# Video clips are local previews only. Never download them while preparing Pages.
if [[ "$MODE" == "--pages" ]]; then
  exit 0
fi

VIDEO_SHOWCASE_DIR="${VOXLET_VIDEO_SHOWCASE_DIR:-$PUB_DIR/video-showcase}"
if [[ "$VIDEO_SHOWCASE_DIR" != /* ]]; then
  VIDEO_SHOWCASE_DIR="$REPO_ROOT/$VIDEO_SHOWCASE_DIR"
fi
export VOXLET_VIDEO_SHOWCASE_DIR="$VIDEO_SHOWCASE_DIR"
if [[ "${VOXLET_SKIP_VIDEO_DOWNLOAD:-0}" != "1" ]]; then
  if [[ "$MODE" == "--build-only" ]]; then
    bash "$SCRIPT_DIR/prepare-video.sh" || echo "Optional video previews unavailable." >&2
  else
    # Let only the manifest request wait for the optional video files, never Vite startup.
    export VOXLET_STUDIO_FETCH_VIDEO=1
  fi
fi

if [[ "$MODE" == "--build-only" ]]; then
  echo "Studio bundle ready in $PUB_DIR"
  exit 0
fi

exec pnpm --filter @voxlet/studio dev
