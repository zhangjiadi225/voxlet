# Voxlet — Agent Guide & Repository Map

Voxlet is a **domain-agnostic Rust + `wgpu` hybrid pixel engine** supporting lossless RGBA8 2D/2.5D animated sprites, modeling-grade 3D `8×8×8` sparse micro-voxel outer surfaces (`SparseSurfaceVolume` with studio PBR + GGX + clearcoat + ACES), and greedy-meshed `32³` macro voxel worlds with choreography.

## Directory Map

### Core Engine & Publishable SDKs (100% MIT, zero reverse dependency on `apps/` or `showcase/`)

| Path | Responsibility |
| :--- | :--- |
| `crates/voxlet-format/` | `.vxc` / `.vxpack` binary codec (addressable chunked container with 24-frame motion-compensated card GOPs, progressive Surfel LOD tiers, adaptive skinning, 32-bit Smallest-Three rig tracks with a full-precision escape for rigid surface attachments, LZ4 + FNV64 + 256c Indexed-Delta; capability-gated rig/view drivers, sparse surfel morph targets, discrete appearance and live layers), `VoxletLimits`, `SparseSurfaceVolume`, `SurfelAsset`, `PixelCardAsset`, `RigTemplate`, and native media/entity catalog (`media/*`) |
| `crates/voxlet-authoring/` | Pure-Rust (GPU-free) portable entity queries, isolated playback, guarded edits, multi-view calibration & proposals, scene composition, single-instance draft previews and probes, plus a native versioned project repository. See [the workflow](./docs/AUTHORING.md). |
| `crates/voxlet-sim/` | Pure-CPU simulation, skeletal IK, rig/view drivers & discrete appearance, `yaw/pitch/roll` card orientation, spline patrol, `director_cues`, native media timeline, `HostPacket` + `PacketReceipt` (with TS protocol contract test) |
| `crates/voxlet-gpu/` | `wgpu` renderer + WGSL shaders (`brick_dda.wgsl`, `card.wgsl`, `surfel*.wgsl`, `particle_emitter.wgsl`, `composite.wgsl`), 2-Pass EWA surfel splatting, Compute pre-transform + `draw_indirect`, 8-slot LRU paged card window, opt-in GPU Compute Ping-Pong persistent particle emitter, native-resolution media splat fast path, 3-slot `AsyncReadbackRing`, planar water reflection, AAA PBR studio shader |
| `crates/voxlet-compiler/` | Zero-token-waste asset compiler with unified **`pipelines::PIPELINE_REGISTRY`** (9 job kinds including `surface`, `image_hd`, `video_hd`): `pipelines/sprite/` (`chroma`, `manifest`, `pack_writer`, `dissect`, `layers`, `parts`, `regions`, `pixel_grid`, `video`), `pipelines/mesh/` (`obj`, `glb`, `voxelize`, `surfel`, `showroom`), `pipelines/surface/`, `entity/` (manifests and editable entities, independent tracks, drivers/morphs/appearance & incremental reuse), CSG builder, `.vox`/PNG codec, validator |
| `crates/voxlet-ffi/` | Cross-platform bindings split into `runtime/` (`engine`, `compiler`, `media`, `particles`, `pose`, `take`) and `targets/` (`c_abi`, `android_jni`, `wasm`), with optional `web-compiler` and `native-compiler` Cargo features |
| `crates/voxlet-cli/` | `voxlet` CLI driven by unified **`commands::COMMANDS` registry** (auto-generated grouped `--help` & per-command `--help`): `craft-pixel`, `entity`, `dissect-sprite`, `dissect-video`, `dissect-layers`, `bake-mesh`, `pack-build`, `build`, `video`, `image`, `schema`, `check`, `inspect`, `mcp`, `setup`, `update`, `uninstall`, `render-qa`, `render-video`, `bench`, `batch` |
| `packages/protocol/` | Single-source TypeScript types for `VoxletHostPacket` / `VoxletEngineEvent` / authoring sessions |
| `packages/web/` | `<VoxletStage />` React + bundled WASM + WebGPU component (zero-config, no secondary download) |
| `packages/react-native/` | `<VoxletView />` Expo/Fabric bridge with build-time native retrieval for combined and playback-only packages |
| `packages/distribution/` | Shared build-time resolver for versioned, checksum-pinned GitHub release files |
| `packages/cli/` | `@voxlet/cli` npm launcher, on-demand desktop binary, skill and MCP setup |
| `native/ios/`, `native/android/` | Native Swift (`VoxletKit.xcframework`) and Kotlin/JNI (`voxlet.aar`) wrappers |
| `examples/` | Official **MIT-only** examples, authoring fixtures, packs and scenes |
| `xtask/` | Cross-platform packager (`cargo xtask package-{ios,android,web,cli,npm}`, `sync-licenses`) |
| `scripts/` | Release asset packaging, size budgets and ordered seven-package npm verifier/publisher (`npm-publish.mjs`) and authoring capacity check drivers (`scripts/authoring/`) |
| `skills/` | Agent skills: **`voxlet-usage`** (engine/CLI/host guide) & **`voxlet-craft`** (asset/world production guide), plus [optional style directions](./skills/voxlet-craft/references/styles.md) |
| `docs/` | [Documentation map](docs/README.md), [architecture](docs/ARCHITECTURE.md), [Studio guide](docs/studio/README.md), authoring, benchmarks, verified renders and [historical records](docs/archive/README.md) |
| `.github/workflows/` | Automated CI (`ci.yml`, splitting core SDK and independent apps) and multi-OS npm release matrix (`npm-release.yml`) |

