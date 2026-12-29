<div align="center">

# VOXLET

**A Rust and `wgpu` engine for editable pixel art, particle animation and 3D voxel worlds.**

[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/wgpu-24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![WebGPU](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![React Native](https://img.shields.io/badge/React_Native-Expo_%2F_Fabric-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![License](https://img.shields.io/badge/License-MIT-10B981)](./LICENSE)

**English** · **[简体中文](./README.zh-CN.md)** · **[Vision](./docs/VISION.md)** · **[Authoring Guide](./docs/AUTHORING.md)** · **[Benchmarks](./docs/BENCHMARK_REPORT.md)** · **[Website](https://zhangjiadi225.github.io/voxlet/)** · **[Playground](https://zhangjiadi225.github.io/voxlet/playground/#gallery)**

</div>

---

## Overview

Create in [Voxlet Studio](https://zhangjiadi225.github.io/voxlet/playground/) or work with an AI agent. Turn a [picture into editable parts](docs/MODEL_PLANES.md), [link a brushstroke to a moving tip](docs/MOTION_LINKS.md) or [try changes in a running world](docs/LIVE_WORLD_EDITS.md) before publishing. Web, iOS, Android and offline exports share the same Rust playback engine.

- **Try the engine.** Open the [Studio playground](docs/studio/README.md), [try a scene](docs/studio/showcases.md) and transfer the fox's star crown to the robot. [Save a project or extract a particle effect](docs/studio/export.md).
- **Edit the source.** [Airmail](examples/authoring/airmail/README.md) shows two actors sharing a drawing with independent color changes. Keep `entity.json` and its checks for part-level edits. Use [particle world authoring](docs/PARTICLE_WORLDS.md) to import named planes, preview without a GPU and publish scene revisions. Only v5 sources, Studio v3 projects, v6 scenes and v6 packs are supported.
- **Embed a scene.** An application can load a `.vxc`, issue commands and read the results. The compiler, agent decisions and demo presets can stay outside the playback runtime.

[Documentation](docs/README.md) · [Module and format boundaries](docs/ARCHITECTURE.md) · [Official examples](examples/)

## Directing actors from source

The [agent runtime guide](docs/AGENT_RUNTIME.md) connects the [two-seat VoxBot example](packages/web/examples/agent-runtime/) to live actor commands, [animation timing](docs/ANIMATION.md), [native effects](docs/EFFECTS.md) and [sprite sheet planning](docs/SPRITE_PLAN.md). It uses a compiler-enabled local web build.

Every actor in a source build can play [eight built-in particle motions](docs/EFFECTS.md#particle-animation-on-a-single-actor) without additional asset tracks. In Studio, select an actor and open **Motion → Particle VFX**. From a mounted stage, play Eclipse on `hero` or replace its ID with `"*"` to animate every current actor independently.

```ts
stage.sendPacket({ cmd: 'playActorParticles', actor_id: 'hero', motion: 'eclipse', duration_ms: 9000 });
```

## Quick Start

### Choose an integration

These instructions apply to Voxlet 1.2.0. For 1.1.0 use the [versioned instructions](https://github.com/zhangjiadi225/voxlet/blob/v1.1.0/README.md). Choose one package per app. The combined package shares one engine and the component installs its protocol dependency automatically.

| Host | Playback | Local generation and playback |
| --- | --- | --- |
| Web | `npm i @voxlet/web` | `npm i @voxlet/web-full` |
| React Native / Expo | `npm i @voxlet/react-native-player` | `npm i @voxlet/react-native` |

- **Generation only**. Run `npm i @voxlet/compiler` for standalone WebAssembly bindings. The combined web package already exposes them at `@voxlet/web-full/wasm`.
- **Native mobile**. React Native retrieves and verifies matching libraries at native build time. Swift and Kotlin hosts can pick the iOS framework or an Android architecture directly from [GitHub Releases](https://github.com/zhangjiadi225/voxlet/releases). See [native integration and caching](skills/voxlet-usage/references/host-integration.md#native-distribution).
- **Agent tools**. Install the global CLI and all skills, and register the MCP server for detected Codex, Claude Code and Cursor clients. Engine packages exclude these tools, Studio and sample assets.

```bash
npx -y @voxlet/cli setup
```

Use Node.js 18+, npm, curl, tar and a writable global npm prefix. Append `--agent codex`, `--agent claude-code` or `--agent cursor` to select a single client. Restart clients after setup. Run `voxlet update` to upgrade or `voxlet uninstall` to remove the global launcher and managed links and registrations. Cached files remain available.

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

### Manual MCP configuration for other clients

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

# 4. Build, query, and edit versioned v5 entities (see docs/AUTHORING.md)
voxlet entity build examples/authoring/inspector/entity.json --out target/inspector \
  --checks examples/authoring/inspector/checks.json

# 5. Validate, inspect, render GPU QA, and export video
voxlet check target/hero.vxc
voxlet inspect target/hero.vxc --summary --json
voxlet render-qa target/hero.vxc --out target/qa --sprite-qa
voxlet render-video target/hero.vxc --out target/hero.mp4 --fps 30 --duration-ms 3000
```

Run `voxlet --help` or `voxlet <command> --help` for all commands and JSON schema templates.

---

## Repository Structure

Web and desktop apps use the publishable SDKs to call the Rust engine (`apps/* → packages/* → crates/*`). The CLI composes Rust crates directly. See [architecture and ownership](docs/ARCHITECTURE.md).

| Path | Role | License |
| :--- | :--- | :--- |
| `crates/` | Rust core (`voxlet-format`, `voxlet-sim`, `voxlet-gpu`, `voxlet-compiler`, `voxlet-authoring`, `voxlet-ffi`, `voxlet-cli`) | MIT |
| `packages/` | Publishable npm SDKs (protocol, three web variants, two React Native variants and the CLI) | MIT |
| `native/` | iOS Swift (`VoxletKit.xcframework`) and Android Kotlin/JNI (`voxlet.aar`) wrappers | MIT |
| `xtask/` | Cross-platform packaging automation (`package-{web,ios,android,cli,npm}`) | MIT |
| `examples/` | Minimal MIT packs, scenes, and authoring fixtures (`airmail`, `voxbot-*`, `shanhai-dex`, `inspector`, `flex`, `vessel`, `bust`) | MIT |
| `apps/studio/` | Interactive WebGPU engine playground (`@voxlet/studio`) | MIT |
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

# Develop locally after preparing the WebAssembly module in docs/studio/README.md
pnpm --filter @voxlet/studio dev

# Full Playground with scene and object previews. Requires FFmpeg and a GPU renderer.
# Uses VOXLET_BIN or builds the development CLI if missing.
pnpm --filter @voxlet/studio run playground

# Run Desktop Pet in browser or Tauri dev mode
pnpm --filter @voxlet/desktop-pet dev
```

### Further documentation

- [`docs/VISION.md`](./docs/VISION.md) — Architecture charter & L0–L4 scope
- [`docs/AUTHORING.md`](./docs/AUTHORING.md) — Editable 2D/3D entity workflow & portable sessions
- [`docs/AUTHORING_CAPACITY.md`](./docs/AUTHORING_CAPACITY.md) — Capacity & incremental rebuild checks
- [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) & [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) — Agent usage and asset production guides

---

## License

Engine code (`crates/`, `packages/`, `native/`, `apps/`, `xtask/`) and `examples/` are licensed under the **[MIT License](./LICENSE)**.

Third-party/community demonstration assets under [`showcase/`](./showcase/NOTICE.md) (and rendered previews under `docs/media/deepseek-whale-*`, `docs/media/qingming-*`) are **strictly non-commercial** and are not covered by the MIT license.
