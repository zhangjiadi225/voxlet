# Voxlet — Agent Guide & Repository Map

Voxlet is a **domain-agnostic Rust + `wgpu` hybrid pixel engine** supporting lossless RGBA8 2D/2.5D animated sprites, modeling-grade 3D `8×8×8` sparse micro-voxel outer surfaces (`SparseSurfaceVolume` with studio PBR + GGX + clearcoat + ACES), and greedy-meshed `32³` macro voxel worlds with choreography.

## Directory Map

| Path | Responsibility |
| :--- | :--- |
| `crates/voxlet-format/` | Schema v2–v5 `.vxc` / `.vxpack` binary codec (addressable chunked v5 container with 24-frame motion-compensated card GOPs, progressive Surfel LOD tiers, adaptive skinning, 48-bit Smallest-Three rig tracks, LZ4 + FNV64 + 256c Indexed-Delta), `VoxletLimits`, `SparseSurfaceVolume`, `SurfelAsset`, `PixelCardAsset`, `RigTemplate`, and native media/entity catalog (`media/*`) |
| `crates/voxlet-authoring/` | Portable v2 entity queries, isolated playback, guarded edits, scene composition and probes, plus a native versioned project repository. See [the workflow](./docs/AUTHORING.md). |
| `crates/voxlet-sim/` | Pure-CPU simulation, skeletal IK, `yaw/pitch/roll` card orientation, spline patrol, `director_cues`, `HostPacket` (with TS protocol contract test) |
| `crates/voxlet-gpu/` | `wgpu` renderer + WGSL shaders (`brick_dda.wgsl`, `card.wgsl`, `surfel*.wgsl`, `particle_emitter.wgsl`, `composite.wgsl`), 2-Pass EWA surfel splatting, Compute pre-transform + `draw_indirect`, 8-slot LRU paged card window, opt-in GPU Compute Ping-Pong persistent particle emitter, native-resolution media splat fast path, 3-slot `AsyncReadbackRing`, planar water reflection, AAA PBR studio shader |
| `crates/voxlet-compiler/` | Zero-token-waste asset compiler with unified **`pipelines::PIPELINE_REGISTRY`**: `pipelines/sprite/` (`chroma`, `manifest`, `pack_writer`, `dissect`, `layers`), `pipelines/mesh/` (`obj`, `glb`, `voxelize`, `showroom`), CSG builder, `.vox`/PNG codec, validator |
| `crates/voxlet-ffi/` | Cross-platform bindings split into `runtime/` (`engine`, `particles`) and `targets/` (`c_abi`, `android_jni`, `wasm`) |
| `crates/voxlet-cli/` | `voxlet` CLI driven by unified **`commands::COMMANDS` registry** (auto-generated grouped `--help` & per-command `--help`): `craft-pixel`, `entity`, `dissect-sprite`, `dissect-video`, `dissect-layers`, `bake-mesh`, `pack-build`, `build`, `video`, `image`, `schema`, `check`, `inspect`, `mcp`, `render-qa`, `render-video`, `bench`, `batch` |
| `packages/protocol/` | Single-source TypeScript types for `VoxletHostPacket` / `VoxletEngineEvent` |
| `packages/web/` | `<VoxletStage />` React + bundled WASM + WebGPU component (zero-config, no secondary download) |
| `packages/react-native/` | `<VoxletView />` Expo/Fabric native bridge (`CAMetalLayer` iOS, `TextureView` Android) with optional offline npm native packages |
| `packages/native/{ios,android}/` | Prebuilt npm binary packages (`@voxlet/native-ios`, `@voxlet/native-android`) consumed offline by `@voxlet/react-native` |
| `packages/cli/`, `packages/cli-platforms/*` | `@voxlet/cli` JS launcher + per-OS/arch prebuilt binary packages (`darwin-arm64`, `darwin-x64`, `linux-x64`, `win32-x64`) |
| `native/ios/`, `native/android/` | Native Swift (`VoxletKit.xcframework`) and Kotlin/JNI (`voxlet.aar`) wrappers |
| `apps/studio/` | **VOXLET STUDIO** NLE WebGPU workstation (`src/{shared,registries,features/{header,materials,viewport,inspector,timeline}}/`, `scripts/{prepare-playground,deploy-pages}.sh`) |
| `examples/packs/` | Official MIT Asset Packs (`shanhai-dex`, `voxbot-*`) and non-commercial demo packs (`song-bianjing`, `deepseek-whale`) |
| `examples/scenes/` | Runnable scenes (`qingming-rainbow-bridge`, `deepseek-whale-stage`, `waterside-tavern`, `voxbot-*`) |
| `examples/factory/` | Multi-core 10-asset factory benchmark (`run-factory-bench.sh` + `NOTICE.md`) |
| `skills/` | Agent skills: **`voxlet-usage`** (engine/CLI/host guide) & **`voxlet-craft`** (asset/world production guide) |
| `docs/` | Project vision (`VISION*.md`), benchmarks (`BENCHMARK_REPORT*.md`), and verified Metal GPU renders (`docs/media/`) |
| `xtask/` | Cross-platform packager (`cargo xtask package-{ios,android,web,cli,npm}`, `sync-licenses`) |
| `scripts/npm-publish.mjs` | Ordered npm tarball pack verifier (`--dry-run`) and publisher (`pnpm run pack:npm` / `publish:npm`) |
| `.github/workflows/` | Automated CI (`ci.yml`) and multi-OS npm release matrix (`npm-release.yml`) |

