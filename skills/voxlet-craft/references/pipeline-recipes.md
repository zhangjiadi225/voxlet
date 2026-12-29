# Voxlet Asset & World Production Recipes

Use `voxlet <command> --help` to check the output options. `voxlet schema --list` lists available templates. Print a starter recipe with `voxlet schema <kind> --example`.

## Pipeline L0 — Zero-Image Pixel Sprites & Socket Props (`voxlet craft-pixel`)

```bash
mkdir -p target
voxlet schema pixel-grid --example > target/star.json
voxlet craft-pixel target/star.json --out-vxc target/star.vxc --json
voxlet check target/star.vxc
voxlet render-qa target/star.vxc --out target/qa --sprite-qa --width 480 --height 480 --upscale 2
```

The first clip starts automatically. For a one-shot animation, use e.g.
`"clips":[{"id":"start","start_frame":0,"end_frame_incl":5,"fps":10,"looped":false}]`.
It holds frame 5 indefinitely. Omitting `looped` keeps normal looping. To inspect
the beginning, add `--seek-ms 0 --gif-frames 16 --gif-step-ms 100 --gif-delay-ms 100`.
The diagnostic GIF repeats the sampled window. Verify the held state by sampling
the scene again after the clip duration.

For a later edit, keep the recipe and the saved scene. Record the original
`voxlet_render_view` sample's `camera` before recrafting. A camera tuned after
compilation lives in the scene. Restore its fields with `setCamera`, compare
the same timestamps and save to a new path with `save_camera: true`.

## Pipeline A — 2D Animated Sprites & Video Loops (`voxlet dissect-sprite` / `dissect-video`)

### A0. Video / GIF → Seamless Looping Pixel Sprite (`--auto-loop`)
```bash
voxlet dissect-video walk.mp4 --id walker \
  --fps 16 --auto-loop --target-height 160 --world-height 28 \
  --out-vxc target/walker.vxc --json
```
*(Note: use `voxlet dissect-video` for pixel sprites; `voxlet video` is for native-resolution video layer extraction `.vxvideo`.)*

### A1. Community Manifest-Driven Sheets (`aboutme-pets` / `dsh-pet`, `aldegad/sprite-gen`)
Supports both PascalCase/camelCase grid metadata (`Columns`/`Rows`/`FrameCount`/`FrameWidth`/`FrameHeight`/`SampleFps`) and `sprite-gen` `frame_layout.states.<clip>` pixel rects:
```bash
./target/release/voxlet dissect-sprite \
  --action idle:idle.webp:idle.json \
  --action coding:coding.webp:coding.json \
  --action eat_rice:eat_rice.webp:eat_rice.json \
  --action pout:pout.webp:pout.json \
  --id my_pet \
  --max-frames 16 \
  --target-height 160 \
  --world-height 28 \
  --align auto \
  --out-pack examples/packs/my-pet \
  --out-scene examples/scenes/my-pet-stage
```
Tips:
- `--max-frames 16` uniformly subsamples 120-frame sheets while scaling `fps` to preserve real-time duration.
- `--align auto` automatically selects `Union` mode on fixed-canvas manifest sheets (preserving vertical jumps/bounces) and `PerFrame` mode on unaligned sheets (locking head COM + ground baseline).
- Downsampling uses **premultiplied-alpha Lanczos3** so dark anime outlines stay crisp without dark halos.

### A2. Multi-State Transparent Portrait Folder (`lokicorvus/crosspet`)
```bash
./target/release/voxlet dissect-sprite \
  --from-dir raw_crosspet \
  --states idle,idle-blink,thinking,deepthink,writing,eat,swim,happy,pout,sleeping \
  --id deepseek_crosspet \
  --target-height 160 --world-height 28 --fps 2 \
  --out-pack target/crosspet-pack \
  --out-scene target/crosspet-scene
```
Automatically generates one clip per stem plus a `tour` clip cycling all loaded states.

