#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STUDIO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$STUDIO_DIR/../.." && pwd)"
DIST_DIR="$STUDIO_DIR/dist"
SITE_DIR="$REPO_ROOT/apps/website/dist"
BASE_PATH="${VITE_BASE_PATH:-/voxlet/}"
BASE_PATH="${BASE_PATH%/}/"
if [[ $# -gt 1 || ( $# -eq 1 && "$1" != "--build-only" ) ]]; then
  echo "Usage: $0 [--build-only]" >&2
  exit 1
fi

echo "=== [1/4] Building the homepage and Playground under $BASE_PATH ==="
cd "$REPO_ROOT"
pnpm -r --filter '@voxlet/protocol' --filter '@voxlet/web' build
# The homepage type checker and bundler need the same bindings as Studio.
mkdir -p "$REPO_ROOT/apps/website/wasm"
cp -R "$STUDIO_DIR/wasm/." "$REPO_ROOT/apps/website/wasm/"
VITE_BASE_PATH="$BASE_PATH" VOXLET_WASM_DIR="$STUDIO_DIR/wasm" pnpm --filter '@voxlet/website' run build
VITE_BASE_PATH="${BASE_PATH}playground/" pnpm --filter '@voxlet/studio' run build

echo "=== [2/4] Verifying required GitHub Pages artifacts ==="
for required in \
  "$SITE_DIR/index.html" \
  "$SITE_DIR/mark.svg" \
  "$SITE_DIR/art/welcome.vxc" \
  "$SITE_DIR/art/after-rain.vxc" \
  "$SITE_DIR/art/landscape.vxc" \
  "$SITE_DIR/art/window.json" \
  "$SITE_DIR/art/harbor.png" \
  "$SITE_DIR/art/islands.png" \
  "$SITE_DIR/art/horizon.png" \
  "$SITE_DIR/art/stride.png" \
  "$DIST_DIR/index.html" \
  "$DIST_DIR/playground/index.json" \
  "$DIST_DIR/voxlet-wasm/voxlet_ffi.js" \
  "$DIST_DIR/voxlet-wasm/voxlet_ffi_bg.wasm" \
  "$DIST_DIR/deepseek-whale-stage.vxc" \
  "$DIST_DIR/playground/shanhai-jiuwei-sample.png" \
  "$DIST_DIR/samples/juniper.glb" \
  "$DIST_DIR/playground/shanhai-jiuwei.png" \
  "$DIST_DIR/playground/shanhai-jiuwei.night.png"; do
  if [[ ! -s "$required" ]]; then
    echo "error: missing required build output: $required" >&2
    exit 1
  fi
done
node --experimental-strip-types --input-type=module - "$DIST_DIR/playground" <<'JS'
import { readScene } from './apps/studio/scripts/featured/library.mjs';
import { sharedScenes } from './apps/studio/src/registries/featured/bestiary.ts';
for (const id of sharedScenes) await readScene(process.argv[2], id);
JS
if [[ -s "$DIST_DIR/factory/factory-report.json" ]]; then
  for opt in \
    "$DIST_DIR/factory/bundles/nailong_3d.vxc" \
    "$DIST_DIR/factory/bundles/car_concept_3d.vxc" \
    "$DIST_DIR/factory/bundles/claude_pet.vxc" \
    "$DIST_DIR/factory/bundles/gemini_pet.vxc" \
    "$DIST_DIR/factory/bundles/qwen_pet.vxc" \
    "$DIST_DIR/factory/bundles/gpt_pet.vxc" \
    "$DIST_DIR/factory/bundles/kimi_pet.vxc"; do
    if [[ ! -s "$opt" ]]; then
      echo "error: factory-report.json is present but missing bundle: $opt" >&2
      exit 1
    fi
  done
else
  echo "Note: optional showcase/factory/out bundles not staged (run 'bash showcase/factory/run-factory-bench.sh' first to include them)."
fi
for sym in convertImageToVxc convertMeshToVxc convertMeshToSurfelVxc; do
  if ! grep -q "export function ${sym}(" "$DIST_DIR/voxlet-wasm/voxlet_ffi.js"; then
    echo "error: $DIST_DIR/voxlet-wasm/voxlet_ffi.js is missing Studio compiler export '${sym}' (slim render-only WASM detected). Run 'pnpm --filter @voxlet/studio run build:wasm' before deploying Pages." >&2
    exit 1
  fi
done
for creature in jiuwei bifang danfeng feiyi huodou yinglong dijiang kun feifei baize; do
  if [[ ! -s "$DIST_DIR/shanhai-${creature}.vxc" ]]; then
    echo "error: missing required build output: $DIST_DIR/shanhai-${creature}.vxc" >&2
    exit 1
  fi
done

for asset in playground/featured-lake.png playground/airmail.png playground/deepseek-whale{,.night}.png \
  playground/styles/{anime,cinematic,classic,cozy,hibit-3d,illustration,isometric,particle,retro,voxel}.png; do
  if [[ ! -s "$DIST_DIR/$asset" ]]; then
    echo "error: missing required build output: $DIST_DIR/$asset" >&2
    exit 1
  fi
done

echo "=== [3/4] Staging the combined site in $SITE_DIR ==="
PLAYGROUND_DIR="$SITE_DIR/playground"
mkdir "$PLAYGROUND_DIR"
cp -R "$DIST_DIR/." "$PLAYGROUND_DIR/"
# Only the combined Pages site shares the homepage's tab icon.
sed '/<\/head>/i\
    <link rel="icon" href="../mark.svg" />
' "$DIST_DIR/index.html" > "$PLAYGROUND_DIR/index.html"
# A direct deploy can copy a stale public bundle without running prepare-playground.sh.
rm -f "$PLAYGROUND_DIR/voxbot-stack-stage.vxc" "$PLAYGROUND_DIR/voxbot-3d-stage.vxc" "$PLAYGROUND_DIR/voxbot-turntable-stage.vxc"
rm -rf "$PLAYGROUND_DIR/wasm" "$PLAYGROUND_DIR/voxlet-wasm/voxlet_ffi.wasm" "$PLAYGROUND_DIR/factory/bundles/deepseek_whale.vxc" "$PLAYGROUND_DIR/video-showcase"
# Only local builds include offline video clips. Keep the public library lookup valid.
mkdir "$PLAYGROUND_DIR/video-showcase"
printf '{"items":[]}\n' > "$PLAYGROUND_DIR/video-showcase/manifest.json"
cp "$REPO_ROOT/LICENSE" "$SITE_DIR/"
# Keep credits alongside the gallery, even when public/ starts empty.
cp "$REPO_ROOT/LICENSE" "$PLAYGROUND_DIR/"
while IFS= read -r notice; do
  mkdir -p "$PLAYGROUND_DIR/$(dirname "$notice")"
  cp "$notice" "$PLAYGROUND_DIR/$notice"
done < <(git ls-files 'showcase/*NOTICE.md')
touch "$SITE_DIR/.nojekyll"
du -sh "$SITE_DIR"
if [[ "${1:-}" == "--build-only" ]]; then
  exit 0
fi

echo "=== [4/4] Publishing to origin/gh-pages ==="
REMOTE_URL="$(git remote get-url origin)"
SHORT_SHA="$(git rev-parse --short HEAD)"
WORK_GIT="$(mktemp -d)"
trap 'rm -rf "$WORK_GIT"' EXIT
if git ls-remote --exit-code --heads "$REMOTE_URL" gh-pages >/dev/null 2>&1; then
  git clone --depth 1 --branch gh-pages "$REMOTE_URL" "$WORK_GIT"
  find "$WORK_GIT" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
else
  git -C "$WORK_GIT" init -b gh-pages
  git -C "$WORK_GIT" remote add origin "$REMOTE_URL"
fi

cp -R "$SITE_DIR/." "$WORK_GIT/"
cd "$WORK_GIT"
git add -A
if git diff --cached --quiet; then
  echo "No changes to publish on gh-pages."
  exit 0
fi

git commit -m "deploy: publish Voxlet website and Playground ($SHORT_SHA)"
git push -u origin gh-pages
echo "Published Voxlet at $BASE_PATH and Playground at ${BASE_PATH}playground/"
