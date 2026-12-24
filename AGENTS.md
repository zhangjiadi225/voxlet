# Voxlet — Agent Guide & Repository Map

Voxlet is a **domain-agnostic Rust + `wgpu` hybrid pixel engine** supporting lossless RGBA8 2D/2.5D animated sprites, modeling-grade 3D `8×8×8` sparse micro-voxel outer surfaces (`SparseSurfaceVolume`), and greedy-meshed `32³` macro voxel worlds with choreography.

## Directory Map

| Path | Responsibility |
| :--- | :--- |
| `crates/voxlet-format/` | Schema v2 `.vxc` / `.vxpack` binary codec (LZ4 + FNV64), `VoxletLimits`, `SparseSurfaceVolume`, `PixelCardAsset`, `RigTemplate` |
| `crates/voxlet-sim/` | Pure-CPU simulation, skeletal IK, `yaw/pitch/roll` card orientation, spline patrol, `director_cues`, `HostPacket` parser |
| `crates/voxlet-gpu/` | `wgpu` renderer + WGSL shaders (`brick_dda.wgsl`, `card.wgsl`, `composite.wgsl`), instanced batching, planar water reflection |
| `crates/voxlet-compiler/` | Zero-token-waste asset tools (`sprite_dissector.rs`, `mesh_baker.rs`), CSG builder, `.vox`/PNG codec, structural validator |
| `crates/voxlet-ffi/` | C-ABI (`cdylib`/`staticlib`) for iOS/Android & `wasm-bindgen` entrypoint for WebGPU |
| `crates/voxlet-cli/` | `voxlet` CLI (`dissect-sprite`, `dissect-layers`, `bake-mesh`, `batch`, `pack-build`, `build`, `check`, `render-qa`, `bench`) |
| `packages/protocol/` | Single-source TypeScript types for `VoxletHostPacket` / `VoxletEngineEvent` |
| `packages/web/` | `<VoxletStage />` React + WASM + WebGPU component |
| `packages/react-native/` | `<VoxletView />` Expo/Fabric native bridge (`CAMetalLayer` iOS, `TextureView` Android) |
| `native/ios/`, `native/android/` | Native Swift (`VoxletKit.xcframework`) and Kotlin/JNI (`voxlet.aar`) wrappers |
| `apps/studio/` | Multi-scene interactive **Voxlet Playground** (`pnpm run playground`) with live WebGPU & GPU preview fallback |
| `examples/packs/` | Reusable Asset Packs (`song-bianjing`, `deepseek-whale`) |
| `examples/scenes/` | Runnable scenes (`qingming-rainbow-bridge`, `deepseek-whale-stage`, `waterside-tavern`) |
| `skills/` | Agent skills: **`voxlet-usage`** (engine/CLI/host guide) & **`voxlet-craft`** (asset/world production guide) |
| `docs/` | Benchmarks (`BENCHMARK_REPORT*.md`) and verified Metal GPU renders (`docs/media/`) |
| `xtask/` | Cross-platform packager (`cargo xtask package-{ios,android,web}`) |

## Core Invariants

1. **Engine stays domain-agnostic**: Never hardcode character palettes, scenes, or theme rigs into `crates/*`.
2. **Never fabricate organic art with math loops**: Use `voxlet dissect-sprite`, `voxlet dissect-layers`, or `voxlet bake-mesh` on real source artwork or 3D meshes (`.glb`/`.obj`).
3. **Mandatory QA gate**: Never ship an Asset Pack or scene until `voxlet check` exits 0 AND you have visually inspected the GPU-rendered sheets from `voxlet render-qa`.
4. **License separation**: Engine code is MIT / Apache-2.0. Check per-pack `NOTICE.md` before bundling third-party artwork (e.g. `examples/packs/deepseek-whale/` is CC BY-NC-SA 4.0 / non-commercial attribution required).

## Which Skill to Load

| Task | Load Skill |
| :--- | :--- |
| Integrate `<VoxletView />` / `<VoxletStage />`, send `HostPacket`, run CLI, launch Playground, package iOS/Android/Web | [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) |
| Create/dissect 2D sprites, 2.5D layered cutouts, 3D sparse surface meshes, Asset Packs, or choreographed worlds + run visual QA | [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) |

## Verification Baseline

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm run build:ts
```
