---
name: voxlet-usage
description: Use, run, integrate, and package the Voxlet cross-platform Rust + wgpu pixel/voxel engine — CLI and entity authoring, native MCP tools, schema resources and prompts, interactive VOXLET STUDIO Playground, GitHub Pages deploy, React Native (VoxletView), WebGPU (VoxletStage), HostPacket/MediaPacket control, and iOS/Android/Web builds.
---

# Voxlet Usage Guide (使用指南)

Use this skill when running the `voxlet` CLI, launching or deploying **VOXLET STUDIO**, integrating Voxlet into React Native / Web / iOS / Android apps, sending `HostPacket` / `MediaPacket` commands, or packaging cross-platform artifacts.

> To **produce** 2D sprites, 2.5D cutouts, 3D baked PBR/Surfel meshes, Asset Packs, or choreographed worlds, use [`skills/voxlet-craft/SKILL.md`](../voxlet-craft/SKILL.md) instead.

## Quick Architecture Overview

For timed scenes see [motion and transport](../../docs/MOTION.md) and [staging](../../docs/STAGING.md). Use [motion links](../../docs/MOTION_LINKS.md) for parts in one rig and `cast.environment.interactions` for independent actors. For [semantic import and inpainting](../../docs/MODEL_PLANES.md), inspect `voxlet schema planes --example`. Use `--parts` with reviewed layers or `--provider` for automatic segmentation. Use a trusted `--inpaint` adapter and confirm the target masks before sending any artwork.

For editable worlds, read [the command workflow](../../docs/PARTICLE_WORLDS.md) before using `split`, `preview_cpu`, `budget` or `world_trial`. Use the library root for edits and the scene directory for `world_history`. Load a scene directory with `voxlet_load_scene` and pass its prior `base_scene_id` on refresh.

