<div align="center">

# VOXLET

**Domain-Agnostic Rust + `wgpu` Cross-Platform Hybrid Pixel World, High-FPS Indexed-Delta 2D/2.5D Sprite Engine & Modeling-Grade 3D Sparse Micro-Voxel Engine**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Apple_M4_Metal-Sprite_613_FPS_%C2%B7_Sparse_Surface_318_FPS_%C2%B7_820_Actors_110_FPS-FF6B35)](./docs/BENCHMARK_REPORT.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_Native_Surface-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![Live Demo](https://img.shields.io/badge/Live_WebGPU_Studio-zhangjiadi225.github.io%2Fvoxlet-0A84FF?logo=githubpages&logoColor=white)](https://zhangjiadi225.github.io/voxlet/)
[![License](https://img.shields.io/badge/License-AGPL--3.0_%2F_Commercial-E11D48)](./COMMERCIAL_LICENSE.md)

**English** · **[简体中文](./README.zh-CN.md)** · **[Project Vision](./docs/VISION.md)** · **[Live WebGPU Studio (EN / 中文)](https://zhangjiadi225.github.io/voxlet/)** · **[Official Metal Benchmark Report](./docs/BENCHMARK_REPORT.md)**

[Live Studio](#-voxlet-studio--bilingual-webgpu-workstation-appsstudio) · [Core Capabilities](#-whats-new-in-v02) · [DeepSeek Sprite Pack](#-deepseek-whale-girl-大肥鱼-480-frame-indexed-delta-sprite-pack) · [CLI & MCP](#-zero-token-waste-cli--native-mcp-server) · [3D Sparse Surface](#-modeling-grade-3d-sparse-micro-voxel-surface-baking) · [Benchmarks](#-verified-performance-summary)

</div>

---

## Live Preview

> **Try Voxlet Studio in your browser (WebGPU · EN / 中文 switch in the top-right corner):**
>
> **https://zhangjiadi225.github.io/voxlet/**
>
> Includes **22 live interactive assets** (`9` 2D high-FPS Indexed-Delta pets & turntables, `11` 2.5D MIT ShanHai VoxDex creatures & sprite stacks, `2` `320³` rigid PBR 3D heroes), one-click **Action Chain / Morph / Agent / HD-2D Night** demos, **Pixel Lab** dynamic pixel density studio, **5-track NLE Storyboard**, **WebCodecs MP4/WebM/PNG export**, and **MCP Spatial Inspector**.

---

## Voxlet Studio — Bilingual WebGPU Workstation (`apps/studio`)

A clean macOS / NLE-inspired **4-panel WebGPU workstation** supporting instant **English / 简体中文** switching (`🌐 中文 / EN` button in the top-right bar):

- **Left Library**: Searchable (EN + ZH) `All / 2D / 2.5D / 3D` gallery (`22` curated assets) + local `.png / .webp / .jpg / .glb / .vrm / .vxc` import.
- **Center Live WebGPU Stage**: `120 FPS` real-time rendering with floating glass dock for universal **Particle Shatter**, **Singularity Implode**, **Oklab Cross-Asset Particle Morph** (`Flow / Vortex / Reform`, `2D ↔ 2.5D ↔ 3D`), Day/Night lighting, and camera orbit/pan.
- **Right Inspector (`Motion / Scene / Curve`)**: Default-open **Actions & Chaining**, **Modular Sockets** (live rigid bone accessory swap), **Particle VFX**, **Cross-Asset Morph**, collapsible **Agent Interaction** (7 states, emotion bursts, lip-sync, pixel speech bubbles), **HD-2D lighting/parallax/DoF**, and a draggable **Cubic-Bezier Easing Curve**.
- **Bottom NLE Timeline & Storyboard**: Transport bar, real per-frame filmstrip thumbnails, `Indexed-Delta · 256c` codec indicator, live **Frame Particle Data** (`Summary` & `Detail`), and a **5-track drag-to-retime Storyboard** (`MOTION / MORPH / CAMERA / LOOK/FX / AGENT`) with deterministic **WebCodecs MP4/WebM/PNG** export.

<div align="center">

<a href="https://zhangjiadi225.github.io/voxlet/">
  <img src="./docs/media/studio-nle-workstation.png" width="100%" alt="Voxlet Studio — Live WebGPU Pixel & Voxel Workstation" />
</a>

<sub><b>Live WebGPU Studio — <a href="https://zhangjiadi225.github.io/voxlet/">zhangjiadi225.github.io/voxlet</a> (click top-right <code>中文 / EN</code> to switch languages)</b></sub>

</div>

```bash
pnpm run playground
```

---

## What's New in v0.2

- **Schema v3 `256`-Color Indexed-Delta Sprite Codec** (`voxlet-format` + `voxlet-gpu`): Adaptive median-cut palette + XOR inter-frame delta compression with native GPU 1-byte/pixel palette lookup (**4× smaller VRAM**, 100% backward-compatible with v2 `.vxc`/`.vxpack`), enabling **full un-subsampled `480`-frame (`120f × 4 @ 12 FPS`)** crisp discrete sprite animations without blurry deformation.
- **Native 24 FPS Video-to-Pixel Pipeline (`voxlet dissect-video`)**: Direct `ffmpeg` frame extraction → PixelOE contrast-aware pixelization → 256-color Indexed-Delta `StepHold` Asset Packs.
- **Zero-Deformation Rigid Animation & Modular Rig Sockets**: Crisp frame-accurate sprites (`StepHold`, zero optical-flow warping or jelly bending), rigid multi-skin GLB/VRM baking, and live bone-attached swappable accessories (`RigSocketSpec` / `HostPacket::SetSocketPart`).
- **Pixel Lab (Dynamic Pixel Density Studio)**: Interactive pixel-density slider (`16 px` → `Max`), `PixelOE / Nearest / Lanczos` filters, outline enhancement, palette quantization (`8 / 16 / 32 / 64` colors + Bayer dithering), and in-browser 3D `.glb/.vrm` voxel resolution baking (`24³–384³`).
- **Universal GPU Transitions & VFX**: Cubic-Bezier cross-clip blending, Oklab cross-asset particle morph (`2D ↔ 2.5D ↔ 3D`), and universal `Shatter` & `Singularity` particle bursts across every 2D, 2.5D, and 3D asset.
- **Pixel Agent Runtime & Native MCP Server (`voxlet mcp`)**: 7 semantic states (`idle / thinking / coding / talking / celebrate / error / sleeping`), emotion bursts, lip-sync, pixel speech bubbles, semantic 3D scene inspection (`voxlet inspect`), and stdio JSON-RPC 2.0 MCP tools for AI agents.
- **Deterministic HD Video Export**: `voxlet render-video` CLI (`MP4 / WebM / ProRes MOV / GIF / WebP / PNG seq`, alpha transparency, storyboard replay) plus in-browser WebCodecs zero-dropped-frame export.

---

## Zero-Download npm Packages

All JS/TS targets consume Voxlet straight from npm with **no Rust toolchain and no secondary GitHub download**:

```bash
# Web / Electron / Tauri (bundled WebGPU WASM, zero config)
pnpm add @voxlet/web

# React Native / Expo (auto-installs offline @voxlet/native-ios & @voxlet/native-android via optionalDependencies)
pnpm add @voxlet/react-native

# Asset Compiler & MCP CLI (dispatches to platform-matched prebuilt Rust binary)
npx @voxlet/cli --help
```

```tsx
import { VoxletStage } from '@voxlet/web';

export function WebPreview() {
  return <VoxletStage bundleUrl="/deepseek-whale-stage.vxc" pixelUpscale={2} morphOnSwitch />;
}
```

---

## DeepSeek Whale-Girl ("大肥鱼") 480-Frame Indexed-Delta Sprite Pack

Compiled from real community DeepSeek whale-maid spritesheets (`hunmer/aboutme-pets` / `PC2005-cloud/dsh-pet`) via **`voxlet dissect-sprite --output-fps 12`**: **480 full continuous `140×160` frames** (`120f × 4` clips: `idle`, `coding`, `eat_rice`, `pout`, `10.0s` smooth loop, `Indexed-Delta 256c`, pedestal-free `chunks = 0`):

<div align="center">

| **Clean Daylight (`chunks=0`)** | **`idle` (Idle)** | **`coding` (Coding)** | **`eat_rice` (Eating)** | **`pout` (Pout)** |
| :---: | :---: | :---: | :---: | :---: |
| <img src="./docs/media/deepseek-whale-showcase.png" width="160" alt="DeepSeek Whale-Girl Clean Render" /> | <img src="./docs/media/deepseek-whale-idle.gif" width="160" alt="Idle breathing" /> | <img src="./docs/media/deepseek-whale-coding.gif" width="160" alt="Coding laptop" /> | <img src="./docs/media/deepseek-whale-eat-rice.gif" width="160" alt="Eating white rice" /> | <img src="./docs/media/deepseek-whale-pout.gif" width="160" alt="Tsundere pout" /> |
| <sub>`140×160` Indexed-Delta 256c<br>pedestal-free, zero banding</sub> | <sub>`idle` · 120f @ 12 FPS<br>breathing & eye blink</sub> | <sub>`coding` · 120f @ 12 FPS<br>laptop & idea sparkle</sub> | <sub>`eat_rice` · 120f @ 12 FPS<br>steaming rice bowl</sub> | <sub>`pout` · 120f @ 12 FPS<br>side-profile pout</sub> |

</div>

> **Asset License Notice:** Voxlet's **engine code** is dual-licensed under **GNU AGPL-3.0 OR Commercial License** (see [`LICENSE`](./LICENSE) & [`COMMERCIAL_LICENSE.md`](./COMMERCIAL_LICENSE.md)). **Official MIT Packs** (`examples/packs/shanhai-dex`, `examples/packs/voxbot-*`) are MIT-licensed; **community/third-party visual assets** (`examples/packs/deepseek-whale`, `examples/factory/*`, `docs/media/deepseek-whale-*`) are **STRICTLY NON-COMMERCIAL** (CC BY-NC-SA 4.0 / upstream attribution required). See [`examples/packs/deepseek-whale/NOTICE.md`](./examples/packs/deepseek-whale/NOTICE.md) and [`examples/factory/NOTICE.md`](./examples/factory/NOTICE.md).

```tsx
import { VoxletView } from '@voxlet/react-native'; // or <VoxletStage /> from '@voxlet/web'

export function DeepSeekCompanion({ state }: { state: 'idle' | 'coding' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc"
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```

---

## Asset Factory Batch Pipeline (`voxlet batch`)

One manifest drives **multi-core CPU dissection/baking**, **schema & spatial validation**, **single-device GPU QA contact sheets**, and **`1280×720` throughput benchmarking** across mixed 2D spritesheets and textured `320³` PBR 3D `.glb` models:

<div align="center">

<img src="./docs/media/factory-contact-sheet.png" width="100%" alt="9-Asset AAA Factory Contact Sheet (Metal GPU QA)" />

<sub>
  <b>Real Metal GPU QA Contact Sheet via <code>./examples/factory/run-factory-bench.sh</code></b><br />
  Live Studio ships 8 full-480f 2D AI pets (<code>DeepSeek</code>, <code>Claude</code>, <code>Gemini</code>, <code>Qwen</code>, <code>GPT</code>, <code>Kimi</code>, <code>GLM</code>, <code>Grok</code>), 10 MIT ShanHai VoxDex 2.5D creatures, 2 MIT VoxBot 2D/2.5D assets, and 2 <code>320³</code> rigid PBR 3D heroes (<code>3D Nailong</code> &amp; <code>Concept Supercar</code>).
</sub>

</div>

> **Third-Party Asset Credits**: `CarConcept.glb` (**CC-BY 4.0**) is from [`KhronosGroup/glTF-Sample-Assets`](https://github.com/KhronosGroup/glTF-Sample-Assets); `nailong.fbx` is referenced from [`Lipeilin0307/Slacker-A-little-interesting-game`](https://github.com/Lipeilin0307/Slacker-A-little-interesting-game) for local non-commercial demo use only. The 2D AI-pet spritesheets are third-party community assets under **CC BY-NC-SA 4.0** from `hunmer/aboutme-pets` (non-commercial + attribution required; never bundled in core engine crates).

---

## Modeling-Grade 3D Sparse Micro-Voxel Surface Baking (`SparseSurfaceVolume`)

Voxlet stores **only the outer surface shell ($O(N^2)$ instead of $O(N^3)$)** in a 2-level `8×8×8` sparse macro-grid with **per-voxel true-color RGB8** and **2-byte octahedral-encoded smooth vertex normals**:

<div align="center">

<img src="./docs/media/sparse-surface-baker-demo.png" width="280" alt="128^3 Sparse Surface Micro-Voxel Sphere with Smooth Octahedral Normals" />

<sub>
  <b>Verified Metal GPU Render: <code>voxlet bake-mesh test_planet.obj --resolution 128</code> (<code>upscale=1</code>, <code>318 FPS</code>)</b><br />
  Surface grid <code>128³</code> · <b>66,156</b> true-color RGB8 surface voxels · <b>1,128 / 4,096 (<code>27.5%</code>)</b> occupied <code>8³</code> macro blocks · smooth octahedral normals + crisp 1px outer silhouette ink.
</sub>

</div>

---

## Zero-Token-Waste CLI & Native MCP Server

```bash
# 1. Dissect 2D multi-action spritesheets -> 256-color Indexed-Delta Asset Packs
./target/release/voxlet dissect-sprite \
  --action idle:idle.webp:idle.json \
  --action coding:coding.webp:coding.json \
  --id deepseek_whale --output-fps 12 --target-height 160 --world-height 28 --align auto \
  --out-pack target/pack --out-scene target/scene

# 2. Extract high-FPS video/GIF frames via ffmpeg -> 24 FPS Indexed-Delta StepHold sprites
./target/release/voxlet dissect-video \
  --action idle:idle.mp4 --action wave:wave.mp4 \
  --id mascot --fps 24 --target-height 160 --pixelize-mode contrast \
  --out-pack target/mascot-pack --out-scene target/mascot-scene

# 3. Dissect 2.5D layered cutouts or horizontal sprite stacks
./target/release/voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack target/diorama-pack --out-scene target/diorama-scene

# 4. Bake textured .glb / .vrm / .obj 3D mesh -> 2-level sparse 8^3 PBR surface shell (up to 384³)
./target/release/voxlet bake-mesh model.glb --id hero_3d --resolution 320 \
  --out-pack target/hero_3d.vxpack --out-scene target/hero_3d.vxc

# 5. Deterministic headless GPU video export (MP4 / WebM / ProRes / GIF / WebP / PNG seq)
./target/release/voxlet render-video scene.vxc --out demo.mp4 --fps 30 --duration-ms 4000 --aspect 16:9

# 6. Semantic 3D spatial inspection & native stdio JSON-RPC 2.0 MCP server for AI agents
./target/release/voxlet inspect scene.vxc --json
./target/release/voxlet mcp
```

### AI Agent Skills & Repository Guide

| Doc / Skill | Purpose |
| :--- | :--- |
| [`AGENTS.md`](./AGENTS.md) | Repository directory map, invariants, and skill routing table |
| [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) | **Usage Guide**: CLI subcommands, Studio Playground, MCP, React Native/Web integration, `HostPacket`, packaging |
| [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) | **Production Guide**: 2D sprites, 24 FPS video dissection, 2.5D stacks/layers, 3D sparse PBR baking, and GPU QA gates |

---

## Verified Performance Summary

> Full methodology and reproduction commands: **[`docs/BENCHMARK_REPORT.md`](./docs/BENCHMARK_REPORT.md)**.

Measured on **Apple M4** (`macOS 26.6.2`, `rustc 1.100.1 --release`, native Metal backend, strict synchronous `wgpu::Maintain::Wait` every frame):

| Workload | Output Res (`upscale`) | Actors / Surface | CPU Sim (`p50`) | Total Sync Frame (`p50`) | Sustained FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **DeepSeek Whale-Girl True-Color Sprite** | `520×520` (`1×` native) | **1** (RGBA8 / Indexed-Delta) | **`0.002 ms`** | **`1.631 ms`** | **613 FPS** |
| **128³ Sparse Micro-Voxel Surface Sphere** | `520×520` (`1×` native) | **1** (66,156 voxels) | **`0.001 ms`** | **`3.145 ms`** | **318 FPS** |
| **Qingming Rainbow Bridge (Default)** | `1920×1080` (`2×`) | **68** (607 OBB bricks) | **`0.173 ms`** | **`3.423 ms`** | **292 FPS** |
| **Full Qingming Scroll Census Scale** | `1920×1080` (`2×`) | **820** (7,214 OBB bricks) | **`1.181 ms`** | **`9.074 ms`** | **110 FPS** |

---

## Cross-Platform Matrix

| Platform / Host | Graphics API | Artifact / Package | Status |
| :--- | :--- | :--- | :--- |
| **iOS** | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | Build script ready (`cargo xtask package-ios`) |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | Gradle AAR & JNI bridge ready (requires host Android NDK/SDK) |
| **React Native / Expo** | **Metal / Vulkan** (native loop) | [`@voxlet/react-native`](./packages/react-native) | Built & verified via `pnpm run build:ts` |
| **Web** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) + [`apps/studio`](./apps/studio) | Live on [GitHub Pages](https://zhangjiadi225.github.io/voxlet/) |
| **Desktop / Headless CLI** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) | **Verified end-to-end on macOS Metal** |

---

## Quick Verification

```bash
pnpm run check   # cargo clippy -D warnings + cargo test --workspace + pnpm run build:ts
```

## License

**Engine Code** (`crates/*`, `packages/*`, `native/*`, `apps/studio/*`, `xtask/*`) is dual-licensed:
1. **[GNU AGPL-3.0](./LICENSE)** — Free for open-source projects, including web/SaaS/network services, provided you disclose the complete corresponding source code under AGPL-3.0.
2. **[Commercial License](./COMMERCIAL_LICENSE.md)** — Required for proprietary, closed-source, or commercial products without AGPL-3.0 source-disclosure obligations. Contact **`@zhangjiadi225`** privately on GitHub to obtain authorization.

**Visual Assets & Demo Resources**: Official MIT assets (`examples/packs/shanhai-dex`, `examples/packs/voxbot-*`) are MIT-licensed; third-party/community packs (`examples/packs/deepseek-whale`, `examples/factory/*`, `docs/media/deepseek-whale-*`, and community items in the GitHub Pages demo) are **strictly non-commercial** and NOT covered by an engine commercial license. See per-directory `NOTICE.md` files for upstream attributions.
