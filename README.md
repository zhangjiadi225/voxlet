# Voxlet

A high-performance, **Rust + `wgpu` cross-platform hybrid pixel world & choreography engine** built for **iOS (`CAMetalLayer`)**, **Android (`TextureView` + Vulkan/GLES)**, **React Native / Expo (`@voxlet/react-native`, modeled after `longbridge/nsh`)**, **Web (`@voxlet/web` WASM + WebGPU/WebGL2)**, and **Headless GPU AI Tooling (`voxlet` CLI)**.

Designed from the ground up to scale to massive living Chinese handscroll worlds such as **《清明上河图》(Along the River During the Qingming Festival)** with true 3D occlusion, continuous crowd simulation, and multi-actor dramatic choreography.

---

## Workspace Architecture

### Rust Engine Core (`Cargo.toml`)
- **`crates/voxlet-format`** — Compact LZ4-compressed `.vxc` binary bundle (`VXC1` magic + FNV-1a 64-bit checksum + `VoxletLimits` mobile memory guardrails), unifying:
  - 256-slot shared pixel material palette (`Solid`, `Water`, `FoliageWind`, `ClothBanner`, `EmissiveLantern`, `SilkGround`) with day/night color ramps;
  - `VoxelBrickAsset` dynamic 3D volumes;
  - `SparseWorldChunk` (`32×32×32` chunks partitioned into `8×8×8` bitmask sub-blocks);
  - `PixelCardAsset` 2.5D depth-tested pixel sprites/banners;
  - `RigTemplate` quaternion skeletons + analytic 2-bone IK + `NavSpline` + `ActorBehavior` + `DirectorCueSpec`.
- **`crates/voxlet-sim`** — Zero-GC deterministic 3D world simulator:
  - Hierarchical quaternion `TRS` transforms + analytic 3D 2-bone IK (`solve_two_bone_ik`);
  - Arc-length parameterized spline locomotion with stride-matched walk cycles (zero foot-sliding) and multi-level `ElevatedDeckSpan` arch snapping (pedestrians walk over curved bridges while boats sail directly underneath);
  - Autonomous crowd schedules + multi-actor `DirectorCueSpec` triggers (e.g. Rainbow Bridge boat mast lowering + spectator reactions);
  - Lightweight JSON `HostPacket` / `EngineEvent` command channel.
- **`crates/voxlet-gpu`** — Unified `wgpu` + WGSL hybrid pixel renderer:
  - **Pass 1A**: Frustum-culled Greedy-Meshed `32³` sparse world chunks with baked 4-level Voxel Corner Ambient Occlusion;
  - **Pass 1B**: Single-draw-call Instanced OBB **3D-DDA Voxel Raymarcher** with dynamic self-AO, `twist_yaw` deformation, per-actor palette remapping, and exact `@builtin(frag_depth)` (zero Venetian-blind slice gaps at any 3D angle);
  - **Pass 1C**: Instanced 2.5D depth-tested pixel cards driven by a 12Hz stepped GPU wind field;
  - **Pass 2**: Analytic Bian River flow-map ripples, automatic hull/pier contact whitewater foam, planar screen-space pixel reflections, 4-band cel-quantized day/night + multi-lantern lighting, and `< 0.1 ms` fullscreen 1px sepia-ink outlines;
  - **Pass 3**: Texel-snapped oblique handscroll camera & nearest-neighbor crisp pixel upscale.
- **`crates/voxlet-compiler`** — Constructive Solid Geometry (CSG), Song Dynasty (`营造法式`) parametric builders (`stamp_rainbow_arch_bridge`, `stamp_song_tavern_building`, `stamp_song_pitched_roof`), pure-Rust MagicaVoxel `.vox` & PNG pixel-card importers, declarative `.recipe.json` compiler, and static continuity validator.
- **`crates/voxlet-ffi` & `xtask`** — Cross-platform host bindings (C-ABI for iOS `CAMetalLayer`, JNI for Android `ANativeWindow`, and `wasm-bindgen` for WebGPU/WebGL2) + dynamic `VoxletKit.xcframework` / WASM packager.
- **`crates/voxlet-cli` (`voxlet`)** — Standalone native CLI (`build`, `check`, `render-qa`, `bench`).

### Host Bindings & Studio
- **`native/ios` & `native/android`** — `VoxletAppView.swift` (`CAMetalLayer` + `CADisplayLink` + 120Hz pan/pinch gestures) and `VoxletView.kt` (`TextureView` + `Choreographer` + `ScaleGestureDetector`).
- **`packages/react-native` (`@voxlet/react-native`)** — NSH-style `ExpoModulesCore` Fabric view (`<VoxletView bundleUri packet paused interactive onEvents onFailure />`) with SHA-256 verified prebuilt archive caching (`app.plugin.js` + `upstream.json`) and Android `NativeGestureUtil` touch coordination.
- **`packages/web` (`@voxlet/web`) & `apps/studio`** — Browser WASM/WebGPU `<VoxletStage />` component and interactive handscroll director workbench.

---

## Quick Start

```bash
# Run all Rust unit & validation tests
cargo test --workspace

# Build the flagship 《清明上河图·虹桥过船》 .vxc binary bundle
cargo run --release -p voxlet-cli -- build --preset qingming-rainbow-bridge --out target/qingming.vxc

# Render deterministic headless GPU QA sheets (day, lantern night, 4-beat mast-lowering strip, GIF)
cargo run --release -p voxlet-cli -- render-qa target/qingming.vxc --out target/qa --width 1440 --height 720 --upscale 2

# Run 820-actor full-scroll scale GPU benchmark at 1080p
cargo run --release -p voxlet-cli -- bench target/qingming.vxc --actors 820 --frames 180

# Package Web WASM or iOS VoxletKit.xcframework
cargo xtask package-web
cargo xtask package-ios
```
