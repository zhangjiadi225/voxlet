---
name: voxlet-craft
description: Design, compile, choreograph, and GPU-QA Voxlet hybrid pixel/voxel worlds, Song Dynasty CSG architecture, modular quaternion/IK characters, 2.5D wind-swaying pixel cards, and `.vxc` bundles using the native Rust `voxlet` CLI.
---

# Voxlet Craft v3 — Rust + `wgpu` Hybrid Pixel World & Choreography Skill

Voxlet is a **cross-platform Rust + `wgpu` hybrid pixel world & choreography engine** running natively across **iOS (`VoxletKit.xcframework` / Metal)**, **Android (`voxlet.aar` / Vulkan)**, **React Native (`@voxlet/react-native`)**, **Web (`@voxlet/web` WASM + WebGPU/WebGL2)**, and **Headless GPU CLI (`voxlet`)**.

**Golden Rule**: Never consider an asset, architectural vignette, or choreographed scene finished until `voxlet check` passes with zero errors AND you have visually inspected the GPU-rendered sheets (`scroll-day.png`, `scroll-night.png`, `choreography-4panel.png`, `living-scroll.gif`) produced by `voxlet render-qa`!

---

## 1. Choose the Right Pixel Primitive (Hybrid 4-Primitive Model)

Do **not** force everything into dense static cubes. Combine all four unified G-Buffer pixel primitives:

1. **`SparseWorldChunk` (`32×32×32` Greedy-Meshed Architecture & Terrain)**:
   - Use CSG & Song Dynasty (`营造法式`) parametric builders (`RainbowArchBridge`, `SongTavern`, `stamp_song_pitched_roof`, `subtract_box`, `fill_dithered_box`) for hollow timber bridges, open-porch multi-story wine taverns (`敞轩酒楼`), stone embankments (`石驳岸`), and terrain.
   - Always carve hollow interiors (`subtract_box` / open ground-floor colonnades) so actors and boats can pass cleanly inside or underneath!
2. **`VoxelBrickAsset` (Dynamic OBB 3D-DDA Raymarched Rigged Parts)**:
   - Use for articulated characters, quadrupeds, vehicles, boat hulls, and rotating mechanisms (e.g., a 24-voxel ship mast pitching `80°` flat to clear Rainbow Bridge — zero Venetian-blind slice gaps at any 3D angle!).
   - Author 1 shared `RigTemplate` (`quaternion TRS` + `TwoBoneIkSpec` legs/arms + `prop_shoulder` socket) and multiply into hundreds of distinct citizens via `visual_overrides` (`head_straw_hat`, `prop_shoulder_pole`) and `palette_remap`!
3. **`PixelCardAsset` (2.5D Depth-Tested Pixel Sprites + GPU Wind Field)**:
   - Use `CardFacing::HangingBanner` or `CameraBillboardYaw` for weeping willow frond curtains (`汴堤垂柳`), calligraphic shop flags (`新酒`招幌), fine facial expressions, and mist.
4. **`EnvironmentSpec` (Multi-Layer Walk Decks + Bian River Water + Cel Lanterns)**:
   - Register `ElevatedDeckSpan` for arched bridges and balconies so `SurfaceMode::ElevatedOrGround` pedestrians climb over the bridge crown while `SurfaceMode::WaterBuoyant` vessels sail directly underneath!
   - Place `PointLightSpec` lanterns on bridge posts, boat bows, and tavern eaves so `night_blend` (`0.0` Song silk daylight -> `1.0` Bianjing lantern night) illuminates both streets and river reflections.

---

## 2. Dual-Mode Living World & Choreography Rules

1. **Continuous Autonomous Living Simulation (`ActorBehavior`)**:
   - Assign citizens to closed-loop `NavSpline` lanes with varied `speed_vps`, `lateral_offset`, and `SplineStop` market pauses (`bargain_bow`). The engine automatically scales walk-cycle playback by `speed_vps / walk_reference_speed` to prevent foot-sliding.
   - Use `FormationFollow` (or phase-locked towpath splines) for coordinated teams such as riverbank trackers (`纤夫`).
2. **Dramatic Multi-Actor Choreography (`DirectorCueSpec`)**:
   - Use `DirectorTrigger::ActorXWindow` or `TimeWindow` to coordinate story climaxes:
     - `BoneRotationOverride`: Smoothly slerp mechanical/rig joints (e.g. lowering a ship's `"mast"` bone before entering an arch and raising it after exit).
     - `CrowdReaction`: Pull nearby `"bridge_spectator"` actors out of idle chat to face `look_at_actor_id` and play `"lean_watch_point"`.
3. **Loop Seam Closure**:
   - Every `LoopMode::Loop` track must have matching `t = 0.0` and `t = 1.0` keyframes (`|dot(q0, q1)| >= 0.992`, position delta `<= 0.25`).

---

## 3. Mandatory Build, Benchmark & GPU Visual QA Gate

```bash
# 1. Compile declarative recipe JSON (or flagship preset) into compact LZ4 .vxc bundle
cargo run --release -p voxlet-cli -- build --preset qingming-rainbow-bridge --out dist/qingming.vxc

# 2. Validate structural integrity, IK references, loop seam closure, and mobile memory budget
cargo run --release -p voxlet-cli -- check dist/qingming.vxc

# 3. Render deterministic headless Metal/Vulkan wgpu QA sheets & looping GIF
cargo run --release -p voxlet-cli -- render-qa dist/qingming.vxc --out dist/qa --width 1440 --height 720 --upscale 2

# 4. Run 820-actor full-scroll scale GPU benchmark
cargo run --release -p voxlet-cli -- bench dist/qingming.vxc --actors 820 --frames 180
```

Inspect `scroll-day.png`, `scroll-night.png`, and `choreography-4panel.png` to verify:
- Zero floating actors on sloped bridge decks or embankments;
- Clean 3D occlusion as boats pass under hollow bridge arches (zero mast collision);
- Visible water reflections, hull/pier whitewater foam, crisp 1px sepia-ink outlines, and warm lantern night glow.
