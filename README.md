<div align="center">

# VOXLET

**Domain-Agnostic Rust + `wgpu` Cross-Platform Hybrid Pixel World, True-Color 2D/2.5D Sprite Animation & Modeling-Grade 3D Sparse Micro-Voxel Engine**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Apple_M4_Metal-Sprite_611_FPS_%C2%B7_Sparse_Surface_318_FPS_%C2%B7_820_Actors_110_FPS-FF6B35)](./docs/BENCHMARK_REPORT.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_Native_Surface-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![License](https://img.shields.io/badge/License-MIT_%2F_Apache--2.0-2EA043)](./Cargo.toml)

**English** · **[简体中文](./README.zh-CN.md)** · **[📊 Official Metal Benchmark Report](./docs/BENCHMARK_REPORT.md)**

[DeepSeek Whale-Girl Sprite](#-deepseek-whale-girl-大肥鱼-true-color-sprite-restoration) · [3D Sparse Surface Baking](#-modeling-grade-3d-sparse-micro-voxel-surface-baking) · [Dissection CLI](#-zero-token-waste-2d--25d--3d-dissection-cli) · [Qingming Example](#-macro-world-example-qingming-rainbow-bridge) · [Benchmarks](#-verified-performance-summary) · [Cross-Platform](#-cross-platform-matrix)

</div>

---

## 🐋 DeepSeek Whale-Girl ("大肥鱼") True-Color Sprite Restoration (`examples/packs/deepseek-whale`)

Instead of crude programmer-art blocks or lossy 255-color palette clamping, the 4×4 DeepSeek whale-maid spritesheet below was processed directly through **`voxlet dissect-sprite`** (**`29.4 ms`** end-to-end): automatic border-seeded BFS chroma-key removal + 2px anti-halo edge defringing + head-centered baseline alignment + lossless **RGBA8 `PixelCardAsset`** + 16-frame / 4-clip rig & stage generation—rendered at native `upscale = 1` on Metal GPU (**`611 FPS` / `0.002 ms` CPU**):

<div align="center">

| **Native RGBA8 Daylight (`upscale=1`)** | **`idle` (Tail Wag)** | **`think` (R1 Sparkle)** | **`eat_rice` (炫白米饭)** | **`pout` (Tsundere)** |
| :---: | :---: | :---: | :---: | :---: |
| <img src="./docs/media/deepseek-whale-showcase.png" width="160" alt="DeepSeek Whale-Girl True-Color Render" /> | <img src="./docs/media/deepseek-whale-idle.gif" width="160" alt="Idle tail wag" /> | <img src="./docs/media/deepseek-whale-think.gif" width="160" alt="Thinking lightbulb" /> | <img src="./docs/media/deepseek-whale-eat-rice.gif" width="160" alt="Eating steaming white rice" /> | <img src="./docs/media/deepseek-whale-pout.gif" width="160" alt="Puffed-cheek pout" /> |
| <sub>`121×160` lossless RGBA8<br>zero color banding</sub> | <sub>`idle` · 4-frame loop<br>breathing & tail wag</sub> | <sub>`think` · 4-frame loop<br>hand on chin + lightbulb</sub> | <sub>`eat_rice` · 4-frame loop<br>rice bowl & chopsticks</sub> | <sub>`pout` · 4-frame loop<br>hands on hips pout</sub> |

</div>

```tsx
import { VoxletView } from '@voxlet/react-native'; // or <VoxletStage /> from '@voxlet/web'

export function DeepSeekCompanion({ state }: { state: 'idle' | 'think' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc" // 16-frame RGBA8 animation @ 611 FPS (0.002 ms CPU)
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```

---

## 🌐 Modeling-Grade 3D Sparse Micro-Voxel Surface Baking (`SparseSurfaceVolume`)

To approach high-poly 3D modeling fidelity inside a voxel raymarcher, Voxlet stores **only the outer surface shell ($O(N^2)$ instead of $O(N^3)$)** in a 2-level `8×8×8` sparse macro-grid with **per-voxel true-color RGB8** and **2-byte octahedral-encoded smooth vertex normals**:

<div align="center">

<img src="./docs/media/sparse-surface-baker-demo.png" width="280" alt="128^3 Sparse Surface Micro-Voxel Sphere with Smooth Octahedral Normals" />

<sub>
  <b>Verified Metal GPU Render: `voxlet bake-mesh test_planet.obj --resolution 128` (`upscale=1`, `318 FPS`)</b><br />
  Surface grid `128³` · <b>66,156</b> true-color RGB8 surface voxels · <b>1,128 / 4,096 (`27.5%`)</b> occupied `8³` macro blocks (empty interior & exterior blocks consume zero memory and skip in 1 DDA step) · smooth octahedral normals + crisp 1px outer silhouette ink.
</sub>

</div>

---

## 🛠️ Zero-Token-Waste 2D / 2.5D / 3D Dissection CLI

```bash
# 1. Dissect 2D spritesheet -> lossless RGBA8 Asset Pack + Showcase Scene
./target/release/voxlet dissect-sprite sheet.png \
  --id deepseek_whale --grid 4x4 --target-height 160 --world-height 28 \
  --clips "idle:0-3,think:4-7,eat_rice:8-11,pout:12-15" --fps 6 --bg-tolerance 70 \
  --out-pack examples/packs/deepseek-whale \
  --out-scene examples/scenes/deepseek-whale-stage

# 2. Dissect 2.5D layered cutouts -> depth-ordered cards with full yaw/pitch/roll articulation
./target/release/voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack examples/packs/diorama --out-scene examples/scenes/diorama-stage

# 3. Bake real textured .glb / .obj 3D mesh -> 2-level sparse 8^3 surface shell (.vxpack + .vxc)
./target/release/voxlet bake-mesh model.glb --id hero_3d --resolution 128 \
  --out-pack target/hero_3d.vxpack --out-scene target/hero_3d.vxc
```

---

## 🏯 Macro-World Example: Qingming Rainbow Bridge (`examples/packs/song-bianjing`)

Combines greedy-meshed `32³` sparse world chunks, articulated voxel actors & cargo boats, wind-driven 2.5D banners/willows, planar river reflections, and `ActorXWindow` spatial choreography inside a single **`63.3 KB`** `.vxc` bundle:

<div align="center">

<img src="./docs/media/qingming-living-scroll.gif" width="100%" alt="Qingming Rainbow Bridge Mast-Lowering Choreography" />

| **Aged-Silk Daylight (`night_blend = 0.0`)** | **Lantern Night (`night_blend = 0.92`)** |
| :---: | :---: |
| <img src="./docs/media/qingming-scroll-day.png" width="100%" alt="Qingming Daylight" /> | <img src="./docs/media/qingming-scroll-night.png" width="100%" alt="Qingming Night" /> |

</div>

---

## 📊 Verified Performance Summary

> Full methodology and reproduction commands: **[`docs/BENCHMARK_REPORT.md`](./docs/BENCHMARK_REPORT.md)**.

Measured on **Apple M4** (`macOS 26.6.2`, `rustc 1.100.1 --release`, native Metal backend, strict synchronous `wgpu::Maintain::Wait` every frame):

| Workload | Output Res (`upscale`) | Actors / Surface | CPU Sim (`p50`) | Total Sync Frame (`p50`) | Sustained FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **DeepSeek Whale-Girl True-Color Sprite** | `520×520` (`1×` native) | **1** (16-frame RGBA8) | **`0.002 ms`** | **`1.637 ms`** | **611 FPS** |
| **128³ Sparse Micro-Voxel Surface Sphere** | `520×520` (`1×` native) | **1** (66,156 voxels) | **`0.001 ms`** | **`3.145 ms`** | **318 FPS** |
| **Qingming Rainbow Bridge (Default)** | `1920×1080` (`2×`) | **68** (607 OBB bricks) | **`0.173 ms`** | **`3.423 ms`** | **292 FPS** |
| **Full Qingming Scroll Census Scale** | `1920×1080` (`2×`) | **820** (7,214 OBB bricks) | **`1.181 ms`** | **`9.074 ms`** | **110 FPS** |

---

## 📱 Cross-Platform Matrix

| Platform / Host | Graphics API | Artifact / Package | Status |
| :--- | :--- | :--- | :--- |
| **iOS** | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | Build script ready (`cargo xtask package-ios`) |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | Gradle AAR & JNI bridge ready (requires host Android NDK/SDK) |
| **React Native / Expo** | **Metal / Vulkan** (native loop) | [`@voxlet/react-native`](./packages/react-native) | Built & verified via `pnpm run build:ts` |
| **Web** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) + [`apps/studio`](./apps/studio) | Built & verified via `pnpm run build:ts` |
| **Desktop / Headless CLI** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) | **Verified end-to-end on macOS Metal** |

---

## ⚡ Quick Verification

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm run build:ts
```

## 📄 License

Licensed under either of [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0) or [MIT License](https://opensource.org/licenses/MIT) at your option.
