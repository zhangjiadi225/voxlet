<div align="center">

# VOXLET

**Domain-Agnostic Rust + `wgpu` Cross-Platform Hybrid Pixel World, True-Color 2D/2.5D Sprite Animation & Modeling-Grade 3D Sparse Micro-Voxel Engine**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Apple_M4_Metal-Sprite_613_FPS_%C2%B7_Sparse_Surface_318_FPS_%C2%B7_820_Actors_110_FPS-FF6B35)](./docs/BENCHMARK_REPORT.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_Native_Surface-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![Live Demo](https://img.shields.io/badge/Live_Demo-GitHub_Pages-0EA5E9?logo=githubpages&logoColor=white)](https://zhangjiadi225.github.io/voxlet/)
[![License](https://img.shields.io/badge/License-AGPL--3.0_%2F_Commercial-E11D48)](./COMMERCIAL_LICENSE.md)

**English** · **[简体中文](./README.zh-CN.md)** · **[🚀 Live WebGPU Studio](https://zhangjiadi225.github.io/voxlet/)** · **[📊 Official Metal Benchmark Report](./docs/BENCHMARK_REPORT.md)**

[DeepSeek Whale-Girl Sprite](#-deepseek-whale-girl-大肥鱼-true-color-sprite-pack) · [Playground](#-interactive-playground-appsstudio) · [Agent Skills](#-ai-agent-skills--repository-guide) · [3D Sparse Surface Baking](#-modeling-grade-3d-sparse-micro-voxel-surface-baking) · [Qingming Example](#-macro-world-example-qingming-rainbow-bridge) · [Benchmarks](#-verified-performance-summary)

</div>

---

## 📦 Zero-Download npm Packages

All JS/TS targets can consume Voxlet straight from npm with **no Rust toolchain and no secondary GitHub download**:

```bash
# Web / Electron / Tauri (bundled ~794 KB WebGPU WASM, zero config)
pnpm add @voxlet/web

# React Native / Expo (auto-installs offline @voxlet/native-ios & @voxlet/native-android via optionalDependencies)
pnpm add @voxlet/react-native

# Asset Compiler CLI (dispatches to platform-matched prebuilt Rust binary)
npx @voxlet/cli --help
```

```tsx
import { VoxletStage } from '@voxlet/web';

export function WebPreview() {
  return <VoxletStage bundleUrl="/deepseek-whale-stage.vxc" pixelUpscale={2} />;
}
```

## 🐋 DeepSeek Whale-Girl ("大肥鱼") True-Color Sprite Pack (`examples/packs/deepseek-whale`)

Built directly from the real community DeepSeek whale-maid spritesheets (`hunmer/aboutme-pets` / `PC2005-cloud/dsh-pet`) via **`voxlet dissect-sprite`**: **128 lossless `140×160` RGBA8 frames** (`32f × 4` clips: `idle`, `coding`, `eat_rice`, `pout`, `3.2s` natural cadence with GPU dual-frame smooth interpolation), rendered on Apple M4 Metal at native `upscale = 1` (**`634 FPS` / `0.002 ms` CPU**):

<div align="center">

| **Native RGBA8 Daylight (`upscale=1`)** | **`idle` (待机呼吸)** | **`coding` (敲代码)** | **`eat_rice` (炫白米饭)** | **`pout` (傲娇转身)** |
| :---: | :---: | :---: | :---: | :---: |
| <img src="./docs/media/deepseek-whale-showcase.png" width="160" alt="DeepSeek Whale-Girl True-Color Render" /> | <img src="./docs/media/deepseek-whale-idle.gif" width="160" alt="Idle breathing" /> | <img src="./docs/media/deepseek-whale-coding.gif" width="160" alt="Coding laptop" /> | <img src="./docs/media/deepseek-whale-eat-rice.gif" width="160" alt="Eating white rice" /> | <img src="./docs/media/deepseek-whale-pout.gif" width="160" alt="Tsundere pout" /> |
| <sub>`140×160` lossless RGBA8<br>zero color banding</sub> | <sub>`idle` · 16-frame loop<br>breathing & eye blink</sub> | <sub>`coding` · 16-frame loop<br>laptop & idea sparkle</sub> | <sub>`eat_rice` · 16-frame loop<br>steaming rice bowl</sub> | <sub>`pout` · 16-frame loop<br>side-profile pout</sub> |

</div>

> **Asset License Notice:** Voxlet's **engine code** is dual-licensed under **GNU AGPL-3.0 OR Commercial License** (see [`LICENSE`](./LICENSE) & [`COMMERCIAL_LICENSE.md`](./COMMERCIAL_LICENSE.md)). **All bundled/example visual assets** (`examples/packs/*`, `examples/scenes/*`, `examples/factory/*`, `docs/media/*`) are **STRICTLY NON-COMMERCIAL** (CC BY-NC-SA 4.0 / third-party attribution required; credits: 上善无形, ZipZipPipe, `lokicorvus/crosspet`, `hunmer/aboutme-pets`, `PC2005-cloud/dsh-pet`). See [`examples/packs/deepseek-whale/NOTICE.md`](./examples/packs/deepseek-whale/NOTICE.md) and [`examples/factory/NOTICE.md`](./examples/factory/NOTICE.md).

```tsx
import { VoxletView } from '@voxlet/react-native'; // or <VoxletStage /> from '@voxlet/web'

export function DeepSeekCompanion({ state }: { state: 'idle' | 'coding' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc" // 64-frame RGBA8 animation @ 613 FPS (0.002 ms CPU)
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```

---

## 🏭 Asset Factory Batch Pipeline (`voxlet batch`)

One manifest drives a **multi-core CPU dissection/baking stage**, **schema validation**, **single-device Metal GPU QA contact sheet generation**, and **1280×720 throughput benchmarking** across mixed 2D spritesheets, multi-state folders, and textured 3D `.glb` models:

<div align="center">

<img src="./docs/media/factory-contact-sheet.png" width="100%" alt="9-Asset AAA Factory Contact Sheet (Metal GPU QA)" />

<sub>
  <b>Real Metal GPU QA Contact Sheet — 9 / 9 passed via <code>./examples/factory/run-factory-bench.sh</code></b><br />
  Row 1–2: <code>deepseek_whale</code>, <code>claude_pet</code>, <code>gemini_pet</code>, <code>qwen_pet</code>, <code>gpt_pet</code>, <code>kimi_pet</code> (128f each @ 10 FPS) ·
  Row 3 (<code>320³</code> AAA Studio PBR): <code>CarConcept.glb</code> (<b>480k vox</b>, metallic clearcoat), <code>Nailong.glb</code> (<b>173k vox</b>, plush PBR), <code>DeepSeek-chan.vrm</code> (<b>318k vox</b>, VRM 1.0 anime whale-maid)
</sub>

</div>

| Metric | Measured (Apple M4 Metal, `1280×720`, `upscale=1`) |
| :--- | :--- |
| **Throughput (9 all-star AAA assets)** | **`2.42 s`** across 9 CPU threads (**`3.71 assets/s`**, **`4.80×`** speedup vs `11.63 s` 1-thread) |
| **GPU QA Contact Sheet (9 × `480×480` + stitch)** | **`1.25 s`** total (including dark studio PBR showrooms & 4 point lights) |
| **Total Content** | **`768` RGBA8 frames** + **`971,432` sparse 3D PBR micro-voxels** |
| **Payload Compression** | **`106.2 MB` raw → `38.9 MB` `.vxc` (`0.37×`)** · 3D heroes shrink **4.1×–13.9×** (`DeepSeek-chan.vrm`: `32.8 MB → 2.77 MB`) |
| **Sustained Runtime FPS** | **`613–621 FPS`** on 8/9 assets (**`311 FPS`** on `318k`-voxel `deepseek_whale_3d`), live **Chrome WebGPU `90–120 FPS`** |

> **Third-Party Asset Credits**: `CarConcept.glb` (**CC-BY 4.0**) is from [`KhronosGroup/glTF-Sample-Assets`](https://github.com/KhronosGroup/glTF-Sample-Assets); `DeepSeek-chan.vrm` (**CC BY-NC-SA 4.0**) is from [`tegnike/deepseek-chan-vrm`](https://github.com/tegnike/deepseek-chan-vrm); `nailong.fbx` is referenced from [`Lipeilin0307/Slacker-A-little-interesting-game`](https://github.com/Lipeilin0307/Slacker-A-little-interesting-game) for local non-commercial demo use only. The 6× 128-frame 2D AI-pet spritesheets are third-party community assets under **CC BY-NC-SA 4.0** from `hunmer/aboutme-pets` (non-commercial + attribution required; never bundled in core engine crates).

---

## 🎮 Interactive NLE Workstation (`apps/studio`)

A dark-engineering **4-panel WebGPU workstation** (**VOXLET STUDIO**): Left **Materials & Clips** library (`All / 2D / 2.5D / 3D` + `.vxc` import), Center **live WebGPU viewport** (`120 FPS` dual-frame GPU shader, **Pixel Shatter**, **Singularity Implode**, **Cross-Clip Pixel Morph**), Right **Inspector + draggable Cubic-Bezier Easing Curve**, and Bottom **resizable NLE Timeline** with transport controls, real per-frame RGBA8 filmstrip, motion-activity bars, and live **Frame Particle Data** (`Summary` & 120-row `Particle Grid`):

<div align="center">

<img src="./docs/media/studio-nle-workstation.png" width="100%" alt="VOXLET STUDIO 4-Panel NLE WebGPU Workstation" />

</div>

```bash
pnpm run playground
```

> **Live WebGPU Demo**: Open **[zhangjiadi225.github.io/voxlet](https://zhangjiadi225.github.io/voxlet/)** directly in a WebGPU-capable browser (Chrome / Edge / Safari 26+), with Metal reference fallback for non-WebGPU browsers.

---

## 🤖 AI Agent Skills & Repository Guide

| Doc / Skill | Purpose |
| :--- | :--- |
| [`AGENTS.md`](./AGENTS.md) | Repository directory map, invariants, and skill routing table |
| [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) | **Usage Guide**: all 8 CLI subcommands, Playground, React Native/Web integration, `HostPacket`, cross-platform packaging |
| [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) | **Production Guide**: 2D sprite, 2.5D layered cutout, 3D sparse surface, & macro world recipes + visual QA checklist |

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
# 1a. Multi-action manifest-driven spritesheets (aboutme-pets / dsh-pet & aldegad/sprite-gen)
#     Supports soft-alpha chroma unmixing, isolated dot cleanup, --stride, --max-frames,
#     premultiplied Lanczos3 resampling, and --align auto|union|per-frame
./target/release/voxlet dissect-sprite \
  --action idle:idle.webp:idle.json \
  --action coding:coding.webp:coding.json \
  --id deepseek_whale --max-frames 16 --target-height 160 --world-height 28 --align auto \
  --out-pack examples/packs/deepseek-whale/.fetched/pack \
  --out-scene examples/packs/deepseek-whale/.fetched/scene

# 1b. Multi-state transparent character folder (e.g. lokicorvus/crosspet characters/deepseek/)
./target/release/voxlet dissect-sprite \
  --from-dir raw_crosspet --states idle,thinking,writing,swim,eat \
  --id deepseek_crosspet --target-height 160 --world-height 28 --fps 2 \
  --out-pack target/crosspet-pack --out-scene target/crosspet-scene

# 1c. Single chroma-key spritesheet (--grid CxR, --auto-slice, or --manifest meta.json)
./target/release/voxlet dissect-sprite sheet.png \
  --id hero --grid 4x4 --target-height 160 --world-height 28 \
  --clips "idle:0-3,think:4-7" --fps 6 --bg-tolerance 70 \
  --out-pack target/hero-pack --out-scene target/hero-scene

# 2. Dissect 2.5D layered cutouts -> depth-ordered cards with full yaw/pitch/roll articulation
./target/release/voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack examples/packs/diorama --out-scene examples/scenes/diorama-stage

# 3. Bake real textured .glb / .obj 3D mesh -> 2-level sparse 8^3 surface shell (.vxpack + .vxc)
./target/release/voxlet bake-mesh model.glb --id hero_3d --resolution 128 \
  --out-pack target/hero_3d.vxpack --out-scene target/hero_3d.vxc

# 4. Batch asset factory pipeline (multi-core CPU + GPU QA contact sheet + benchmark report)
./target/release/voxlet batch examples/factory/.cache/manifest.json \
  --out examples/factory/out --render-qa --qa-size 360 --bench-frames 60 --upscale 2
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
| **DeepSeek Whale-Girl True-Color Sprite** | `520×520` (`1×` native) | **1** (64-frame RGBA8) | **`0.002 ms`** | **`1.631 ms`** | **613 FPS** |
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

**Engine Code** (`crates/*`, `packages/*`, `native/*`, `apps/studio/*`, `xtask/*`) is dual-licensed:
1. **[GNU AGPL-3.0](./LICENSE)** — Free for open-source projects, including web/SaaS/network services, provided you disclose the complete corresponding source code under AGPL-3.0.
2. **[Commercial License](./COMMERCIAL_LICENSE.md)** — Required for proprietary, closed-source, or commercial products without AGPL-3.0 source-disclosure obligations. Contact **`@zhangjiadi225`** privately on GitHub to obtain authorization.

**Visual Assets & Demo Resources** (`examples/packs/*`, `examples/scenes/*`, `examples/factory/*`, `docs/media/*`, and the GitHub Pages demo site) are **strictly non-commercial** and are NOT covered by an engine commercial license. See per-directory `NOTICE.md` files for upstream attributions.