### A3. Custom Chroma-Key Spritesheets
- Choose backdrop hue **opposite** to subject colors:
  - Blue/pink/purple/red/warm subjects → **Green** `#00FF00`
  - Green/teal/olive subjects → **Magenta** `#FF00FF`
- Keying runs border-seeded 4-connected BFS flood-fill + **soft-alpha linear color unmixing** (`observed = alpha * fg + (1 - alpha) * bg`) + 8-neighbor isolated stray-dot cleanup.
```bash
./target/release/voxlet dissect-sprite sheet.png \
  --id hero --grid 4x4 --target-height 160 --world-height 28 \
  --clips "idle:0-3,think:4-7,eat:8-11,pout:12-15" \
  --fps 6 --bg-tolerance 70 \
  --out-pack examples/packs/hero \
  --out-scene examples/scenes/hero-stage
```
Use `--auto-slice` instead of `--grid CxR` when frames are not placed on a uniform grid.

---

## Pipeline B — 2.5D Layered Cutout Dioramas (`voxlet dissect-layers`)

```bash
./target/release/voxlet dissect-layers --id diorama \
  --layer sky_back:bg.png:16:0:40:0.0 \
  --layer midground:arch.png:8:0:30:0.008 \
  --layer foreground:char.png:0:0:22:0.025 \
  --out-pack examples/packs/diorama \
  --out-scene examples/scenes/diorama-stage
```
Uses full `yaw / pitch / roll` card orientation so cutout layers sway smoothly along depth planes.

---

## Pipeline C — Modeling-Grade 3D Sparse Surface & Skinned Surfel Shells (`voxlet bake-mesh`)

Choose `--representation surfel` (default recommended for animated characters with 4-bone GPU skinning + 2-Pass EWA splatting + `--retarget-presets`) or `--representation sparse-voxel` (`8×8×8` micro-voxel outer shell with studio PBR + octahedral smooth normals):

```bash
# Animated 3D character -> hollow 4-bone skinned Surfel .vxc in one step
voxlet bake-mesh hero.glb --id hero_3d \
  --representation surfel --resolution 192 --retarget-presets --attach-modular-sockets \
  --out-vxc target/hero_3d.vxc --json

# Static/prop 3D mesh -> 8x8x8 sparse PBR micro-voxel pack + scene
voxlet bake-mesh prop.obj --id prop_3d --resolution 128 \
  --out-pack target/prop_3d.vxpack --out-scene target/prop_3d.vxc --json
```

Choose a mesh resolution for the detail visible at the intended size. Start with `64³` for small props or `128³` for a larger model. Compare higher resolutions at the same camera and output size. Use [`voxlet bench`](../../../docs/BENCHMARK_REPORT.md) for offscreen timings and measure playback on the target device before quoting a frame rate.

## Pipeline E — Canonical L0–L4 Entity Reuse (`voxlet entity`)

```bash
voxlet entity init hero --out hero/entity.json --anchor hero.png
voxlet entity build hero/entity.json --out target/hero_build --qa
voxlet entity inspect target/hero_build/entity-build.json --json
```

---

## Pipeline D — Macro Worlds & Living Scroll Choreography

Reference example: [`showcase/packs/song-bianjing/`](../../../showcase/packs/song-bianjing/) + [`showcase/scenes/qingming-rainbow-bridge/scene.json`](../../../showcase/scenes/qingming-rainbow-bridge/scene.json).

Key authoring pattern:
1. Keep reusable bricks, cards, palettes, and rigs inside `examples/packs/<theme>/pack.json`.
2. In `examples/scenes/<scene>/scene.json`, reference packs via relative path (`"packs": ["../../packs/<theme>/pack.json"]`).
3. Define static architecture with CSG `world_ops` (`FillBox`, `DitheredBox`, etc.).
4. Define `splines`, `actors` (`SplinePatrol` / `Stationary`), `director_cues` (e.g. mast-lowering triggers), `camera_presets`, and `scroll_tour`.
5. Validate with `voxlet check`, render QA sheets with `voxlet render-qa`, and inspect night emissive balance (`night_blend = 0.92`).
