# Voxlet Official Performance & Core Capability Benchmark Report

**English** · **[简体中文](./BENCHMARK_REPORT.zh-CN.md)** · **[Back to README](../README.md)**

> **Executive Summary**: Measured on Apple Silicon (`Apple M4`, `macOS 26.6.2`, `rustc 1.100.1 --release`, native Metal backend, strict synchronous `wgpu::Maintain::Wait` every frame):
> - **DeepSeek Whale-Girl True-Color 64-Frame RGBA8 Sprite** (`deepseek-whale-stage.vxc`, native `upscale = 1`, fetched via `fetch-and-build.sh`): **`613 FPS`** (`1.631 ms`/frame p50, `1.673 ms` / `598 FPS` p95, **`0.002 ms`** CPU);
> - **`128³` 2-Level Sparse Micro-Voxel Surface Shell (`66,156` RGB8 surface voxels + smooth octahedral normals + empty-space-skipping 3D-DDA)**: **`318 FPS`** (`3.145 ms`/frame, baked in `45.8 ms`);
> - **Qingming Rainbow Bridge (68 actors, 1080p)**: **`292 FPS`** (`+26%` over previous `231 FPS`);
> - **Qingming Full-Scroll Census Scale (820 actors, `7,214` OBB bricks, 1080p)**: **`110 FPS`** (`+19%` over previous `92 FPS`).

---

## 1. End-to-End Synchronous Benchmark Table (Apple M4 Metal)

