# Voxlet Asset & World Production Recipes

## Pipeline A — 2D Animated Sprites (`voxlet dissect-sprite`)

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

## Pipeline C — Modeling-Grade 3D Sparse Surface Shells (`voxlet bake-mesh`)

Voxlet stores **only the outer surface shell ($O(N^2)$ instead of $O(N^3)$)** in a 2-level `8×8×8` sparse macro-grid with true-color RGB8 + 2-byte octahedral smooth vertex normals. Empty interior & exterior `8³` blocks allocate zero memory and skip in 1 DDA step.

```bash
./target/release/voxlet bake-mesh model.glb \
  --id hero_3d --resolution 128 \
  --out-pack target/hero_3d.vxpack \
  --out-scene target/hero_3d.vxc
```

Resolution guidelines:
- `64³`: small handheld props / fast mobile previews
- `128³`: hero statues, vehicles, planetary globes (`~318 FPS` on Apple M4 Metal at `upscale=1`)
- `192³–256³`: showcase museum pieces (verify GPU memory & frame time via `voxlet bench`)

---

## Pipeline D — Macro Worlds & Living Scroll Choreography

Reference example: [`examples/packs/song-bianjing/`](../../../examples/packs/song-bianjing/) + [`examples/scenes/qingming-rainbow-bridge/scene.json`](../../../examples/scenes/qingming-rainbow-bridge/scene.json).

Key authoring pattern:
1. Keep reusable bricks, cards, palettes, and rigs inside `examples/packs/<theme>/pack.json`.
2. In `examples/scenes/<scene>/scene.json`, reference packs via relative path (`"packs": ["../../packs/<theme>/pack.json"]`).
3. Define static architecture with CSG `world_ops` (`FillBox`, `DitheredBox`, etc.).
4. Define `splines`, `actors` (`SplinePatrol` / `Stationary`), `director_cues` (e.g. mast-lowering triggers), `camera_presets`, and `scroll_tour`.
5. Validate with `voxlet check`, render QA sheets with `voxlet render-qa`, and inspect night emissive balance (`night_blend = 0.92`).
