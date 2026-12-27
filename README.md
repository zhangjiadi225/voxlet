<div align="center">

# VOXLET

**Cross-platform Rust + `wgpu` hybrid pixel & micro-voxel engine and asset compiler.**

[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/wgpu-24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![WebGPU](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![React Native](https://img.shields.io/badge/React_Native-Expo_%2F_Fabric-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![License](https://img.shields.io/badge/License-MIT-10B981)](./LICENSE)

**English** · **[简体中文](./README.zh-CN.md)** · **[Vision](./docs/VISION.md)** · **[Authoring Guide](./docs/AUTHORING.md)** · **[Benchmarks](./docs/BENCHMARK_REPORT.md)** · **[Live Studio](https://zhangjiadi225.github.io/voxlet/)**

</div>

---

## Overview

Voxlet compiles 2D sprites, layered cutouts, videos, and 3D meshes into compact `.vxc` / `.vxpack` bundles and renders them deterministically on **WebGPU, iOS Metal, Android Vulkan, React Native, and headless video export** using a single Rust + `wgpu` runtime.

- **Hybrid Rendering (`voxlet-gpu`)**: Lossless RGBA8 & 256-color Indexed-Delta 2D/2.5D sprites (`StepHold`), 3D `8×8×8` sparse PBR micro-voxel surfaces, 4-bone skinned 3D surfel shells (2-pass EWA splatting), Oklab cross-form particle morphing, and opt-in GPU particle emitters inside an addressable `.vxc` v5/v6 container (with capability-gated v6 extensions for rig/view drivers, sparse morph targets, and discrete appearance), plus an independent native-resolution `.vxvideo` / `.vxasset` media renderer.
- **Deterministic Asset Compiler (`voxlet-compiler`)**: Clean spritesheets, videos, RGBA layers, ASCII pixel grids, and `.glb` / `.vrm` / `.obj` meshes with automatic matting cleanup, palette locking, anchor alignment, and loop trimming.
- **Editable Entities (`voxlet-authoring`)**: Author 2D pixel layers and 3D particle surfaces from one versioned `entity.json` (v2–v4) with independent joint tracks, parameter/view drivers, sparse surface morphs, multi-view calibration, isolated playback evidence, guarded trial edits, and visual approval workflows.
- **Agent & QA Toolchain (`voxlet-cli`)**: 18 CLI subcommands, native stdio JSON-RPC 2.0 MCP server (`voxlet mcp`), semantic scene inspection (`voxlet inspect`), schema validation (`voxlet check`), headless GPU QA (`voxlet render-qa`), and deterministic video export (`voxlet render-video`).

---

## Directing actors from source

The [agent runtime guide](docs/AGENT_RUNTIME.md) connects the [two-seat VoxBot example](packages/web/examples/agent-runtime/) to live actor commands, [animation timing](docs/ANIMATION.md), [native effects](docs/EFFECTS.md) and [sprite sheet planning](docs/SPRITE_PLAN.md). It uses a compiler-enabled local web build.

## Quick Start

### Install SDKs (npm, no Rust toolchain required)

```bash
# Web / Electron / Tauri (bundled render-only WebGPU WASM ~435 KiB gzip)
pnpm add @voxlet/web

# React Native / Expo (bundles offline @voxlet/native-ios & @voxlet/native-android)
pnpm add @voxlet/react-native

# CLI & MCP server (prebuilt platform binary)
npx @voxlet/cli --help
```

### Embed in Web or React Native

```tsx
import { VoxletStage } from '@voxlet/web';

export function AvatarStage() {
  return (
    <VoxletStage
      bundleUrl="/scene.vxc"
      pixelUpscale={2}
      transparent
      packet={{ cmd: 'playActorClip', actor_id: 'hero', clip_id: 'idle' }}
    />
  );
}
```

```tsx
import { VoxletView } from '@voxlet/react-native';

export function NativeAvatar() {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///path/to/scene.vxc"
      transparent
      packet={{ cmd: 'playActorClip', actor_id: 'hero', clip_id: 'idle' }}
    />
  );
}
```

### Connect via MCP

```json
{
  "mcpServers": {
    "voxlet": {
      "command": "npx",
      "args": ["-y", "@voxlet/cli", "mcp"]
    }
  }
}
```

---

## CLI & Authoring Workflows

```bash
# 1. Zero-image L0 pixel sprite from declarative ASCII grid
voxlet schema pixel-grid --example > pet.json
voxlet craft-pixel pet.json --out-vxc target/pet.vxc

# 2. Dissect 2D spritesheet or video into 256-color Indexed-Delta sprites
voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc target/hero.vxc
voxlet dissect-video walk.mp4 --fps 24 --auto-loop --out-vxc target/walker.vxc

# 3. Bake textured 3D mesh (.glb / .vrm / .obj) into sparse micro-voxels or surfels
voxlet bake-mesh model.glb --representation surfel --resolution 256 --out-vxc target/model.vxc

# 4. Build, query, and edit versioned v2–v4 entities (see docs/AUTHORING.md)
voxlet entity build examples/authoring/inspector/entity.json --out target/inspector \
  --checks examples/authoring/inspector/checks.json

# 5. Validate, inspect, render GPU QA, and export video
voxlet check target/hero.vxc
voxlet inspect target/hero.vxc --summary --json
voxlet render-qa target/hero.vxc --out target/qa --sprite-qa
voxlet render-video target/hero.vxc --out target/hero.mp4 --fps 30 --duration-ms 3000
```

Run `voxlet --help` or `voxlet <command> --help` for all 18 commands and JSON schema templates.

---

## Repository Structure

Core engine code, publishable SDKs, and MIT examples are strictly separated from downstream apps and non-commercial showcase assets (`apps/* → packages/* → crates/*`):

| Path | Role | License |
| :--- | :--- | :--- |
| `crates/` | Rust core (`voxlet-format`, `voxlet-sim`, `voxlet-gpu`, `voxlet-compiler`, `voxlet-authoring`, `voxlet-ffi`, `voxlet-cli`) | MIT |
| `packages/` | Publishable npm SDKs (`@voxlet/protocol`, `web`, `react-native`, `cli`, `native-*`, `cli-platforms/*`) | MIT |
| `native/` | iOS Swift (`VoxletKit.xcframework`) and Android Kotlin/JNI (`voxlet.aar`) wrappers | MIT |
| `xtask/` | Cross-platform packaging automation (`package-{web,ios,android,cli,npm}`) | MIT |
| `examples/` | Minimal MIT packs, scenes, and authoring fixtures (`voxbot-*`, `shanhai-dex`, `inspector`, `flex`, `vessel`, `bust`) | MIT |
| `apps/studio/` | Independent WebGPU workstation & playground (`@voxlet/studio`) | MIT |
| `apps/desktop-pet/` | Independent Tauri v2 transparent desktop companion host (`@voxlet/desktop-pet`) | MIT |
| `showcase/` | Non-commercial third-party demo scenes, packs, and factory benchmarks (see [`showcase/NOTICE.md`](./showcase/NOTICE.md)) | Non-Commercial |

---

## Platform Support & Performance

| Target | Graphics API | Package / Wrapper | Status |
| :--- | :--- | :--- | :--- |
| **Desktop / CLI** | Metal · Vulkan · DX12 | [`crates/voxlet-cli`](./crates/voxlet-cli) | Verified end-to-end on macOS Metal |
| **Web** | WebGPU (`wasm32`) | [`@voxlet/web`](./packages/web) | Bundled WASM; requires WebGPU |
| **React Native / Expo** | Metal · Vulkan | [`@voxlet/react-native`](./packages/react-native) | TS package & native bridges ready |
| **iOS / Android** | Metal · Vulkan | [`native/ios`](./native/ios), [`native/android`](./native/android) | `xtask` build scripts ready |

Synchronous Metal GPU benchmarks on **Apple M4** (`wgpu::Maintain::Wait` every frame; full methodology in [`docs/BENCHMARK_REPORT.md`](./docs/BENCHMARK_REPORT.md)):

| Workload | Resolution (`upscale`) | CPU Sim (`p50`) | Sync Frame (`p50`) | FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: |
| True-color 2D sprite (1 actor) | `520×520` (`1×`) | `0.002 ms` | `1.631 ms` | **613 FPS** |
| `128³` sparse micro-voxel shell (66k voxels) | `520×520` (`1×`) | `0.001 ms` | `3.145 ms` | **318 FPS** |
| Macro voxel scene (68 actors, 607 bricks) | `1920×1080` (`2×`) | `0.173 ms` | `3.423 ms` | **292 FPS** |
| Macro voxel census scale (820 actors, 7,214 bricks) | `1920×1080` (`2×`) | `1.181 ms` | `9.074 ms` | **110 FPS** |

---

## Development

```bash
# Core engine & SDK verification (Rust clippy, workspace tests, publishable TS packages)
pnpm run check

# Build independent apps (Studio & Desktop Pet)
pnpm run build:apps

# Run Studio playground independently
pnpm --filter @voxlet/studio run build:wasm
pnpm --filter @voxlet/studio run playground

# Run Desktop Pet in browser or Tauri dev mode
pnpm --filter @voxlet/desktop-pet dev
```

Further documentation:
- [`docs/VISION.md`](./docs/VISION.md) — Architecture charter & L0–L4 scope
- [`docs/AUTHORING.md`](./docs/AUTHORING.md) — Editable 2D/3D entity workflow & portable sessions
- [`docs/AUTHORING_CAPACITY.md`](./docs/AUTHORING_CAPACITY.md) — Capacity & incremental rebuild checks
- [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) & [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) — Agent usage and asset production guides

---

## License

Engine code (`crates/`, `packages/`, `native/`, `apps/`, `xtask/`) and `examples/` are licensed under the **[MIT License](./LICENSE)**.

Third-party/community demonstration assets under [`showcase/`](./showcase/NOTICE.md) (and rendered previews under `docs/media/deepseek-whale-*`, `docs/media/qingming-*`) are **strictly non-commercial** and are not covered by the MIT license.