| Workload | Output Res (`upscale`) | Scene Complexity | CPU Sim (`p50` / `p95`) | Total Sync Frame (`p50` / `p95`) | Sustained FPS (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`deepseek-whale-stage.vxc`** | `520×520` (`1×`) | 1 actor · 64-frame `140×160` RGBA8 | `0.002 ms` / `0.003 ms` | **`1.631 ms`** / `1.673 ms` | **613 FPS** |
| **`test_planet.vxc` (`bake-mesh`)** | `520×520` (`1×`) | `128³` sparse shell · `66,156` surface voxels (`27.5%` blocks) | `0.001 ms` / `0.008 ms` | **`3.145 ms`** / `4.797 ms` | **318 FPS** |
| **`qingming.vxc` (Default)** | `1920×1080` (`2×`) | 68 actors · 66 chunks · 607 OBB bricks · 30 cards | `0.173 ms` / `0.240 ms` | **`3.423 ms`** / `5.098 ms` | **292 FPS** |
| **`qingming.vxc` (Census Scale)** | `1920×1080` (`2×`) | 820 actors · 66 chunks · 7,214 OBB bricks · 30 cards | `1.181 ms` / `2.029 ms` | **`9.074 ms`** / `10.844 ms` | **110 FPS** |

---

## 2. Dissection & Baking Tool Throughput

| Tool / Bundle | Workload | Elapsed Time | Output Size (LZ4 + FNV64) |
| :--- | :--- | :---: | :---: |
| **`voxlet dissect-sprite` (`aboutme-pets` 4×120 frames)** | 4 × `5120×5400` RGBA WebP sheets + JSON manifests → subsampled **64** `140×160` RGBA8 PNGs (`Union` align, premult Lanczos3) + 4 clips | **`1172.1 ms`** | `deepseek-whale-stage.vxc` **`2613.1 KB`** |
| **`voxlet dissect-sprite --from-dir` (`crosspet` 10 states)** | 10 transparent state `.webp` portraits → `173×160` RGBA8 PNGs + 11 clips (incl. `tour`) | **`134.0 ms`** | `deepseek-whale-crosspet.vxc` **`439.2 KB`** |
| **`voxlet bake-mesh` (`test_planet.obj`)** | Textured curved `.obj` → `128³` 2-level `8³` sparse surface shell + octahedral smooth normals | **`45.8 ms`** | `66,156` active voxels (`1,128 / 4,096` macro blocks) |
| **`voxlet build` (`qingming.vxc` v2)** | `song-bianjing` + `qingming-rainbow-bridge` → `76` chunks + `56` cards + `68` actors + cues | **`10.9 ms`** | **`63.3 KB`** |

---

## 3. Asset Factory Batch Pipeline Benchmark (`voxlet batch`, 10 Real Heterogeneous Assets)

End-to-end stress test executed via `./examples/factory/run-factory-bench.sh` on **Apple M4** (`macOS 26.6.2`, `rustc 1.100.1 --release`, native Metal backend), mixing **4× multi-action spritesheets** (`hunmer/aboutme-pets`, 128f each), **2× multi-state character folders** (`lokicorvus/crosspet`, 6 states each), and **4× textured 3D `.glb` models** (`KhronosGroup/glTF-Sample-Assets` → `128³` sparse surface shells):

- **Multi-Core CPU Speedup**: **`6,732.9 ms` (`1t`, `1.49 assets/s`) → `1,940.2 ms` (`10t`, `5.15 assets/s`) = `3.47×` speedup** (bounded by the single largest `claude_pet` WebP sheet at `1,887.9 ms`).
- **Headless Metal GPU QA + Contact Sheet** (all 10 renders + stitch): **`258.5 ms`** total.
- **Headless Metal GPU Benchmark** (600 synchronous `1280×720` frames across all 10 assets, `upscale=2`): **`1,251.1 ms`**, **611–634 FPS** sustained on every asset.
- **Aggregate Payload**: **`56,475.6 KB` raw → `22,664.6 KB` `.vxc` (`0.40×`)** across **`524` RGBA8 frames** and **`120,048` sparse 3D surface voxels**.

| Asset | Kind | Resolution | Content | Dissect (10t) | Compile | Raw KB | `.vxc` KB | Ratio | GPU `p50 / p95` | FPS `p50` |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `deepseek_whale` | `sprite_actions` | `140×160` | `128f` | `1,427.9 ms` | `23.9 ms` | `3,893.2` | `5,227.2` | `1.34×` | `1.58 / 1.72 ms` | **634** |
| `claude_pet` | `sprite_actions` | `180×160` | `128f` | `1,887.9 ms` | `20.7 ms` | `7,688.5` | `6,001.6` | `0.78×` | `1.60 / 1.73 ms` | **626** |
| `gemini_pet` | `sprite_actions` | `129×160` | `128f` | `1,880.5 ms` | `17.1 ms` | `7,751.8` | `4,967.1` | `0.64×` | `1.60 / 1.75 ms` | **623** |
| `qwen_pet` | `sprite_actions` | `129×160` | `128f` | `1,866.8 ms` | `18.6 ms` | `8,065.8` | `5,108.1` | `0.63×` | `1.64 / 1.70 ms` | **611** |
| `gemini_antigravity` | `sprite_dir` | `163×160` | `6f` | `102.3 ms` | `1.0 ms` | `709.5` | `256.0` | `0.36×` | `1.63 / 1.67 ms` | **612** |
| `claude_crosspet` | `sprite_dir` | `146×160` | `6f` | `106.7 ms` | `1.0 ms` | `582.3` | `297.5` | `0.51×` | `1.62 / 1.65 ms` | **616** |
| `avocado_3d` | `mesh` | `88×58×128` | `28,892` vox (`33.2%`) | `97.4 ms` | `3.0 ms` | `7,920.0` | **`219.8`** | **`0.028×` (36×↓)** | `1.60 / 1.63 ms` | **625** |
| `lantern_3d` | `mesh` | `79×25×128` | `10,210` vox (`20.0%`) | `137.1 ms` | `0.8 ms` | `9,340.1` | **`63.0`** | **`0.007×` (148×↓)** | `1.62 / 1.71 ms` | **618** |
| `boombox_3d` | `mesh` | `127×128×125` | `68,230` vox (`26.6%`) | `140.9 ms` | `7.4 ms` | `10,365.4` | **`458.1`** | **`0.044×` (23×↓)** | `1.62 / 1.67 ms` | **616** |
| `fox_3d` | `mesh` | `23×128×67` | `12,716` vox (`45.1%`) | `20.4 ms` | `1.3 ms` | `159.0` | **`66.1`** | **`0.416×` (2.4×↓)** | `1.63 / 1.74 ms` | **614** |

### Dual-Frame Smooth Shader Tail-Latency Improvement (`deepseek-whale-stage.vxc`, `1280×720`, 120f)

Replacing intra-clip discrete 11k-quad morphing with GPU premultiplied-alpha dual-frame blending inside `fs_card` eliminated frame-boundary spikes and particle flicker:

| Configuration | Sim + IK (`p50 / p95`) | Frame `p50` | Frame `p95` | `p95` Speedup |
| :--- | :---: | :---: | :---: | :---: |
| Before (`upscale=1`, discrete morph) | `0.004 / 0.017 ms` | `1.480 ms` (676 FPS) | `10.601 ms` (94 FPS) | baseline |
| After (`upscale=1`, dual-frame `fs_card`) | `0.007 / 0.010 ms` | `1.946 ms` (514 FPS) | **`3.419 ms` (292 FPS)** | **3.1×** |
| After (`upscale=2`, dual-frame `fs_card`) | `0.008 / 0.010 ms` | `1.933 ms` (517 FPS) | **`2.048 ms` (488 FPS)** | **5.2×** |

---

## 4. Reproduce Locally

```bash
cargo build --release -p voxlet-cli
./examples/factory/run-factory-bench.sh
./target/release/voxlet build examples/scenes/deepseek-whale-stage/scene.json --out target/deepseek-whale-stage.vxc
./target/release/voxlet bench target/deepseek-whale-stage.vxc --actors 1 --frames 200 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qa-sphere/test_planet.vxc --actors 1 --frames 150 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
```
