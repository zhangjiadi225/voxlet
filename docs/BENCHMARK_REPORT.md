# Voxlet Official Performance & Core Capability Benchmark Report

**English** · **[简体中文](./BENCHMARK_REPORT.zh-CN.md)** · **[Back to README](../README.md)**

> **Executive Summary**: Measured on Apple Silicon (`Apple M4`, `macOS 26.6.2`, `rustc 1.100.1 --release`, native Metal backend, strict synchronous `wgpu::Maintain::Wait` every frame):
> - **DeepSeek Whale-Girl True-Color 16-Frame RGBA8 Sprite** (`deepseek-whale-stage.vxc`, native `upscale = 1`): **`611 FPS`** (`1.637 ms`/frame, **`0.002 ms`** CPU);
> - **`128³` 2-Level Sparse Micro-Voxel Surface Shell (`66,156` RGB8 surface voxels + smooth octahedral normals + empty-space-skipping 3D-DDA)**: **`318 FPS`** (`3.145 ms`/frame, baked in `45.8 ms`);
> - **Qingming Rainbow Bridge (68 actors, 1080p)**: **`292 FPS`** (`+26%` over previous `231 FPS`);
> - **Qingming Full-Scroll Census Scale (820 actors, `7,214` OBB bricks, 1080p)**: **`110 FPS`** (`+19%` over previous `92 FPS`).

---

## 1. End-to-End Synchronous Benchmark Table (Apple M4 Metal)

| Workload | Output Res (`upscale`) | Scene Complexity | CPU Sim (`p50` / `p95`) | Total Sync Frame (`p50` / `p95`) | Sustained FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`deepseek-whale-stage.vxc`** | `520×520` (`1×`) | 1 actor · 16-frame `121×160` RGBA8 | `0.002 ms` / `0.003 ms` | **`1.637 ms`** / `1.685 ms` | **611 FPS** |
| **`test_planet.vxc` (`bake-mesh`)** | `520×520` (`1×`) | `128³` sparse shell · `66,156` surface voxels (`27.5%` blocks) | `0.001 ms` / `0.008 ms` | **`3.145 ms`** / `4.797 ms` | **318 FPS** |
| **`qingming.vxc` (Default)** | `1920×1080` (`2×`) | 68 actors · 66 chunks · 607 OBB bricks · 30 cards | `0.173 ms` / `0.240 ms` | **`3.423 ms`** / `5.098 ms` | **292 FPS** |
| **`qingming.vxc` (Census Scale)** | `1920×1080` (`2×`) | 820 actors · 66 chunks · 7,214 OBB bricks · 30 cards | `1.181 ms` / `2.029 ms` | **`9.074 ms`** / `10.844 ms` | **110 FPS** |

---

## 2. Dissection & Baking Tool Throughput

| Tool / Bundle | Workload | Elapsed Time | Output Size (LZ4 + FNV64) |
| :--- | :--- | :---: | :---: |
| **`voxlet dissect-sprite` (`deepseek_whale`)** | `1024×1024` 4×4 chroma-key sheet → BFS keying + 2px defringe + baseline alignment + 16 RGBA8 PNGs + 4 clips | **`29.4 ms`** | `deepseek-whale.vxpack` **`531.0 KB`** |
| **`voxlet bake-mesh` (`test_planet.obj`)** | Textured curved `.obj` → `128³` 2-level `8³` sparse surface shell + octahedral smooth normals | **`45.8 ms`** | `66,156` active voxels (`1,128 / 4,096` macro blocks) |
| **`voxlet build` (`qingming.vxc` v2)** | `song-bianjing` + `qingming-rainbow-bridge` → `76` chunks + `56` cards + `68` actors + cues | **`10.9 ms`** | **`63.3 KB`** |

---

## 3. Reproduce Locally

```bash
cargo build --release -p voxlet-cli
./target/release/voxlet bench target/deepseek-whale-stage.vxc --actors 1 --frames 200 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qa-sphere/test_planet.vxc --actors 1 --frames 150 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
```