### Independent Downstream Packages (Consumer Apps & Non-Commercial Showcase)

| Path | Responsibility |
| :--- | :--- |
| `apps/studio/` | Independent **`@voxlet/studio`** WebGPU engine playground for interactive examples and inspection (`pnpm --filter @voxlet/studio run {build:wasm,playground,dev,build,deploy:pages}`) |
| `apps/desktop-pet/` | Independent **`@voxlet/desktop-pet`** Tauri v2 transparent desktop companion host (excluded from root Cargo workspace so `cargo test --workspace` stays fast) |
| `showcase/` | Strictly **NON-COMMERCIAL** third-party/community showcase package (`@voxlet/showcase`, see [`showcase/NOTICE.md`](./showcase/NOTICE.md)) with packs, scenes, authoring sources and the `factory/` multi-core benchmark |

## Core Invariants

1. **Engine stays domain-agnostic**: Never hardcode character palettes, scenes, or theme rigs into `crates/*`.
2. **Strict monorepo package boundary**: Dependency direction is strictly `apps/*` → `packages/*` → `crates/*`. Core crates, publishable SDK packages, `xtask`, and root `pnpm run check` must never depend on `apps/*` or hardcode app-specific paths.
3. **Directory-first & local closure**: Avoid dumping unrelated logic into flat god files. Keep code serving a feature or pipeline closed inside its own directory and export through a single `mod.rs` / `index.ts` facade.
4. **Unified registries**: Register CLI subcommands in `crates/voxlet-cli/src/commands/mod.rs` (`COMMANDS`), factory pipelines in `crates/voxlet-compiler/src/pipelines/mod.rs` (`PIPELINE_REGISTRY`), and Studio assets/tabs/presets in `apps/studio/src/registries/`.
5. **Right tool for the art complexity (L0 vs L1–L3)**: Never fabricate complex organic portraits/illustrations with procedural math ellipsoid loops — feed real artwork or 3D meshes through `voxlet dissect-sprite`, `voxlet dissect-layers`, or `voxlet bake-mesh`. For simple 8×8–48×48 retro sprites, Socket accessories, icons, VFX sparks, and simple voxel props, use zero-image L0 `voxlet craft-pixel` (`voxlet_craft_pixel` MCP) or CSG ops.
6. **Mandatory QA gate**: Never ship an Asset Pack or scene until `voxlet check` exits 0 AND you have visually inspected GPU-rendered outputs from `voxlet render-qa`.
7. **MIT Core & Non-Commercial Showcase Isolation**: Engine code (`crates/*`, `packages/*`, `native/*`, `apps/*`, `xtask/*`) and `examples/*` are licensed under **MIT** (see [`LICENSE`](./LICENSE)). All **third-party/community non-commercial visual assets, packs, scenes, and factory demos** live under `showcase/` (and rendered previews under `docs/media/deepseek-whale-*`, `docs/media/qingming-*`) and remain **strictly NON-COMMERCIAL** (see [`showcase/NOTICE.md`](./showcase/NOTICE.md)).
8. **AI-native progressive complexity & runtime focus**: Follow [`docs/VISION.md`](./docs/VISION.md) — keep L0 zero-image pixel grids and L1 simple 2D pixel animation frictionless, never embed heavy diffusion models or Python/CUDA dependencies into core Rust crates, and prioritize cross-platform deterministic rendering, asset reuse, and AI QA feedback.
9. **Compatibility**: Follow the [Voxlet release policy](./docs/ARCHITECTURE.md#兼容性约定). Preserve existing assets, projects and public interfaces within a major release. Keep file headers and capability checks internal to readers and writers.

## Which Skill to Load

| Task | Load Skill |
| :--- | :--- |
| Integrate `<VoxletView />` / `<VoxletStage />`, send `HostPacket`, run all CLI commands, connect MCP, launch/deploy Studio, package iOS/Android/Web | [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) |
| Author editable 2D pixel parts and 3D particle surfaces, create/dissect 2D sprites, 2.5D layered cutouts, 3D sparse PBR surface meshes (`.glb`/`.vrm`/`.obj`), Asset Packs, or choreographed worlds + run visual QA | [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) |
| Select a look when the user has no direction or specifically requests a preset | [Optional style skills](./skills/voxlet-craft/references/styles.md). Follow the user and existing artwork before considering any preset. |

For a supplied visual target, timed motion or playback review, also use [reference analysis](skills/voxlet-reference/SKILL.md), [motion design](skills/voxlet-motion/SKILL.md) or [dynamic visual QA](skills/voxlet-visual-qa/SKILL.md) as appropriate. Existing style presets remain optional when direction is open.

## Verification Baseline

```bash
export PATH="$HOME/.cargo/bin:$PATH"
pnpm run check        # core only: clippy -D warnings, cargo test --workspace, and core SDK build (`pnpm run build:ts`)
pnpm run build:apps   # independent apps build (`apps/studio` and `apps/desktop-pet`)
pnpm run package:npm  # builds host-available WASM, CLI, iOS, Android npm artifacts + syncs licenses
pnpm run pack:npm     # dry-run packs and verifies every .tgz contains LICENSE and binaries
```
