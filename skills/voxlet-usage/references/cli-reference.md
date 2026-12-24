# Voxlet CLI Complete Reference

Binary: `target/release/voxlet` (built via `cargo build --release -p voxlet-cli`).

## 1. `voxlet dissect-sprite`

Converts 2D spritesheets, community manifest-driven sheets (`hunmer/aboutme-pets` / `PC2005-cloud/dsh-pet`, `aldegad/sprite-gen`), or multi-state transparent folders (`lokicorvus/crosspet`) into lossless RGBA8 `PixelCardAsset` packs + optional stage scenes.

### Mode A: Single Spritesheet
```bash
voxlet dissect-sprite <image> --out-pack <dir> [--out-scene <dir>] \
  [--id <name>] [--grid CxR | --auto-slice | --manifest <meta.json>] \
  [--target-height 128] [--world-height 24] \
  [--clips "idle:0-3,think:4-7"] [--fps 6] \
  [--stride 1] [--max-frames <N>] \
  [--align auto|union|per-frame] [--bg-tolerance 38]
```

### Mode B: Multi-Action Sheets / Frame Lists (`--action`, repeatable)
```bash
voxlet dissect-sprite \
  --action idle:idle.webp:idle.json \
  --action coding:coding.webp:coding.json \
  --id deepseek_whale --max-frames 16 --target-height 160 --world-height 28 \
  --align auto --out-pack <dir> --out-scene <dir>
```
Format: `--action <clip_id>:<src1[,src2...]>[:<manifest.json>]`. If manifest is omitted and a single spritesheet is provided, auto-checks sibling `<stem>.json`.

### Mode C: Multi-State Transparent Directory (`--from-dir`)
```bash
voxlet dissect-sprite --from-dir <dir> [--states idle,thinking,writing] \
  --id hero --target-height 160 --world-height 28 --fps 2 \
  --align auto --out-pack <dir> --out-scene <dir>
```
Creates one clip per file stem plus a `tour` clip cycling every loaded state.

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--target-height` | `128` | Output frame height in pixels (premultiplied-alpha Lanczos3 resize) |
| `--world-height` | `24.0` | Height of the card in world voxels |
| `--fps` | `6.0` | Base clip playback FPS (`f32`; auto-scaled under `--stride`/`--max-frames`) |
| `--stride` | `1` | Keep every K-th frame per action |
| `--max-frames` | none | Cap frames per action with uniform subsampling (preserves loop duration) |
| `--align` | `auto` | `auto` (`union` for same-size manifest sheets, else `per-frame`), `union` (preserves jumps), `per-frame` (head-band COM + bottom baseline) |
| `--bg-tolerance` | `38.0` | RGB distance tolerance for border-seeded BFS flood-fill keying |

## 2. `voxlet dissect-layers`

Converts multiple 2D cutout images into a 2.5D depth-ordered scene with gentle `roll` sway.
```bash
voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack <dir> --out-scene <dir> [--bg-tolerance 38]
```
Layer format: `name:path:y_depth:z_base:height_voxels[:roll_sway_rad]`.

## 3. `voxlet bake-mesh`

Voxelizes real `.glb` (glTF 2.0 binary) or `.obj` (+ `.mtl`/textures) meshes into a 2-level `8×8×8` `SparseSurfaceVolume` outer shell with true-color RGB8 + 2-byte octahedral smooth normals.
```bash
voxlet bake-mesh model.glb --out-pack target/model.vxpack \
  [--out-scene target/model.vxc] [--id baked_mesh] [--resolution 128]
```

## 4. `voxlet pack-build`
```bash
voxlet pack-build <pack.json | pack_dir> --out <pack.vxpack>
```

## 5. `voxlet build`
```bash
voxlet build <scene.json> --out <bundle.vxc>
```

## 6. `voxlet check`
Validates structural integrity, palette/rig/clip references, IK/loop continuity, and `VoxletLimits`.
```bash
voxlet check <pack.json | pack.vxpack | scene.json | bundle.vxc>
```

## 7. `voxlet render-qa`
Renders deterministic headless Metal/Vulkan/DX12 outputs: `scroll-day.png`, `scroll-night.png`, `choreography-4panel.png`, and `living-scroll.gif`.
```bash
voxlet render-qa <bundle.vxc | scene.json> --out <dir> \
  [--width 1280] [--height 640] [--upscale 2] \
  [--preset <id>] [--clip <clip_id>] [--seek-ms 2200] [--tour] \
  [--gif-frames 16] [--gif-width 720] [--gif-height 400] \
  [--gif-step-ms 650] [--gif-delay-ms 120]
```
Set `--gif-frames 0` to skip GIF encoding for fast still-only checks.

## 8. `voxlet bench`
Runs strict synchronous GPU frame-time benchmarking (`wgpu::Maintain::Wait` every frame).
```bash
voxlet bench <bundle.vxc | scene.json> \
  [--actors 820] [--frames 180] [--width 1920] [--height 1080] [--upscale 2]
```
