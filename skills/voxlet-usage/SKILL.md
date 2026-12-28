---
name: voxlet-usage
description: Use, run, integrate, and package the Voxlet cross-platform Rust + wgpu pixel/voxel engine — CLI and entity authoring, native MCP tools, schema resources and prompts, interactive VOXLET STUDIO Playground, GitHub Pages deploy, React Native (VoxletView), WebGPU (VoxletStage), HostPacket/MediaPacket control, and iOS/Android/Web builds.
---

# Voxlet Usage Guide (使用指南)

Use this skill when running the `voxlet` CLI, launching or deploying **VOXLET STUDIO**, integrating Voxlet into React Native / Web / iOS / Android apps, sending `HostPacket` / `MediaPacket` commands, or packaging cross-platform artifacts.

> To **produce** 2D sprites, 2.5D cutouts, 3D baked PBR/Surfel meshes, Asset Packs, or choreographed worlds, use [`skills/voxlet-craft/SKILL.md`](../voxlet-craft/SKILL.md) instead.

## Quick Architecture Overview

For timed scenes see [motion and transport](../../docs/MOTION.md) and [staging](../../docs/STAGING.md). Use [motion links](../../docs/MOTION_LINKS.md) for parts in one rig and `cast.environment.interactions` for independent actors. For [semantic import and inpainting](../../docs/MODEL_PLANES.md), inspect `voxlet schema planes --example`. Use `--parts` with reviewed layers or `--provider` for automatic segmentation. Use a trusted `--inpaint` adapter and confirm the target masks before sending any artwork.

For editable worlds, read [the command workflow](../../docs/PARTICLE_WORLDS.md) before using `split`, `preview_cpu`, `budget` or `world_trial`. Use the library root for edits and the scene directory for `world_history`. Load a scene directory with `voxlet_load_scene` and pass its prior `base_scene_id` on refresh. Source v5, Studio v3, VXC v6 and VXPACK v6 are required.

