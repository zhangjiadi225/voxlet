---
name: voxlet-usage
description: Use, run, integrate, and package the Voxlet cross-platform Rust + wgpu pixel/voxel engine — all 9 CLI subcommands, interactive VOXLET STUDIO Playground, GitHub Pages deploy, React Native (<VoxletView />), WebGPU (<VoxletStage />), HostPacket control, and iOS/Android/Web builds.
---

# Voxlet Usage Guide (使用指南)

Use this skill when running the `voxlet` CLI, launching or deploying **VOXLET STUDIO**, integrating Voxlet into React Native / Web / iOS / Android apps, sending `HostPacket` commands, or packaging cross-platform artifacts.

> To **produce** 2D sprites, 2.5D cutouts, 3D baked PBR meshes, Asset Packs, or choreographed worlds, use [`skills/voxlet-craft/SKILL.md`](../voxlet-craft/SKILL.md) instead.

## Quick Architecture Overview

Voxlet combines **4 rendering primitives** inside a single `.vxc` v2 bundle (LZ4 + FNV64 checksum):
1. **Static Macro World (`32³` sparse chunks)**: Greedy-meshed voxel terrain & architecture.
2. **Dynamic Articulated Bricks (OBB / `SparseSurfaceVolume`)**: Rigid skeletal parts OR modeling-grade `8×8×8` sparse surface shells (`up to 384³`) with RGB8 + octahedral smooth normals + studio PBR (`MaterialKind::SparsePbrSurface = 8`).
3. **2.5D / 2D Pixel Cards (`PixelCardAsset`)**: Palette-indexed wind banners/foliage OR lossless **true-color RGBA8** animated sprites with dual-frame smooth GPU shader & `yaw/pitch/roll` articulation.
4. **Spatial Choreography (`director_cues`)**: Spline patrol actors, water reflection/buoyancy, day/night LUT blending, and camera tours.

## 1. Build & Run the CLI (9 Registered Commands)

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release -p voxlet-cli
./target/release/voxlet --help
```

Check and benchmark existing official examples:
```bash
./target/release/voxlet check examples/packs/deepseek-whale/pack.json
./target/release/voxlet check examples/scenes/deepseek-whale-stage/scene.json
./target/release/voxlet build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 180 --width 1920 --height 1080 --upscale 2
./target/release/voxlet batch examples/factory/.cache/manifest.json --out examples/factory/out --render-qa --qa-size 480 --bench-frames 60 --upscale 1
```

See [`references/cli-reference.md`](./references/cli-reference.md) for every subcommand and flag.

## 2. Launch & Deploy VOXLET STUDIO (`apps/studio`)

```bash
# Compiles official .vxc bundles into apps/studio/public/, copies WASM glue if present, and starts Vite
pnpm run playground

# Or compile bundles only (CI / headless check)
bash apps/studio/scripts/prepare-playground.sh --build-only

# Build with VITE_BASE_PATH=/voxlet/ and publish trimmed dist/ to origin/gh-pages
pnpm run deploy:pages
```

If `/voxlet-wasm/voxlet_ffi.js` is not built or the browser lacks WebGPU, the Studio automatically falls back to **Metal Ref** mode using rendered reference images while still letting you browse materials, clips, and day/night lighting. To enable live in-browser WebGPU rendering, install `wasm-bindgen-cli` and run `pnpm run build:wasm`.

## 3. Embed in React Native / Web / Native Apps (Pure-npm, Zero Secondary Download)

- **React Native / Expo**: `pnpm add @voxlet/react-native` (bundles offline `@voxlet/native-ios` and `@voxlet/native-android` via `optionalDependencies`) → `<VoxletView bundleUri="..." packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'coding' }} />`.
- **Web (WASM + WebGPU)**: `pnpm add @voxlet/web` (bundled `voxlet_ffi_bg.wasm`, zero config) → `<VoxletStage bundleUrl="/deepseek-whale-stage.vxc" pixelUpscale={2} defaultDragMode="pan" />`.
- **CLI (no Rust needed)**: `npx @voxlet/cli --help` (dispatches to `@voxlet/cli-{darwin-arm64,darwin-x64,linux-x64,win32-x64}`).

See [`references/host-integration.md`](./references/host-integration.md) for all 16 `VoxletHostPacket` commands, `VoxletEngineEvent` schemas, `VoxletLimits`, and `cargo xtask package-{ios,android,web,cli,npm}` commands.

## 4. Verification Commands

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm run check   # clippy -D warnings + cargo test --workspace + pnpm run build:ts
```

## Reference Files

- [`references/cli-reference.md`](./references/cli-reference.md) — Complete flag reference for all 9 `voxlet` CLI subcommands
- [`references/host-integration.md`](./references/host-integration.md) — React Native, Web, iOS, Android, all 16 `HostPacket` commands, and `VoxletLimits` integration guide
