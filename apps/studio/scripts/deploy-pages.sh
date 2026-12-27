#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STUDIO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
REPO_ROOT="$(cd "$STUDIO_DIR/../.." && pwd)"
DIST_DIR="$STUDIO_DIR/dist"
BASE_PATH="${VITE_BASE_PATH:-/voxlet/}"
REMOTE_URL="$(git -C "$REPO_ROOT" remote get-url origin)"
SHORT_SHA="$(git -C "$REPO_ROOT" rev-parse --short HEAD)"

echo "=== [1/4] Building Voxlet Studio with VITE_BASE_PATH=$BASE_PATH ==="
cd "$REPO_ROOT"
VITE_BASE_PATH="$BASE_PATH" pnpm -r --filter '@voxlet/protocol' --filter '@voxlet/web' --filter '@voxlet/studio' build

echo "=== [2/4] Verifying required GitHub Pages artifacts ==="
for required in \
  "$DIST_DIR/index.html" \
  "$DIST_DIR/voxlet-wasm/voxlet_ffi.js" \
  "$DIST_DIR/voxlet-wasm/voxlet_ffi_bg.wasm" \
  "$DIST_DIR/deepseek-whale-stage.vxc" \
  "$DIST_DIR/voxbot-turntable-stage.vxc" \
  "$DIST_DIR/samples/shanhai-jiuwei-sample.png" \
  "$DIST_DIR/samples/voxbot-sample.glb" \
  "$DIST_DIR/shanhai-media/jiuwei-day.png"; do
  if [[ ! -s "$required" ]]; then
    echo "error: missing required build output: $required" >&2
    exit 1
  fi
done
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

for asset in voxbot-3d-stage.vxc voxbot-turntable-stage.vxc media/voxbot-3d-day.png media/voxbot-3d-night.png; do
  if [[ ! -s "$DIST_DIR/$asset" ]]; then
    echo "error: missing required build output: $DIST_DIR/$asset" >&2
    exit 1
  fi
done

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT

echo "=== [3/4] Staging static site -> $STAGE_DIR (trimming duplicate bundles) ==="
cp -R "$DIST_DIR/." "$STAGE_DIR/"
# A direct deploy can copy a stale public bundle without running prepare-playground.sh.
rm -f "$STAGE_DIR/voxbot-stack-stage.vxc"
rm -rf "$STAGE_DIR/wasm" "$STAGE_DIR/voxlet-wasm/voxlet_ffi.wasm" "$STAGE_DIR/factory/bundles/deepseek_whale.vxc" "$STAGE_DIR/video-showcase"
touch "$STAGE_DIR/.nojekyll"
du -sh "$STAGE_DIR"

echo "=== [4/4] Publishing to origin/gh-pages ==="
if git ls-remote --exit-code --heads "$REMOTE_URL" gh-pages >/dev/null 2>&1; then
  WORK_GIT="$(mktemp -d)"
  trap 'rm -rf "$STAGE_DIR" "$WORK_GIT"' EXIT
  git clone --depth 1 --branch gh-pages "$REMOTE_URL" "$WORK_GIT"
  find "$WORK_GIT" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  cp -R "$STAGE_DIR/." "$WORK_GIT/"
  cd "$WORK_GIT"
else
  cd "$STAGE_DIR"
  git init -b gh-pages
  git remote add origin "$REMOTE_URL"
fi

git add -A
if git diff --cached --quiet; then
  echo "No changes to publish on gh-pages."
  exit 0
fi

git commit -m "deploy: publish Voxlet Studio to GitHub Pages ($SHORT_SHA)"
git push -u origin gh-pages
echo "Published Voxlet Studio -> https://zhangjiadi225.github.io/voxlet/"
