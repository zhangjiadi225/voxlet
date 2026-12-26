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
bash "$SCRIPT_DIR/prepare-playground.sh" --pages
VITE_BASE_PATH="$BASE_PATH" pnpm --filter @voxlet/studio run build --mode pages

echo "=== [2/4] Verifying required GitHub Pages artifacts ==="
# Vite's Pages mode checks every static file it publishes against the Studio catalog.
if [[ ! -s "$DIST_DIR/index.html" || ! -s "$DIST_DIR/voxlet-wasm/voxlet_ffi_bg.wasm" ]]; then
  echo "error: incomplete Studio build in $DIST_DIR" >&2
  exit 1
fi
node --input-type=module <<'JS'
import * as studio from './apps/studio/dist/voxlet-wasm/voxlet_ffi.js';
for (const name of ['craftPixelToVxc', 'convertImageToVxc', 'convertMeshToVxc',
  'convertMeshToSurfelVxc', 'authorEntity', 'createAuthoringSession', 'createMediaSession']) {
  if (typeof studio[name] !== 'function') throw new Error('Missing Studio compiler export ' + name);
}
for (const name of ['getActorPoseJson', 'resetPoseComparison']) {
  if (typeof studio.WasmVoxletEngine.prototype[name] !== 'function') throw new Error('Missing pose API ' + name);
}
JS

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT

echo "=== [3/4] Staging static site -> $STAGE_DIR ==="
cp -R "$DIST_DIR/." "$STAGE_DIR/"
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
