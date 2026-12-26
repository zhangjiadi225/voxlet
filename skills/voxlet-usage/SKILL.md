---
name: voxlet-usage
description: Use, run, integrate, and package the Voxlet cross-platform Rust + wgpu pixel/voxel engine — CLI and entity authoring, native MCP tools, schema resources and prompts, interactive VOXLET STUDIO Playground, GitHub Pages deploy, React Native (<VoxletView />), WebGPU (<VoxletStage />), HostPacket/MediaPacket control, and iOS/Android/Web builds.
---

# Voxlet Usage Guide (使用指南)

Use this skill when running the `voxlet` CLI, launching or deploying **VOXLET STUDIO**, integrating Voxlet into React Native / Web / iOS / Android apps, sending `HostPacket` / `MediaPacket` commands, or packaging cross-platform artifacts.

> To **produce** 2D sprites, 2.5D cutouts, 3D baked PBR/Surfel meshes, Asset Packs, or choreographed worlds, use [`skills/voxlet-craft/SKILL.md`](../voxlet-craft/SKILL.md) instead.

## Quick Architecture Overview

Voxlet combines **5 rendering primitives** inside an independently addressable **`.vxc` v5** chunked container (pure LZ4 + per-chunk FNV64 checksums, 100% backward-compatible with v2/v3/v4):
1. **Static Macro World (`32³` sparse chunks)**: Greedy-meshed voxel terrain & architecture.
2. **Dynamic Articulated Bricks (OBB / `SparseSurfaceVolume`)**: Rigid skeletal parts OR modeling-grade `8×8×8` sparse surface shells (`up to 384³`) with 512-bit occupancy bitmask VRAM compression, RGB8 + octahedral smooth normals + studio PBR (`MaterialKind::SparsePbrSurface = 8`).
3. **3D Hollow Surface Particle Shells (`SurfelAsset`)**: 4-bone GPU-skinned surfels with Compute pre-transform + `draw_indirect`, progressive LOD tiers, and 2-Pass EWA splatting.
4. **2.5D / 2D Pixel Cards (`PixelCardAsset`)**: 256-color Indexed-Delta (with 24-frame motion-compensated v5 GOPs & 8-slot LRU GPU page window), lossless RGBA8, or material-palette animated sprites with `yaw/pitch/roll` articulation.
5. **Choreography, Persistent Particles & Native Media**: Spline patrol actors, 7-state Pixel Agent runtime, opt-in GPU Compute Ping-Pong persistent particle emitter (`setParticleEmitter` / `spawnParticleBurst`), native-resolution `.vxasset`/`.vxvideo` Gaussian/aligned particle renderer, water reflection, and camera tours.

## 1. Build & Run the CLI

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release -p voxlet-cli
./target/release/voxlet --help            # grouped 4-category router
./target/release/voxlet <cmd> --help      # usage + real copy-paste examples for any command
./target/release/voxlet schema --list     # JSON Schema + minimal valid --example templates
./target/release/voxlet inspect scene.vxc --summary --json  # exact actor_id / clip_id / socket_id
```

### Plug-and-Play MCP Server Configuration (`.mcp.json`)

Connect any MCP-compatible AI coding agent (Claude Code, Cursor, Codex, Antigravity) with zero Rust install:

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

Discover available operations with `tools/list`, `resources/list` and `prompts/list`. For [v2 and v3 entity authoring](../../docs/AUTHORING.md), use the local build's `voxlet mcp`, the `author-entity` prompt, `voxlet_entity_query` and `voxlet_entity_edit`. The tools share request bodies with `entity query` and `entity edit`. Use the path visible to the server. Pass a draft ID only for a query.

For [particle imports](../../docs/AUTHORING.md#split-one-editable-target), use `voxlet_entity_edit` mode `split` in a fresh project with aligned back-to-front RGBA layers or a still with a mask or seed. Portable `authorEntity` takes `op: "split"` with `size` and inline RGBA hex and returns a candidate. Imported `dots` and generated particles share trial op `split` with a named part, patch and a picked `seed` or exact `ids`. Inspect the draft before accepting.

Embedded apps use `voxlet_author_entity` or `authorEntity` from a compiler-enabled build (`web-compiler` or `native-compiler`). These operations return files and evidence. The host saves revisions and manages approval. Playback-only builds can remain lean.

Check and benchmark existing official examples:
```bash
./target/release/voxlet check examples/packs/deepseek-whale/pack.json
./target/release/voxlet check examples/scenes/deepseek-whale-stage/scene.json
./target/release/voxlet build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
./target/release/voxlet inspect target/qingming.vxc --json
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 180 --width 1920 --height 1080 --upscale 2
./target/release/voxlet batch examples/factory/.cache/manifest.json --out examples/factory/out-par --render-qa --qa-size 480 --bench-frames 60 --upscale 1
```

See [`references/cli-reference.md`](./references/cli-reference.md) for all 18 subcommands and flags.

## 2. Launch & Deploy VOXLET STUDIO (`apps/studio`)

```bash
# Install wasm32-unknown-unknown and wasm-bindgen-cli matching Cargo.lock first.
pnpm install --frozen-lockfile

