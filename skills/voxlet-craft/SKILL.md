---
name: voxlet-craft
description: Design, compile, choreograph, and GPU-QA reusable Voxlet Asset Packs (`pack.json` / `.vxpack`) and hybrid pixel/voxel worlds (`scene.json` / `.vxc`) using the domain-agnostic Rust `voxlet` CLI.
---

# Voxlet Craft v5 — Dissection, Sparse Surface Baking & Hybrid Pixel World Skill

Voxlet is a **domain-agnostic Rust + `wgpu` hybrid pixel world & choreography engine** running natively across **iOS (`VoxletKit.xcframework` / Metal)**, **Android (`voxlet.aar` / Vulkan)**, **React Native (`@voxlet/react-native`)**, **Web (`@voxlet/web` WASM + WebGPU)**, and **Headless GPU CLI (`voxlet`)**.

**Golden Rule**:
1. Never hardcode theme-specific palettes, models, or rigs into engine crates (`crates/*`).
2. **Never fabricate low-res programmer art with crude math loops.** Author high-quality assets using real source artwork or 3D meshes fed through the built-in zero-token-waste CLI tools:
   - **2D Animated Spritesheets** → `voxlet dissect-sprite` (auto background removal, grid or component slicing, head-centered baseline alignment, lossless true-color RGBA8 `PixelCardAsset`, stepped-frame `MotionClip3D` rig + showcase scene).
   - **2.5D Layered Cutouts** → `voxlet dissect-layers` (auto cutout extraction, depth-ordered cards with full `yaw/pitch/roll` articulation).
   - **3D Modeling Outer Surfaces** → `voxlet bake-mesh` (`.glb` / `.obj` → 2-level `8×8×8` `SparseSurfaceVolume` with true-color RGB8 + smooth octahedral-encoded vertex normals + empty-space-skipping 3D-DDA).
3. Never consider an Asset Pack or choreographed scene finished until `voxlet check` passes with zero errors AND you have visually inspected the GPU-rendered sheets produced by `voxlet render-qa`!

---

## 1. Zero-Token-Waste Asset Dissection & Baking Commands

```bash
# 2D True-Color Spritesheet -> Asset Pack + Showcase Scene
voxlet dissect-sprite sheet.png --id hero --grid 4x4 --target-height 128 --world-height 24 \
  --clips "idle:0-3,think:4-7,eat:8-11,pout:12-15" --fps 6 \
  --out-pack examples/packs/hero --out-scene examples/scenes/hero-stage

# 2.5D Depth-Layered Cutouts -> True-Color Layered Stage
voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack examples/packs/diorama --out-scene examples/scenes/diorama-stage

# 3D .glb / .obj Mesh -> Sparse 8^3 Micro-Voxel Surface Shell (.vxpack + .vxc)
voxlet bake-mesh model.glb --id model --resolution 128 \
  --out-pack target/model.vxpack --out-scene target/model.vxc
```

---

## 2. Build, Check, Benchmark & GPU Visual QA Gate

```bash
# 1. Validate & compile an Asset Pack into a redistributable LZ4 .vxpack v2 binary
cargo run --release -p voxlet-cli -- check examples/packs/song-bianjing/pack.json
cargo run --release -p voxlet-cli -- pack-build examples/packs/song-bianjing/pack.json --out target/song-bianjing.vxpack

# 2. Compile & validate a scene consuming the Asset Pack into a compact LZ4 .vxc v2 bundle
cargo run --release -p voxlet-cli -- build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
cargo run --release -p voxlet-cli -- check target/qingming.vxc

# 3. Render deterministic headless Metal/Vulkan wgpu QA sheets & looping GIF
cargo run --release -p voxlet-cli -- render-qa target/qingming.vxc --out target/qa --width 1440 --height 720 --upscale 2

# 4. Run 820-actor full-scroll scale GPU benchmark
cargo run --release -p voxlet-cli -- bench target/qingming.vxc --actors 820 --frames 180
```

Inspect `scroll-day.png`, `scroll-night.png`, `choreography-4panel.png`, and `living-scroll.gif` via visual inspection before shipping.
