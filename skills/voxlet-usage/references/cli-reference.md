# Voxlet CLI Complete Reference

Binary: `target/release/voxlet` (built via `cargo build --release -p voxlet-cli`).
Authoritative command registry: [`crates/voxlet-cli/src/commands/mod.rs`](../../../crates/voxlet-cli/src/commands/mod.rs) (`COMMANDS`).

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
  --id deepseek_whale --max-frames 32 --target-height 160 --world-height 28 \
  --align auto --out-pack <dir> --out-scene <dir>
```

### Mode C: Multi-State Transparent Directory (`--from-dir`)
```bash
voxlet dissect-sprite --from-dir <dir> [--states idle,thinking,writing] \
  --id hero --target-height 160 --world-height 28 --fps 2 \
  --align auto --out-pack <dir> --out-scene <dir>
```

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--target-height` | `128` | Output frame height in pixels (premultiplied-alpha Lanczos3 resize) |
| `--world-height` | `24.0` | Height of the card in world voxels |
| `--fps` | `6.0` | Base clip playback FPS (`f32`; auto-scaled under `--stride`/`--max-frames`) |
| `--stride` | `1` | Keep every K-th frame per action |
| `--max-frames` | none | Cap frames per action with uniform subsampling |
| `--align` | `auto` | `auto`, `union` (preserves jumps), or `per-frame` (head-band COM + bottom baseline) |
| `--bg-tolerance` | `38.0` | RGB distance tolerance for border-seeded BFS flood-fill keying |

## 2. `voxlet dissect-layers`
```bash
voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack <dir> --out-scene <dir> [--bg-tolerance 38]
```

## 3. `voxlet bake-mesh`

Voxelizes real `.glb`, `.vrm` (glTF 2.0 binary), or `.obj` (+ `.mtl`/textures) meshes into a 2-level `8×8×8` `SparseSurfaceVolume` outer shell (**up to `384³`**) with true-color RGB8, 2-byte octahedral smooth normals, glTF 2.0 PBR (`metallic`/`roughness`/`emissive`/glass/`alphaMode: MASK`), rest-pose LBS skinning, smooth hemisphere crevice AO, and a dark-studio showroom stage with 3 skeletal clips (`hero_idle`, `turntable`, `inspect_tilt`).
```bash
voxlet bake-mesh model.glb --out-pack target/model.vxpack \
  [--out-scene target/model.vxc] [--id baked_mesh] [--resolution 320]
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
```bash
voxlet check <pack.json | pack.vxpack | scene.json | bundle.vxc>
```

## 7. `voxlet render-qa`
```bash
voxlet render-qa <bundle.vxc | scene.json> --out <dir> \
  [--width 1280] [--height 640] [--upscale 2] \
  [--preset <id>] [--clip <clip_id>] [--seek-ms 2200] [--tour] \
  [--gif-frames 16] [--gif-width 720] [--gif-height 400] \
  [--gif-step-ms 650] [--gif-delay-ms 120]
```

## 8. `voxlet bench`
```bash
voxlet bench <bundle.vxc | scene.json> \
  [--actors 820] [--frames 180] [--width 1920] [--height 1080] [--upscale 2]
```

## 9. `voxlet batch`
Runs a heterogeneous multi-core asset factory manifest through `voxlet_compiler::pipelines::PIPELINE_REGISTRY` (`sprite_actions`, `sprite_dir`, `sprite_sheet`, `layers`, `mesh`), validates every bundle, optionally renders a Metal/Vulkan QA contact sheet (`3×3` for 9 assets), and runs `1280×720` synchronous GPU benchmarks.
```bash
voxlet batch <manifest.json> --out <dir> \
  [--jobs <N>] [--render-qa] [--qa-size 480] [--bench-frames 60] [--upscale 1]
```
Outputs `bundles/*.vxc`, `qa/*.png`, `factory-contact-sheet.png`, `factory-report.json`, and `factory-report.md`.