For [named sites](../../docs/PARTICLE_WORLDS.md#find-and-reserve-a-site), use `world_sites` for a saved pose or `voxlet_observe_sites` for the current mounted simulation. Keep the publication token for world edits and the live cursor for control packets. For a [renderer-free handoff](../../docs/SPRITE_PLAN.md#share-selected-drawings), use a local sheet with `voxlet_entity_edit` and `mode:"drawing"`.

For [live edits](../../docs/LIVE_WORLD_EDITS.md) use `voxlet_world_edit` in native MCP. Read the generation, group related actor changes and ordered paint strokes in one edit, then poll and apply the job. Undo restores that whole step. Stage reviewed changes and follow the returned `kind`. Address each required review before accepting a [mixed transaction](../../docs/LIVE_WORLD_EDITS.md#publish-and-restore-a-group). Reload the accepted publication and read its current asset paths.

Voxlet combines **5 rendering primitives** inside an independently addressable **`.vxc`** chunked container (pure LZ4 + per-chunk FNV64 checksums, checks required capabilities for rig/view drivers, sparse surfel morphs, discrete appearance and live layers):
1. **Static Macro World (`32³` sparse chunks)**: Greedy-meshed voxel terrain & architecture.
2. **Dynamic Articulated Bricks (OBB / `SparseSurfaceVolume`)**: Rigid skeletal parts OR modeling-grade `8×8×8` sparse surface shells (`up to 384³`) with 512-bit occupancy bitmask VRAM compression, RGB8 + octahedral smooth normals + studio PBR (`MaterialKind::SparsePbrSurface = 8`).
3. **3D Hollow Surface Particle Shells (`SurfelAsset`)**: 4-bone GPU-skinned surfels with Compute pre-transform + `draw_indirect`, progressive LOD tiers, and 2-Pass EWA splatting.
4. **2.5D / 2D Pixel Cards (`PixelCardAsset`)**: 256-color Indexed-Delta (with 24-frame motion-compensated GOPs & 8-slot LRU GPU page window), lossless RGBA8, or material-palette animated sprites with `yaw/pitch/roll` articulation.
5. **Choreography, Persistent Particles & Native Media**: Spline patrol actors, 7-state Pixel Agent runtime, opt-in GPU Compute Ping-Pong persistent particle emitter (`setParticleEmitter` / `spawnParticleBurst`), native-resolution `.vxasset`/`.vxvideo` Gaussian/aligned particle renderer, water reflection, and camera tours.

## 1. Run the CLI

In an app with `@voxlet/cli` installed locally, use `npx voxlet --help`. The first invocation caches a matching platform binary. For a source build, the following commands use the development profile.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build -p voxlet-cli
./target/debug/voxlet --help
./target/debug/voxlet schema --list
./target/debug/voxlet inspect examples/packs/shanhai-dex/creatures/jiuwei/scene.json --summary --json
```

### Optional global CLI, skills and MCP registration

Conversion, playback and manual MCP use work without setup. For a persistent installation, review the [configuration files and skill links](../../docs/CLI.md#npm-launcher-management) first. Use `--agent` to select one client. Omitting it targets every detected client. Avoid duplicate MCP entries.

### Manual MCP Server Configuration (`.mcp.json`)

With the CLI installed in the project, run the following configuration from the project root.

```json
{
  "mcpServers": {
    "voxlet": {
      "command": "npx",
      "args": ["--no", "voxlet", "mcp"]
    }
  }
}
```

Discover available operations with `tools/list`, `resources/list` and `prompts/list`. For [entity authoring](../../docs/AUTHORING.md), use the local build's `voxlet mcp`, the `author-entity` prompt, `voxlet_entity_query` and `voxlet_entity_edit`. The tools share request bodies with `entity query` and `entity edit`. Check the running server's capabilities before using new fields.

Read [per-target receipts](../../docs/AUTHORING.md#check-a-live-instruction) before retrying. Use `{"observe":["mira"]}` with `voxlet_send_packet` for a read-only sample. Omit timestamps in `voxlet_render_view` for the current pose. For [one pending instance](../../docs/AUTHORING.md#preview-a-change-on-one-actor), pass the library as `path` and put `preview` inside the scene request. Entity queries use a top-level `draft` instead. Check omitted frames with [image_index](../../docs/AUTHORING.md#retrieve-matching-frames).

For [an editable handoff](../../docs/AUTHORING.md#hand-off-editable-work), retain the complete project, pinned sources and image proofs. For `voxlet_craft_pixel`, supply `out_recipe_path` alongside the playable output. A new session can pass only `read_recipe_path` to get the source without replacing the active scene.

For a mesh, [inspect editability](../../docs/CLI.md#6-voxlet-bake-mesh) with `voxlet_convert_asset` and `inspect_editable:true` before making a playback copy. A successful probe creates no project. Request `editable_out` when converting and check the returned directory and revision.

For [particle imports](../../docs/AUTHORING.md#split-one-editable-target), use `voxlet_entity_edit` mode `split` in a fresh project with aligned back-to-front RGBA layers or a still with a mask or seed. Portable `authorEntity` takes `op: "split"` with `size` and inline RGBA hex and returns a candidate. Imported `dots` and generated particles share trial op `split` with a named part, patch and a picked `seed` or exact `ids`. Inspect the draft before accepting.

Embedded apps use `voxlet_author_entity` or `authorEntity` from a compiler-enabled build (`web-compiler` or `native-compiler`). These operations return files and evidence. The host saves revisions and manages approval. Playback-only builds can remain lean.

Use the [MIT examples](../../examples/) for [offscreen benchmarks](../../docs/BENCHMARK_REPORT.md). The [non-commercial showcase](../../showcase/NOTICE.md) requires separately prepared inputs.

```bash
./target/debug/voxlet check examples/packs/shanhai-dex/creatures/jiuwei/scene.json
./target/debug/voxlet bench examples/packs/shanhai-dex/creatures/jiuwei/scene.json --actors 1 --frames 150 --width 520 --height 520 --upscale 1 --json
```

See [CLI reference](../../docs/CLI.md) for all subcommands and flags.

## 2. Run the Playground and Studio editor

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

> **Slim vs Studio WASM**: `pnpm run build:wasm` builds the slim render-only `@voxlet/web` WASM into `packages/web/wasm/`. `pnpm --filter @voxlet/studio run build:wasm` invokes `cargo xtask package-web --with-compiler --out-dir apps/studio/wasm` for Studio's in-browser Pixel Lab conversion without coupling `xtask` or `@voxlet/web` (`deploy-pages.sh` verifies those compiler exports are present). If WASM is absent or the browser lacks WebGPU, Studio falls back to a preview when available.

## 3. Embed in React Native / Web / Native Apps

- **React Native / Expo**: `pnpm add @voxlet/react-native` (downloads the pinned platform library at build time) → `<VoxletView bundleUri="..." reloadKey={version} pixelUpscale={2} packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'coding' }} transparent />` PLUS on-device generation APIs (`craftPixelToVxc`, `convertImageToVxc`, `convertMeshToVxc`, `inspectVxcBundle`, `validateVxcBundle`, `isVoxletNativeAvailable`) with optional CPU transparent `poster.png` export for list items that do not need a live renderer.
- **Web (WASM + WebGPU)**: `pnpm add @voxlet/web` (includes `voxlet_ffi_bg.wasm` for playback) → `<VoxletStage bundleUrl="/scene.vxc" packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'idle' }} pixelUpscale={2} transparent />` (supports declarative `packet`/`packets`, imperative `ref.sendPacket`/`sendPackets` with automatic pre-ready queuing, and automatic HTML Unicode/CJK speech bubbles).
- **CLI (no Rust needed)**: `npx @voxlet/cli --help` (caches one matching platform binary on first use).

See [Host integration](../../docs/INTEGRATION.md) for `VoxletHostPacket` commands including `setBonePreview` for temporary joint rotation, native `VoxletMediaPacket` commands, `VoxletEngineEvent` schemas, `VoxletLimits`, and `cargo xtask package-{ios,android,web,cli,npm}` commands.

### Native effects and editable particles

Read [effect tracks](../../docs/EFFECTS.md) for actor presets, model and joint attachments, force fields, light samples and weather. Use `voxlet schema effects --schema` or `voxlet://schemas/effects` to discover the JSON shape. Run `voxlet effects fx.json --scene scene.vxc --json` or call `voxlet_effects` against the intended cast before replay. Use `render-video --effects` for clips and `render-video --performance` for exact recorded control frames. For single grid edits inspect the particle first, guard its expected value and write a fresh scene with `build --grid-edits`. Keep source images and exported previews out of the shipped scene.

