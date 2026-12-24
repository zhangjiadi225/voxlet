# Voxlet Official Performance & Footprint Evaluation Report

**English** · **[简体中文](./BENCHMARK_REPORT.zh-CN.md)** · **[Back to README](../README.md)**

> **Executive Summary**: On Apple Silicon (`Apple M4`, Metal backend, synchronous GPU fence wait `wgpu::Maintain::Wait`), Voxlet sustains **567 FPS** (`1.76 ms`/frame, `0.012 ms` CPU) for interactive 1:1 3D avatars, **231 FPS** (`4.33 ms`/frame) for the full 68-actor *Along the River During the Qingming Festival — Rainbow Bridge* scene, and **92–100 FPS at 720p–1080p** (**84 FPS at 2560×1440**) when scaled to **820 rigged 2-bone IK actors (~7,214 dynamic 3D-DDA raymarched OBB voxel volumes per frame)**—exceeding the 814 human figures painted across Zhang Zeduan's entire original Song Dynasty handscroll.

---

## 1. Testbed & Methodology

| Parameter | Configuration |
| :--- | :--- |
| **Hardware / SoC** | Apple M4 (`aarch64-apple-darwin`) |
| **Operating System** | macOS `26.6.2` |
| **Compiler & Profile** | `rustc 1.100.1` (`--release`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`) |
| **Graphics Backend** | `wgpu 24.0` Native **Metal** |
| **Timing Discipline** | Strict synchronous end-to-end frame timing: `VoxletSimulation::step(16.667)` + `VoxletGpuRenderer::render_to_view(...)` + **`device.poll(wgpu::Maintain::Wait)`** per frame after an 8-frame GPU pipeline warmup (`150–240` measured frames per point). Zero async frame-queue masking. |
| **Active Render Passes** | Pass 1A (Frustum-culled Greedy Chunk Meshes + 4-level Corner AO) → Pass 1B (Single-Draw Instanced OBB **3D-DDA Voxel Raymarcher** + dynamic self-AO + `twist_yaw` + palette remap) → Pass 1C (2.5D Wind-Field Pixel Cards) → Pass 2 (Planar Water Reflections + Foam + 4-Band Cel Multi-Lantern Lighting + 1px Outlines) → Pass 3 (Texel-Snapped Nearest Upscale). |

---

## 2. Multi-Scale Actor & 3D-DDA Raymarch Scaling (`1 → 1,600` Rigged Actors)

Workload: `examples/scenes/avatar-wukong` (`1` actor) and `examples/scenes/qingming-rainbow-bridge` scaled from `68` up to `1,600` autonomous 2-bone IK spline-patrolling actors at `1920×1080` (`upscale = 2`, `960×540` virtual pixel G-Buffer):

```mermaid
xychart-beta
    title "End-to-End Synchronous FPS vs. Rigged 2-Bone IK Actor Count (1920x1080 Metal)"
    x-axis ["1 (Avatar 240p)", "1 (1080p)", "68 (Qingming)", "250 Actors", "500 Actors", "820 (Full Scroll)", "1600 (2x Stress)"]
    y-axis "Sustained FPS (p50 Sync Wait)" 0 --> 600
    bar [567, 334, 231, 192, 128, 92, 46]
```

```mermaid
xychart-beta
    title "CPU Simulation vs. Total Sync GPU Frame Latency in Milliseconds (p50, 1920x1080)"
    x-axis ["1 Actor", "68 Actors", "250 Actors", "500 Actors", "820 Actors", "1600 Actors"]
    y-axis "Latency (ms) — Lower is Better" 0 --> 24
    line [0.014, 0.227, 0.750, 1.225, 1.945, 3.844]
    line [2.995, 4.325, 5.214, 7.805, 10.812, 21.896]
```

| Workload Tier | Output Res | Rigged IK Actors | Dynamic OBB Bricks / Frame | GPU Draw Calls (Chunks + OBB + Cards) | CPU Sim + IK (`p50` / `p95`) | Total Sim + Sync GPU (`p50` / `p95`) | Sustained FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Avatar Widget (`avatar-wukong`)** | `240×240` | **1** | 13 | `4 + 1 + 0` | `0.012 ms` / `0.030 ms` | **`1.763 ms`** / `4.345 ms` | **567 FPS** |
| **Fullscreen Avatar (`avatar-wukong`)** | `1920×1080` | **1** | 13 | `4 + 1 + 0` | `0.014 ms` / `0.060 ms` | **`2.995 ms`** / `5.716 ms` | **334 FPS** |
| **Qingming Rainbow Bridge (Default)** | `1920×1080` | **68** | 607 | `66 + 1 + 1` | `0.227 ms` / `0.839 ms` | **`4.325 ms`** / `8.232 ms` | **231 FPS** |
| **Bustling River District** | `1920×1080` | **250** | 2,294 | `66 + 1 + 1` | `0.750 ms` / `1.080 ms` | **`5.214 ms`** / `6.726 ms` | **192 FPS** |
| **Dense Festival Crowd** | `1920×1080` | **500** | 4,466 | `66 + 1 + 1` | `1.225 ms` / `2.147 ms` | **`7.805 ms`** / `11.997 ms` | **128 FPS** |
| **Full Qingming Scroll Scale (814+)** | `1920×1080` | **820** | 7,214 | `66 + 1 + 1` | `1.945 ms` / `2.622 ms` | **`10.812 ms`** / `13.683 ms` | **92 FPS** *(up to 113 FPS)* |
| **2× Full-Scroll Extreme Stress** | `1920×1080` | **1,600** | **14,044** | `66 + 1 + 1` | `3.844 ms` / `12.055 ms` | **`21.896 ms`** / `35.512 ms` | **46 FPS** |

---

## 3. Resolution & Virtual Pixel Upscale Matrix (`820` Rigged Actors / `7,214` OBB Bricks)

Because Voxlet renders geometry and lighting into a texel-snapped virtual pixel-art G-Buffer (`output_res / pixel_upscale`) before crisp nearest-neighbor integer blitting, high-DPI Retina/2K screens incur minimal fragment overhead:

| Target Display Profile | Output Resolution | `pixel_upscale` | Virtual G-Buffer Grid | CPU Sim (`p50`) | Total Sync Frame (`p50` / `p95`) | Sustained FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Mobile / Embedded Card** | `1280×720` | `2×` | `640×360` | `1.978 ms` | **`9.962 ms`** / `12.469 ms` | **100 FPS** |
| **1080p Crisp Retro Pixel** | `1920×1080` | `3×` | `640×360` | `2.248 ms` | **`10.360 ms`** / `16.672 ms` | **97 FPS** |
| **1080p Fine Handscroll** | `1920×1080` | `2×` | `960×540` | `1.945 ms` | **`10.812 ms`** / `13.683 ms` | **92 FPS** |
| **2K / QHD Desktop Studio** | `2560×1440` | `2×` | `1280×720` | `1.796 ms` | **`11.975 ms`** / `14.513 ms` | **84 FPS** |

---

## 4. Asset Compression, Compile Latency & Runtime Binary Footprint

| Artifact | Content Summary | Binary Size | Compile / Build Time |
| :--- | :--- | :---: | :---: |
| **`song-bianjing.vxpack`** | 256-slot Song silk/lantern palette + 11 `.vox` models + 2 `.png` cards + 3 IK rigs | **`4.3 KB`** (LZ4 + FNV64) | **`3.6 ms`** |
| **`iconic-avatars.vxpack`** | Pop/emissive palette + 29 detailed `.vox` avatar/prop models + 4 rigs (**12 motion clips**) | **`11.0 KB`** (LZ4 + FNV64) | **`3.7 ms`** |
| **`avatar-wukong.vxc`** | Complete standalone 1:1 3D Wukong avatar scene + all 3 switchable action states | **`11.6 KB`** (LZ4 + FNV64) | **`2.0 ms`** |
| **`waterside-tavern.vxc`** | Compact 2-story riverside tavern scene (`20` sparse chunks + `4` actors) | **`43.7 KB`** (LZ4 + FNV64) | **`2.3 ms`** |
| **`qingming.vxc`** | Full `320×160×96` Bian River city (`76` chunks + `56` placed cards + `68` actors + cues) | **`63.2 KB`** (LZ4 + FNV64) | **`11.4 ms`** |
| **`voxlet_ffi.wasm`** | Complete WebAssembly runtime (`voxlet-format` + `voxlet-sim` + `voxlet-gpu` + `wgpu`) | **`1.7 MB`** (uncompressed) | `10.7 s` (`--release`) |
| **`VoxletKit` (iOS `arm64`)** | Self-contained dynamic Metal framework (`VoxletAppView` + `wgpu` + Rust core) | **`6.7 MB`** (`arm64` slice) | `10.6 s` (`--release`) |

---

## 5. Why Voxlet Scales: Key Architectural Findings

1. **`O(1)` Dynamic Geometry Draw Calls**: Regardless of whether a scene has `1` character or `1,600` characters (`14,044` independent 3D body/prop volumes), all dynamic `VoxelBrickAsset` parts are submitted in **one single instanced OBB draw call** (`draw_indexed(0..36, 0, 0..N)`) backed by a packed `u32` voxel pool storage buffer.
2. **Back-Face Culled OBB Ray Entry (`2.6×` Raymarch Speedup)**: Culling back faces (`wgpu::Face::Back`) on the unit OBB proxy cube ensures each covered virtual pixel executes the fragment 3D-DDA raymarcher at most once instead of twice, cutting 820-actor 1080p frame time from `~23 ms` down to `~9–10 ms`.
3. **Zero-GC Linear CPU Simulation (`~2.4 µs` per Rigged IK Actor)**: Evaluating arc-length spline locomotion, multi-layer `ElevatedDeckSpan` arch elevation, quaternion `TRS` bone hierarchies, and four analytic 2-bone IK limbs per human takes just **`~2.4 microseconds` per actor** on a single CPU thread (`1.95 ms` for `820` actors)—with zero per-frame React Native / Web JS bridge serialization.
4. **Sub-12 KB Redistributable Asset Packs**: Separating `8×8×8` bitmask sparse world chunks and palette-indexed `.vox` volumes into LZ4-compressed `.vxpack` / `.vxc` containers makes rich 3D animated avatars **smaller than a single static PNG avatar icon** (`11.6 KB` vs `50–200 KB`).

---

## 6. Reproduce This Benchmark Locally

```bash
# Build release CLI & benchmark bundles
cargo build --release -p voxlet-cli
./target/release/voxlet build examples/scenes/avatar-wukong/scene.json --out target/avatar-wukong.vxc
./target/release/voxlet build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc

# Run Avatar widget & Full-Scroll crowd scaling sweeps
./target/release/voxlet bench target/avatar-wukong.vxc --actors 1 --frames 240 --width 240 --height 240 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 250 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 500 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 1600 --frames 150 --width 1920 --height 1080 --upscale 2
```
