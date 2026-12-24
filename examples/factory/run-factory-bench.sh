#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN="$REPO_ROOT/target/release/voxlet"
CACHE="$SCRIPT_DIR/.cache"
OUT_1T="$SCRIPT_DIR/out-1t"
OUT_PAR="$SCRIPT_DIR/out"

if [[ ! -x "$BIN" ]]; then
  echo "Building voxlet CLI (release)..."
  (cd "$REPO_ROOT" && cargo build --release -p voxlet-cli)
fi

mkdir -p "$CACHE/aboutme" "$CACHE/crosspet" "$CACHE/glb"

url_encode() {
  python3 -c 'import urllib.parse, sys; print(urllib.parse.quote(sys.argv[1]))' "$1"
}

fetch() {
  local url="$1"
  local dst="$2"
  if [[ -s "$dst" ]]; then
    return 0
  fi
  echo "  GET $dst"
  curl -fsSL "$url" -o "$dst"
}

echo "=== [1/4] Fetching 4 multi-action spritesheets (hunmer/aboutme-pets, CC BY-NC-SA 4.0) ==="
# Format: local_id|remote_pet|clip_id:remote_name,...
PET_SPECS=(
  "deepseek_whale|dsh|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:点击回应-傲娇生气"
  "claude_pet|claude|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,violin:小提琴演奏"
  "gemini_pet|gemini|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:点击回应-傲娇生气"
  "qwen_pet|qwen|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:傲娇生气"
)
for spec in "${PET_SPECS[@]}"; do
  IFS='|' read -r local_id remote_pet clips_csv <<< "$spec"
  mkdir -p "$CACHE/aboutme/$local_id"
  base="https://raw.githubusercontent.com/hunmer/aboutme-pets/main/pets/${remote_pet}/spritesheet"
  IFS=',' read -ra pairs <<< "$clips_csv"
  for pair in "${pairs[@]}"; do
    clip="${pair%%:*}"
    rname="${pair#*:}"
    enc="$(url_encode "$rname")"
    fetch "${base}/${enc}.webp" "$CACHE/aboutme/$local_id/${clip}.webp"
    fetch "${base}/${enc}.json" "$CACHE/aboutme/$local_id/${clip}.json"
  done
done

echo "=== [2/4] Fetching 2 multi-state character folders (lokicorvus/crosspet, CC BY-NC-SA 4.0) ==="
STATES=(idle thinking writing running proud yawn)
for char in gemini-antigravity claude; do
  mkdir -p "$CACHE/crosspet/$char"
  base="https://raw.githubusercontent.com/lokicorvus/crosspet/main/characters/${char}"
  for st in "${STATES[@]}"; do
    fetch "${base}/${st}.webp" "$CACHE/crosspet/$char/${st}.webp"
  done
done

echo "=== [3/4] Fetching 4 textured 3D GLB models (KhronosGroup/glTF-Sample-Assets) ==="
for model in Avocado Lantern BoomBox Fox; do
  fetch \
    "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/${model}/glTF-Binary/${model}.glb" \
    "$CACHE/glb/${model}.glb"
done

