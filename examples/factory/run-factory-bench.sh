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

mkdir -p "$CACHE/aboutme" "$CACHE/glb"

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

echo "=== [1/3] Fetching 6 high-craft 128f multi-action spritesheets (hunmer/aboutme-pets, CC BY-NC-SA 4.0) ==="
PET_SPECS=(
  "deepseek_whale|dsh|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:点击回应-傲娇生气"
  "claude_pet|claude|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,violin:小提琴演奏"
  "gemini_pet|gemini|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:点击回应-傲娇生气"
  "qwen_pet|qwen|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:傲娇生气"
  "gpt_pet|gpt|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:傲娇生气"
  "kimi_pet|kimi|idle:待机呼吸休闲,coding:写代码,eat_rice:吃白饭,pout:点击回应-傲娇生气"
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

echo "=== [2/3] Fetching 3 AAA-grade 3D Hero Models (Supercar, 3D Nailong, 3D DeepSeek Whale) ==="
fetch \
  "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/CarConcept/glTF-Binary/CarConcept.glb" \
  "$CACHE/glb/CarConcept.glb"
fetch \
  "https://github.com/Lipeilin0307/Slacker-A-little-interesting-game/raw/master/Assets/Models/nailong.fbx" \
  "$CACHE/glb/nailong.fbx"
if [[ ! -s "$CACHE/glb/Nailong.glb" ]]; then
  if command -v blender >/dev/null 2>&1; then
    echo "  Converting nailong.fbx -> Nailong.glb with packed 3K albedo via Blender..."
    blender --background --python-expr "
import bpy, os, tempfile
bpy.ops.wm.read_factory_settings(use_empty=True)
src = os.path.abspath('$CACHE/glb/nailong.fbx')
dst = os.path.abspath('$CACHE/glb/Nailong.glb')
bpy.ops.import_scene.fbx(filepath=src)
meshes = [o for o in bpy.context.scene.objects if o.type == 'MESH']
for obj in meshes:
    obj.scale = (obj.scale[0] * 100.0, obj.scale[1] * 100.0, obj.scale[2] * 100.0)
bpy.ops.object.select_all(action='DESELECT')
for obj in meshes:
    obj.select_set(True)
bpy.context.view_layer.objects.active = meshes[0]
bpy.ops.object.transform_apply(location=False, rotation=True, scale=True)
packed = [im for im in bpy.data.images if im.packed_file]
albedo_img = packed[0] if packed else None
if albedo_img is not None:
    tmp_tex = os.path.join(tempfile.gettempdir(), 'nailong_albedo_tmp.png')
    albedo_img.filepath_raw = tmp_tex
    albedo_img.file_format = 'PNG'
    albedo_img.save()
    img = bpy.data.images.load(tmp_tex, check_existing=False)
    img.colorspace_settings.name = 'sRGB'
    img.pack()
    for mat in bpy.data.materials:
        mat.use_nodes = True
        nt = mat.node_tree
        nt.nodes.clear()
        out = nt.nodes.new('ShaderNodeOutputMaterial')
        bsdf = nt.nodes.new('ShaderNodeBsdfPrincipled')
        bsdf.inputs['Roughness'].default_value = 0.42
        bsdf.inputs['Metallic'].default_value = 0.0
        tex = nt.nodes.new('ShaderNodeTexImage')
        tex.image = img
        nt.links.new(tex.outputs['Color'], bsdf.inputs['Base Color'])
        nt.links.new(bsdf.outputs['BSDF'], out.inputs['Surface'])
bpy.ops.export_scene.gltf(filepath=dst, export_format='GLB', export_materials='EXPORT', export_texcoords=True, export_normals=True, export_image_format='AUTO')
"
  else
    echo "error: blender is required to convert nailong.fbx -> Nailong.glb" >&2
    exit 1
  fi
fi
fetch \
  "https://github.com/tegnike/deepseek-chan-vrm/raw/main/DeepSeek-chan.vrm" \
  "$CACHE/glb/DeepSeek-chan.vrm"

echo "=== [3/3] Writing factory manifest -> $CACHE/manifest.json ==="
cat > "$CACHE/manifest.json" <<'JSON'
{
  "name": "voxlet-9-asset-aaa-factory",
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
      "output_fps": 10,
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
      "output_fps": 10,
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
      "output_fps": 10,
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
      "output_fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/qwen_pet/idle.webp", "manifest": "aboutme/qwen_pet/idle.json" },
        { "clip_id": "coding", "src": "aboutme/qwen_pet/coding.webp", "manifest": "aboutme/qwen_pet/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/qwen_pet/eat_rice.webp", "manifest": "aboutme/qwen_pet/eat_rice.json" },
        { "clip_id": "pout", "src": "aboutme/qwen_pet/pout.webp", "manifest": "aboutme/qwen_pet/pout.json" }
      ]
    },
    {
      "id": "gpt_pet",
      "kind": "sprite_actions",
      "label": "GPT Pet (128f)",
      "license": "CC-BY-NC-SA-4.0",
      "max_frames": 32,
      "target_height": 160,
      "world_height": 28,
      "fps": 10,
      "output_fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/gpt_pet/idle.webp", "manifest": "aboutme/gpt_pet/idle.json" },
        { "clip_id": "coding", "src": "aboutme/gpt_pet/coding.webp", "manifest": "aboutme/gpt_pet/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/gpt_pet/eat_rice.webp", "manifest": "aboutme/gpt_pet/eat_rice.json" },
        { "clip_id": "pout", "src": "aboutme/gpt_pet/pout.webp", "manifest": "aboutme/gpt_pet/pout.json" }
      ]
    },
    {
      "id": "kimi_pet",
      "kind": "sprite_actions",
      "label": "Kimi Pet (128f)",
      "license": "CC-BY-NC-SA-4.0",
      "max_frames": 32,
      "target_height": 160,
      "world_height": 28,
      "fps": 10,
      "output_fps": 10,
      "align": "auto",
      "actions": [
        { "clip_id": "idle", "src": "aboutme/kimi_pet/idle.webp", "manifest": "aboutme/kimi_pet/idle.json" },
        { "clip_id": "coding", "src": "aboutme/kimi_pet/coding.webp", "manifest": "aboutme/kimi_pet/coding.json" },
        { "clip_id": "eat_rice", "src": "aboutme/kimi_pet/eat_rice.webp", "manifest": "aboutme/kimi_pet/eat_rice.json" },
        { "clip_id": "pout", "src": "aboutme/kimi_pet/pout.webp", "manifest": "aboutme/kimi_pet/pout.json" }
      ]
    },
    {
      "id": "car_concept_3d",
      "kind": "mesh",
      "label": "Concept Supercar · PBR (320³)",
      "license": "CC-BY-4.0",
      "src": "glb/CarConcept.glb",
      "resolution": 320
    },
    {
      "id": "nailong_3d",
      "kind": "mesh",
      "label": "3D 奶龙 · Nailong PBR (320³)",
      "license": "Fan-Art / Demo",
      "src": "glb/Nailong.glb",
      "resolution": 320
    },
    {
      "id": "deepseek_whale_3d",
      "kind": "mesh",
      "label": "3D 大肥鱼 · DeepSeek-chan (320³)",
      "license": "CC-BY-NC-SA-4.0",
      "src": "glb/DeepSeek-chan.vrm",
      "resolution": 320
    }
  ]
}
JSON

echo ""
echo "=== Baseline: 1 CPU Thread ==="
rm -rf "$OUT_1T"
"$BIN" batch "$CACHE/manifest.json" --out "$OUT_1T" --jobs 1

echo ""
echo "=== Production: Multi-Core Parallel + GPU QA Contact Sheet (3x3) + 1280x720 Bench ==="
rm -rf "$OUT_PAR"
"$BIN" batch "$CACHE/manifest.json" --out "$OUT_PAR" --render-qa --qa-size 480 --bench-frames 60 --upscale 1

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
