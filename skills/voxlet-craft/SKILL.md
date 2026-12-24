---
name: voxlet-craft
description: Design, compile, choreograph, and GPU-QA reusable Voxlet Asset Packs (`pack.json` / `.vxpack`) and hybrid pixel/voxel worlds (`scene.json` / `.vxc`) using the domain-agnostic Rust `voxlet` CLI.
---

# Voxlet Craft v4 — Asset Pack & Hybrid Pixel World Choreography Skill

Voxlet is a **domain-agnostic Rust + `wgpu` hybrid pixel world & choreography engine** running natively across **iOS (`VoxletKit.xcframework` / Metal)**, **Android (`voxlet.aar` / Vulkan)**, **React Native (`@voxlet/react-native`)**, **Web (`@voxlet/web` WASM + WebGPU)**, and **Headless GPU CLI (`voxlet`)**.

**Golden Rule**:
1. Never hardcode theme-specific palettes, models, or rigs into engine crates (`crates/*`). Author reusable creative assets as standalone **Asset Packs (`pack.json` -> `.vxpack`)**, and compose worlds in declarative **`scene.json`** files importing those packs.
2. Never consider an Asset Pack or choreographed scene finished until `voxlet check` passes with zero errors AND you have visually inspected the GPU-rendered sheets (`scroll-day.png`, `scroll-night.png`, `choreography-4panel.png`, `living-scroll.gif`) produced by `voxlet render-qa`!

---

## 1. Separate Reusable Asset Packs from Scene Layouts

### Asset Pack (`pack.json` -> `.vxpack`)
Group shareable creative assets into a self-contained pack directory (see `examples/packs/song-bianjing/`):
- `pack.json` — `meta` + compact named `palette` slots (`Solid`, `Water`, `FoliageWind`, `ClothBanner`, `EmissiveLantern`, `SilkGround`) + references to bricks, cards, and rigs;
- `bricks/*.vox` — Standard MagicaVoxel `.vox` 3D parts raymarched via instanced OBB 3D-DDA on the GPU (zero Venetian-blind slice gaps at any 3D angle);
- `cards/*.png` — Standard RGBA8 `.png` 2.5D depth-tested pixel sprites driven by the GPU wind field (`HangingBanner`, `CameraBillboardYaw`, `FixedPlane`);
- `rigs/*.rig.json` — Modular `RigTemplate` skeletons with quaternion `TRS`, analytic `TwoBoneIkSpec` limbs, empty attachment sockets (e.g. `prop_shoulder`), and seamless loop clips.

### Scene Recipe (`scene.json` -> `.vxc`)
Import one or more Asset Packs (`"packs": ["../../packs/song-bianjing/pack.json"]` or `"*.vxpack"`) and compose:
- **`world_ops`** — Parameterized CSG architecture & terrain (`fill_box`, `dithered_box`, `subtract_box`, `river_embankment_terrain`, `curved_pitched_roof`, `timber_pavilion`, `woven_arch_bridge`, `canopy_stall`, `foliage_tree`) with explicit material slot indices;
- **`environment`** — `ElevatedDeckSpan` multi-level walk decks, `WaterRegionSpec` reflections & foam, and `PointLightSpec` night lanterns;
- **`splines` & `actors`** — Multiply 1 shared `RigTemplate` into hundreds of distinct citizens via `palette_remap` and `visual_overrides` (`head_straw_hat`, `prop_shoulder_pole`), patrolling closed-loop splines with stride-matched walk cycles and `SplineStop` pauses;
- **`director_cues`** — Coordinate multi-actor story climaxes (`ActorXWindow` / `TimeWindow` -> `BoneRotationOverride` + `CrowdReaction`).

---

## 2. Mandatory Build, Check, Benchmark & GPU Visual QA Gate

```bash
# 1. Validate & compile an Asset Pack into a redistributable LZ4 .vxpack binary
cargo run --release -p voxlet-cli -- check examples/packs/song-bianjing/pack.json
cargo run --release -p voxlet-cli -- pack-build examples/packs/song-bianjing/pack.json --out target/song-bianjing.vxpack

# 2. Compile & validate a scene consuming the Asset Pack into a compact LZ4 .vxc bundle
cargo run --release -p voxlet-cli -- build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
cargo run --release -p voxlet-cli -- check target/qingming.vxc

# 3. Render deterministic headless Metal/Vulkan wgpu QA sheets & looping GIF
cargo run --release -p voxlet-cli -- render-qa target/qingming.vxc --out target/qa --width 1440 --height 720 --upscale 2

# 4. Run 820-actor full-scroll scale GPU benchmark
cargo run --release -p voxlet-cli -- bench target/qingming.vxc --actors 820 --frames 180
```

Inspect `scroll-day.png`, `scroll-night.png`, and `choreography-4panel.png` to verify:
- Zero floating actors on sloped bridge decks or embankments;
- Clean 3D occlusion as boats pass under hollow bridge arches (zero mast collision) and visible socket props (`prop_shoulder_pole`);
- Crisp water reflections, hull/pier whitewater foam, 1px ink outlines, and warm night lantern glow.