echo "=== [4/4] Writing factory manifest -> $CACHE/manifest.json ==="
cat > "$CACHE/manifest.json" <<'JSON'
{
  "name": "voxlet-10-asset-heterogeneous-factory",
  "jobs": [
    {
      "id": "deepseek_whale",
      "kind": "sprite_actions",
      "label": "DeepSeek 大肥鱼 (128f)",
      "license": "CC-BY-NC-SA-4.0",
      "max_frames": 32,
      "target_height": 160,
      "world_height": 28,
      "fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/deepseek_whale/idle.webp", "manifest": "aboutme/deepseek_whale/idle.json" },
        { "clip_id": "coding", "src": "aboutme/deepseek_whale/coding.webp", "manifest": "aboutme/deepseek_whale/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/deepseek_whale/eat_rice.webp", "manifest": "aboutme/deepseek_whale/eat_rice.json" },
        { "clip_id": "pout", "src": "aboutme/deepseek_whale/pout.webp", "manifest": "aboutme/deepseek_whale/pout.json" }
      ]
    },
    {
      "id": "claude_pet",
      "kind": "sprite_actions",
      "label": "Claude Pet (128f)",
      "license": "CC-BY-NC-SA-4.0",
      "max_frames": 32,
      "target_height": 160,
      "world_height": 28,
      "fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/claude_pet/idle.webp", "manifest": "aboutme/claude_pet/idle.json" },
        { "clip_id": "coding", "src": "aboutme/claude_pet/coding.webp", "manifest": "aboutme/claude_pet/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/claude_pet/eat_rice.webp", "manifest": "aboutme/claude_pet/eat_rice.json" },
        { "clip_id": "violin", "src": "aboutme/claude_pet/violin.webp", "manifest": "aboutme/claude_pet/violin.json" }
      ]
    },
    {
      "id": "gemini_pet",
      "kind": "sprite_actions",
      "label": "Gemini Pet (128f)",
      "license": "CC-BY-NC-SA-4.0",
      "max_frames": 32,
      "target_height": 160,
      "world_height": 28,
      "fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/gemini_pet/idle.webp", "manifest": "aboutme/gemini_pet/idle.json" },
        { "clip_id": "coding", "src": "aboutme/gemini_pet/coding.webp", "manifest": "aboutme/gemini_pet/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/gemini_pet/eat_rice.webp", "manifest": "aboutme/gemini_pet/eat_rice.json" },
        { "clip_id": "pout", "src": "aboutme/gemini_pet/pout.webp", "manifest": "aboutme/gemini_pet/pout.json" }
      ]
    },
    {
      "id": "qwen_pet",
      "kind": "sprite_actions",
      "label": "Qwen Pet (128f)",
      "license": "CC-BY-NC-SA-4.0",
      "max_frames": 32,
      "target_height": 160,
      "world_height": 28,
      "fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/qwen_pet/idle.webp", "manifest": "aboutme/qwen_pet/idle.json" },
        { "clip_id": "coding", "src": "aboutme/qwen_pet/coding.webp", "manifest": "aboutme/qwen_pet/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/qwen_pet/eat_rice.webp", "manifest": "aboutme/qwen_pet/eat_rice.json" },
        { "clip_id": "pout", "src": "aboutme/qwen_pet/pout.webp", "manifest": "aboutme/qwen_pet/pout.json" }
      ]
    },
    {
      "id": "gemini_antigravity",
      "kind": "sprite_dir",
      "label": "Gemini Antigravity (6s)",
      "license": "CC-BY-NC-SA-4.0",
      "dir": "crosspet/gemini-antigravity",
      "states": ["idle", "thinking", "writing", "running", "proud", "yawn"],
      "target_height": 160,
      "world_height": 28,
      "fps": 2,
      "align": "auto"
    },
    {
      "id": "claude_crosspet",
      "kind": "sprite_dir",
      "label": "Claude CrossPet (6s)",
      "license": "CC-BY-NC-SA-4.0",
      "dir": "crosspet/claude",
      "states": ["idle", "thinking", "writing", "running", "proud", "yawn"],
      "target_height": 160,
      "world_height": 28,
      "fps": 2,
      "align": "auto"
    },
    {
      "id": "avocado_3d",
      "kind": "mesh",
      "label": "Avocado 3D (128³)",
      "license": "CC0-1.0",
      "src": "glb/Avocado.glb",
      "resolution": 128
    },
    {
      "id": "lantern_3d",
      "kind": "mesh",
      "label": "Lantern 3D (128³)",
      "license": "CC0-1.0",
      "src": "glb/Lantern.glb",
      "resolution": 128
    },
    {
      "id": "boombox_3d",
      "kind": "mesh",
      "label": "BoomBox 3D (128³)",
      "license": "CC0-1.0",
      "src": "glb/BoomBox.glb",
      "resolution": 128
    },
    {
      "id": "fox_3d",
      "kind": "mesh",
      "label": "Fox 3D (128³)",
      "license": "CC-BY-4.0",
      "src": "glb/Fox.glb",
      "resolution": 128
    }
  ]
}
JSON

echo ""
echo "=== Baseline: 1 CPU Thread ==="
"$BIN" batch "$CACHE/manifest.json" --out "$OUT_1T" --jobs 1

echo ""
echo "=== Production: Multi-Core Parallel + GPU QA Contact Sheet + 1280x720 Bench ==="
"$BIN" batch "$CACHE/manifest.json" --out "$OUT_PAR" --render-qa --qa-size 360 --bench-frames 60 --upscale 2

python3 - "$OUT_1T/factory-report.json" "$OUT_PAR/factory-report.json" <<'PY'
import json, sys
r1 = json.load(open(sys.argv[1]))
rp = json.load(open(sys.argv[2]))
t1 = r1["cpu_stage_wall_ms"]
tp = rp["cpu_stage_wall_ms"]
print(f"\n=== Multi-Core Speedup Summary ===")
print(f"  1-thread CPU wall : {t1:.1f} ms ({r1['assets_per_sec']:.2f} assets/s)")
print(f"  {rp['threads']}-thread CPU wall: {tp:.1f} ms ({rp['assets_per_sec']:.2f} assets/s)")
print(f"  Speedup           : {t1 / max(tp, 0.1):.2f}x")
PY

echo ""
cat "$OUT_PAR/factory-report.md"