## Core Invariants

1. **Engine stays domain-agnostic**: Never hardcode character palettes, scenes, or theme rigs into `crates/*`.
2. **Directory-first & local closure**: Avoid dumping unrelated logic into flat god files. Keep code serving a feature or pipeline closed inside its own directory and export through a single `mod.rs` / `index.ts` facade.
3. **Unified registries**: Register CLI subcommands in `crates/voxlet-cli/src/commands/mod.rs` (`COMMANDS`), factory pipelines in `crates/voxlet-compiler/src/pipelines/mod.rs` (`PIPELINE_REGISTRY`), and Studio assets/tabs/presets in `apps/studio/src/registries/`.
4. **Right tool for the art complexity (L0 vs L1–L3)**: Never fabricate complex organic portraits/illustrations with procedural math ellipsoid loops — feed real artwork or 3D meshes through `voxlet dissect-sprite`, `voxlet dissect-layers`, or `voxlet bake-mesh`. For simple 8×8–48×48 retro sprites, Socket accessories, icons, VFX sparks, and simple voxel props, use zero-image L0 `voxlet craft-pixel` (`voxlet_craft_pixel` MCP) or CSG ops.
5. **Mandatory QA gate**: Never ship an Asset Pack or scene until `voxlet check` exits 0 AND you have visually inspected GPU-rendered outputs from `voxlet render-qa`.
6. **MIT Engine & Non-Commercial Third-Party Assets**: Engine code (`crates/*`, `packages/*`, `native/*`, `apps/*`, `xtask/*`) and official packs (`examples/packs/shanhai-dex`, `examples/packs/voxbot-*`) are licensed under **MIT** (see [`LICENSE`](./LICENSE)). **Third-party/community visual assets, packs, scenes, and demo renders** (`examples/packs/deepseek-whale`, `examples/factory/*`, `docs/media/deepseek-whale-*`) remain **strictly NON-COMMERCIAL** (see per-directory `NOTICE.md`).
7. **AI-native progressive complexity & runtime focus**: Follow [`docs/VISION.md`](./docs/VISION.md) — keep L0 zero-image pixel grids and L1 simple 2D pixel animation frictionless, never embed heavy diffusion models or Python/CUDA dependencies into core Rust crates, and prioritize cross-platform deterministic rendering, asset reuse, and AI QA feedback.

## Which Skill to Load

| Task | Load Skill |
| :--- | :--- |
| Integrate `<VoxletView />` / `<VoxletStage />`, send `HostPacket`, run all 18 CLI commands, connect MCP, launch/deploy Studio, package iOS/Android/Web | [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) |
| Author editable 2D pixel parts and 3D particle surfaces, create/dissect 2D sprites, 2.5D layered cutouts, 3D sparse PBR surface meshes (`.glb`/`.vrm`/`.obj`), Asset Packs, or choreographed worlds + run visual QA | [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) |

## Verification Baseline

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm run check        # runs clippy -D warnings, cargo test --workspace, and pnpm run build:ts
pnpm run package:npm  # builds host-available WASM, CLI, iOS, Android npm artifacts + syncs licenses
pnpm run pack:npm     # dry-run packs and verifies every .tgz contains LICENSE and binaries
```