For [named sites](../../docs/PARTICLE_WORLDS.md#find-and-reserve-a-site), use `world_sites` for a saved pose or `voxlet_observe_sites` for the current mounted simulation. Keep the publication token for world edits and the live cursor for control packets. For a [renderer-free handoff](../../docs/SPRITE_PLAN.md#share-selected-drawings), use a local sheet with `voxlet_entity_edit` and `mode:"drawing"`.

For [live edits](../../docs/LIVE_WORLD_EDITS.md) use `voxlet_world_edit` in native MCP. Read the generation, group related actor changes and ordered paint strokes in one edit, then poll and apply the job. Undo restores that whole step. Stage reviewed changes and follow the returned `kind`. Address each required review before accepting a [mixed transaction](../../docs/LIVE_WORLD_EDITS.md#publish-and-restore-a-group). Reload the accepted publication and read its current asset paths.

Voxlet combines **5 rendering primitives** inside an independently addressable **`.vxc` v6** chunked container (pure LZ4 + per-chunk FNV64 checksums, gates v6 capabilities for rig/view drivers, sparse surfel morphs, discrete appearance and live layers):
1. **Static Macro World (`32³` sparse chunks)**: Greedy-meshed voxel terrain & architecture.
2. **Dynamic Articulated Bricks (OBB / `SparseSurfaceVolume`)**: Rigid skeletal parts OR modeling-grade `8×8×8` sparse surface shells (`up to 384³`) with 512-bit occupancy bitmask VRAM compression, RGB8 + octahedral smooth normals + studio PBR (`MaterialKind::SparsePbrSurface = 8`).
3. **3D Hollow Surface Particle Shells (`SurfelAsset`)**: 4-bone GPU-skinned surfels with Compute pre-transform + `draw_indirect`, progressive LOD tiers, and 2-Pass EWA splatting.
4. **2.5D / 2D Pixel Cards (`PixelCardAsset`)**: 256-color Indexed-Delta (with 24-frame motion-compensated GOPs & 8-slot LRU GPU page window), lossless RGBA8, or material-palette animated sprites with `yaw/pitch/roll` articulation.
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

### Install the CLI, skills and MCP server

Run `npx -y @voxlet/cli setup` for detected Codex, Claude Code and Cursor clients. For one client append `--agent codex`, `--agent claude-code` or `--agent cursor`. The installer registers a persistent global launcher. Do not add a second MCP entry. For releases before setup was introduced, use manual configuration.

### Manual MCP Server Configuration (`.mcp.json`)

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

Discover available operations with `tools/list`, `resources/list` and `prompts/list`. For [v5 entity authoring](../../docs/AUTHORING.md), use the local build's `voxlet mcp`, the `author-entity` prompt, `voxlet_entity_query` and `voxlet_entity_edit`. The tools share request bodies with `entity query` and `entity edit`. Check the running server's capabilities before using new fields.

Read [per-target receipts](../../docs/AUTHORING.md#check-a-live-instruction) before retrying. Use `{"observe":["mira"]}` with `voxlet_send_packet` for a read-only sample. Omit timestamps in `voxlet_render_view` for the current pose. For [one pending instance](../../docs/AUTHORING.md#preview-a-change-on-one-actor), pass the library as `path` and put `preview` inside the scene request. Entity queries use a top-level `draft` instead. Check omitted frames with [image_index](../../docs/AUTHORING.md#retrieve-matching-frames).

For [an editable handoff](../../docs/AUTHORING.md#hand-off-editable-work), retain the complete project, pinned sources and image proofs. For `voxlet_craft_pixel`, supply `out_recipe_path` alongside the playable output. A new session can pass only `read_recipe_path` to get the source without replacing the active scene.

For a mesh, [inspect editability](references/cli-reference.md#6-voxlet-bake-mesh) with `voxlet_convert_asset` and `inspect_editable:true` before making a playback copy. A successful probe creates no project. Request `editable_out` when converting and check the returned directory and revision.

For [particle imports](../../docs/AUTHORING.md#split-one-editable-target), use `voxlet_entity_edit` mode `split` in a fresh project with aligned back-to-front RGBA layers or a still with a mask or seed. Portable `authorEntity` takes `op: "split"` with `size` and inline RGBA hex and returns a candidate. Imported `dots` and generated particles share trial op `split` with a named part, patch and a picked `seed` or exact `ids`. Inspect the draft before accepting.

Embedded apps use `voxlet_author_entity` or `authorEntity` from a compiler-enabled build (`web-compiler` or `native-compiler`). These operations return files and evidence. The host saves revisions and manages approval. Playback-only builds can remain lean.

Use [official examples](../../examples/) for a portable first run. The following optional commands require the separate non-commercial showcase and its local benchmark inputs.
```bash
./target/release/voxlet check showcase/packs/deepseek-whale/pack.json
./target/release/voxlet check showcase/scenes/deepseek-whale-stage/scene.json
./target/release/voxlet build showcase/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
./target/release/voxlet inspect target/qingming.vxc --json
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 180 --width 1920 --height 1080 --upscale 2
./target/release/voxlet batch showcase/factory/.cache/manifest.json --out showcase/factory/out --render-qa --qa-size 480 --bench-frames 60 --upscale 1
```

See [`references/cli-reference.md`](./references/cli-reference.md) for all subcommands and flags.

## 2. Run the Studio engine playground

For a local development build, follow the [playground guide](../../docs/studio/README.md). The packaging and publishing operations below are separate from local preview.

```bash
# Build Studio WASM (includes Pixel Lab in-browser compiler via --with-compiler)
pnpm --filter @voxlet/studio run build:wasm

# Prepare the local playground bundles and start Vite
pnpm --filter @voxlet/studio run playground

# Or compile bundles only (CI / headless check)
pnpm --filter @voxlet/studio run prepare:assets

# Build with VITE_BASE_PATH=/voxlet/ and publish trimmed dist/ to origin/gh-pages
pnpm --filter @voxlet/studio run deploy:pages
```

> **Slim vs Studio WASM**: `pnpm run build:wasm` builds the slim render-only `@voxlet/web` WASM into `packages/web/wasm/`. `pnpm --filter @voxlet/studio run build:wasm` invokes `cargo xtask package-web --with-compiler --out-dir apps/studio/wasm` for Studio's in-browser Pixel Lab conversion without coupling `xtask` or `@voxlet/web` (`deploy-pages.sh` verifies those compiler exports are present). If WASM is absent or the browser lacks WebGPU, Studio falls back to **Metal Ref** mode.

## 3. Embed in React Native / Web / Native Apps

- **React Native / Expo**: `pnpm add @voxlet/react-native` (downloads the pinned platform library at build time) → `<VoxletView bundleUri="..." reloadKey={version} pixelUpscale={2} packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'coding' }} transparent fallback={<Image source={{ uri: posterUri }} />} />` PLUS environment-independent pure-Rust on-device generation APIs (`craftPixelToVxc`, `convertImageToVxc`, `convertMeshToVxc`, `inspectVxcBundle`, `validateVxcBundle`, `isVoxletNativeAvailable`) with optional CPU transparent `poster.png` export for zero-VRAM list avatars.
- **Web (WASM + WebGPU)**: `pnpm add @voxlet/web` (bundled slim render-only `voxlet_ffi_bg.wasm`, zero config) → `<VoxletStage bundleUrl="/scene.vxc" packet={{ cmd: 'playActorClip', actor_id: 'voxbot_hero', clip_id: 'idle' }} pixelUpscale={2} transparent fallback={<img src="/poster.png" />} />` (supports declarative `packet`/`packets`, imperative `ref.sendPacket`/`sendPackets` with automatic pre-ready queuing, and automatic HTML Unicode/CJK speech bubbles).
- **CLI (no Rust needed)**: `npx @voxlet/cli --help` (caches one matching platform binary on first use).

See [`references/host-integration.md`](./references/host-integration.md) for `VoxletHostPacket` commands including `setBonePreview` for temporary joint rotation, native `VoxletMediaPacket` commands, `VoxletEngineEvent` schemas, `VoxletLimits`, and `cargo xtask package-{ios,android,web,cli,npm}` commands.

### Real-time actors and scoped control

For a live session follow the [agent runtime guide](../../docs/AGENT_RUNTIME.md). Query `actorControl` on the mounted renderer. Use `observeActors({ near: { actorId, radius, limit } })` or the CLI tool `voxlet_observe_actors` for live positions before requesting full pose samples. Use `beginVoxletTurn` for simultaneous decisions and expose only each assigned seat's tools. Echo both `cursor` and `seatToken`. Re-observe stale decisions. The host controls membership, the clock and external game rules. Read [action timing](../../docs/ANIMATION.md) and [native effects](../../docs/EFFECTS.md) before attaching a visual to an animation marker. The CLI MCP session and mounted browser have independent scene state.

For [performance readings](../../docs/AGENT_RUNTIME.md#inspect-performance) use `stage.current?.getPerformance()` in the web host. In native MCP, render the current view and call `voxlet_performance` with `{}`. Compare the same viewport, camera and pose. Report synchronous readback time separately from browser frame intervals.

## 4. Verification Commands

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm run check   # clippy -D warnings + cargo test --workspace + pnpm run build:ts
```

## Reference Files

- [`references/cli-reference.md`](./references/cli-reference.md) — Complete flag reference for all 18 `voxlet` CLI subcommands (`schema`, `--out-vxc`, `--json`, `inspect --summary`)
- [`references/host-integration.md`](./references/host-integration.md) — React Native, Web, iOS, Android, `HostPacket`/`MediaPacket` commands, and `VoxletLimits` integration guide