### Real-time actors and scoped control

For a live session follow the [agent runtime guide](../../docs/AGENT_RUNTIME.md). Query `actorControl` on the mounted renderer. Use `observeActors({ near: { actorId, radius, limit } })` or the CLI tool `voxlet_observe_actors` for live positions before requesting full pose samples. Use `beginVoxletTurn` for simultaneous decisions and expose only each assigned seat's tools. Echo both `cursor` and `seatToken`. Re-observe stale decisions. The host controls membership, the clock and external game rules. Read [action timing](../../docs/ANIMATION.md) and [native effects](../../docs/EFFECTS.md) before attaching a visual to an animation marker. The CLI MCP session and mounted browser have independent scene state.

For [performance readings](../../docs/AGENT_RUNTIME.md#inspect-performance) use `stage.current?.getPerformance()` in the web host. In native MCP, render the current view and call `voxlet_performance` with `{}`. Compare the same viewport, camera and pose. Report synchronous readback time separately from browser frame intervals.

## 4. Verification Commands

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm run check   # clippy -D warnings + cargo test --workspace + pnpm run build:ts
```

## Reference Files

- [CLI reference](../../docs/CLI.md) — Command examples, output options and launcher management. Use `voxlet <command> --help` for the installed version.
- [Host integration](../../docs/INTEGRATION.md) — React Native, Web, iOS, Android, `HostPacket`/`MediaPacket` commands, and `VoxletLimits` integration guide