# Build workspace bindings, development CLI + compiler, prepare sources and launch Vite
pnpm run playground

# Prepare without a server or external media, then exercise Studio and its compiler.
VOXLET_SKIP_VIDEO_DOWNLOAD=1 pnpm run playground --build-only
node --test apps/studio/tests/*.test.mjs

# Build with VITE_BASE_PATH=/voxlet/ and publish trimmed dist/ to origin/gh-pages
pnpm run deploy:pages
```

Use **Create → Open** for [editable v2 and v3 sources](../../docs/AUTHORING.md#edit-in-studio). The library keeps existing playback bundles. The deployment script prepares the Studio compiler, validates the files in the shared catalog and publishes only when explicitly requested. Local video previews stay out of Pages.

> **Slim vs Studio WASM**: `pnpm run build:wasm` builds the slim render-only `@voxlet/web` WASM into `packages/web/wasm/` (~435 KiB gzip, zero compiler overhead). `pnpm run build:wasm:studio` adds `--features web-compiler` into a separate `apps/studio/wasm/` directory for Studio's Pixel Lab and editing sessions without bloating `@voxlet/web` (`deploy-pages.sh` verifies those compiler exports are present). If WASM is absent or the browser lacks WebGPU, Studio falls back to **Metal Ref** mode.

## 3. Embed in React Native / Web / Native Apps (Pure-npm, Zero Secondary Download)

- **React Native / Expo**: `pnpm add @voxlet/react-native` (bundles offline `@voxlet/native-ios` and `@voxlet/native-android` via `optionalDependencies`, Expo SDK 51–58+ pnpm strict-mode compatible) → `<VoxletView bundleUri="..." reloadKey={version} pixelUpscale={2} packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'coding' }} transparent fallback={<Image source={{ uri: posterUri }} />} />` PLUS environment-independent pure-Rust on-device generation APIs (`craftPixelToVxc`, `convertImageToVxc`, `convertMeshToVxc`, `inspectVxcBundle`, `validateVxcBundle`, `isVoxletNativeAvailable`) with optional CPU transparent `poster.png` export for zero-VRAM list avatars.
- **Web (WASM + WebGPU)**: `pnpm add @voxlet/web` (bundled slim render-only `voxlet_ffi_bg.wasm`, zero config) → `<VoxletStage bundleUrl="/scene.vxc" packet={{ cmd: 'playActorClip', actor_id: 'voxbot_hero', clip_id: 'idle' }} pixelUpscale={2} transparent fallback={<img src="/poster.png" />} />` (supports declarative `packet`/`packets`, imperative `ref.sendPacket`/`sendPackets` with automatic pre-ready queuing, and automatic HTML Unicode/CJK speech bubbles).
- **CLI (no Rust needed)**: `npx @voxlet/cli --help` (dispatches to `@voxlet/cli-{darwin-arm64,darwin-x64,linux-arm64,linux-x64,win32-x64}`).

See [`references/host-integration.md`](./references/host-integration.md) for `VoxletHostPacket` commands including `setBonePreview` for temporary joint rotation, native `VoxletMediaPacket` commands, `VoxletEngineEvent` schemas, `VoxletLimits`, and `cargo xtask package-{ios,android,web,cli,npm}` commands.

## 4. Verification Commands

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm run check   # clippy -D warnings + cargo test --workspace + pnpm run build:ts
```

## Reference Files

- [`references/cli-reference.md`](./references/cli-reference.md) — Complete flag reference for all 18 `voxlet` CLI subcommands (`schema`, `--out-vxc`, `--json`, `inspect --summary`)
- [`references/host-integration.md`](./references/host-integration.md) — React Native, Web, iOS, Android, `HostPacket`/`MediaPacket` commands, and `VoxletLimits` integration guide
