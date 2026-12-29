# Voxlet Official Performance & Core Capability Benchmark Report

**English** · **[简体中文](./BENCHMARK_REPORT.zh-CN.md)** · **[Back to README](../README.md)**

> **Historical measurements.** The table includes a v2 scene. The current player reads v6. Per-row revisions were not recorded. Keep the original results tied to their workloads and hardware. Record revision, build profile, assets, device and resolution for new runs. See the [agent benchmark](AGENT_BENCHMARK.md) for creation and handoff costs.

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

## 3. Asset Factory Batch Pipeline Benchmark (`voxlet batch`, 9 All-Star AAA Assets)

End-to-end stress test executed via `./showcase/factory/run-factory-bench.sh` on **Apple M4** (`macOS 26.6.2`, `rustc 1.100.1 --release`, native Metal backend), mixing **6× 128-frame animated 2D spritesheets** (`hunmer/aboutme-pets`, `output_fps: 10` → `3.2s` silky cadence) and **3× `320³` AAA PBR 3D hero models** (**Concept Supercar**, **3D 奶龙 / Nailong**, **3D 大肥鱼 / DeepSeek-chan VRM**) with **Cook-Torrance GGX + clearcoat + 3-point studio lighting + procedural softbox IBL + smooth crevice AO + ACES filmic tone mapping**, 3D skeletal animations (`hero_idle`, `turntable`, `inspect_tilt`), and 4 camera presets:

- **Multi-Core CPU Speedup**: **`11,629.4 ms` (`1t`, `0.77 assets/s`) → `2,424.6 ms` (`9t`, `3.71 assets/s`) = `4.80×` speedup**.
- **Headless Metal GPU QA + 3×3 Contact Sheet** (all 9 × `480×480` renders + stitch): **`1,249.4 ms`** total.
- **Headless Metal GPU Benchmark** (540 synchronous `1280×720` frames across all 9 assets, `upscale=1`): **`2,228.7 ms`**, **613–621 FPS** on 8/9 assets (**`311 FPS`** on `318k`-voxel `deepseek_whale_3d`), live **Chrome WebGPU `90–120 FPS`**.
- **Aggregate Payload**: **`106,211.2 KB` raw → `38,887.5 KB` `.vxc` (`0.37×`)** across **`768` RGBA8 frames** and **`971,432` sparse 3D PBR micro-voxels**.

| Asset | Kind | Resolution | Content | Dissect (9t) | Compile | Raw KB | `.vxc` KB | Ratio | GPU `p50 / p95` | FPS `p50` |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `deepseek_whale` | `sprite_actions` | `140×160` | `128f` | `1,852.0 ms` | `23.9 ms` | `3,893.2` | `5,227.2` | `1.34×` | `1.63 / 1.76 ms` | **614** |
| `claude_pet` | `sprite_actions` | `180×160` | `128f` | `2,377.0 ms` | `18.7 ms` | `7,688.5` | `6,001.6` | `0.78×` | `1.62 / 3.15 ms` | **619** |
| `gemini_pet` | `sprite_actions` | `129×160` | `128f` | `2,358.1 ms` | `18.3 ms` | `7,751.8` | `4,967.1` | `0.64×` | `1.62 / 1.66 ms` | **618** |
| `qwen_pet` | `sprite_actions` | `129×160` | `128f` | `2,343.2 ms` | `16.1 ms` | `8,065.8` | `5,108.1` | `0.63×` | `1.61 / 1.66 ms` | **619** |
| `gpt_pet` | `sprite_actions` | `177×160` | `128f` | `2,220.9 ms` | `28.5 ms` | `5,796.8` | `5,491.9` | `0.95×` | `1.61 / 1.67 ms` | **621** |
| `kimi_pet` | `sprite_actions` | `159×160` | `128f` | `2,372.3 ms` | `16.6 ms` | `8,159.5` | `5,018.5` | `0.62×` | `1.62 / 1.65 ms` | **618** |
| `car_concept_3d` | `mesh` | `188×320×86` | `480,313` vox (`48.7%`) | `1,203.5 ms` | `42.1 ms` | `11,502.6` | **`2,822.6`** | **`0.245×` (4.1×↓)** | `1.63 / 1.68 ms` | **613** |
| `nailong_3d` | `mesh` | `281×139×320` | `173,039` vox (`10.8%`) | `703.4 ms` | `25.4 ms` | `20,524.2` | **`1,478.7`** | **`0.072×` (13.9×↓)** | `1.63 / 3.25 ms` | **615** |
| `deepseek_whale_3d` | `mesh` | `280×219×320` | `318,080` vox (`11.3%`) | `1,277.1 ms` | `37.7 ms` | `32,828.7` | **`2,771.7`** | **`0.084×` (11.8×↓)** | `3.22 / 3.44 ms` | **311** |

### Dual-Frame Smooth Shader Tail-Latency Improvement (`deepseek-whale-stage.vxc`, `1280×720`, 120f)

Replacing intra-clip discrete 11k-quad morphing with GPU premultiplied-alpha dual-frame blending inside `fs_card` eliminated frame-boundary spikes and particle flicker:

| Configuration | Sim + IK (`p50 / p95`) | Frame `p50` | Frame `p95` | `p95` Speedup |
| :--- | :---: | :---: | :---: | :---: |
| Before (`upscale=1`, discrete morph) | `0.004 / 0.017 ms` | `1.480 ms` (676 FPS) | `10.601 ms` (94 FPS) | baseline |
| After (`upscale=1`, dual-frame `fs_card`) | `0.007 / 0.010 ms` | `1.946 ms` (514 FPS) | **`3.419 ms` (292 FPS)** | **3.1×** |
| After (`upscale=2`, dual-frame `fs_card`) | `0.008 / 0.010 ms` | `1.933 ms` (517 FPS) | **`2.048 ms` (488 FPS)** | **5.2×** |

---

## 4. Collect new measurements

These two local scenes use the bundled 2D and 3D assets. Record development numbers separately. The third-party assets, planet and Qingming scenes above require separate preparation and a compatible rebuild.

```sh
cargo build -p voxlet-cli
for scene in voxbot-turntable-stage voxbot-3d-stage; do
  target/debug/voxlet bench "examples/scenes/$scene/scene.json" --actors 1 --frames 150 --width 520 --height 520 --upscale 1 --json
done
```

On 2026-12-29 the commands above ran once per scene at `9a7009a` in the development profile, on Apple M4, macOS 26.6.2 and Metal. Times are milliseconds. These workloads use different assets and draw paths, so the numbers cannot rank 2D against 3D.

| Scene | Simulation p50 / p95 | Total frame p50 / p95 |
|---|---:|---:|
| `voxbot-turntable-stage` | 0.045 / 0.071 | 1.614 / 1.866 |
| `voxbot-3d-stage` | 0.067 / 0.087 | 1.653 / 1.879 |

<details>
<summary>Historical commands, requiring the original assets and build environment</summary>

```bash
cargo build --release -p voxlet-cli
./showcase/factory/run-factory-bench.sh
./target/release/voxlet build showcase/scenes/deepseek-whale-stage/scene.json --out target/deepseek-whale-stage.vxc
./target/release/voxlet bench target/deepseek-whale-stage.vxc --actors 1 --frames 200 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qa-sphere/test_planet.vxc --actors 1 --frames 150 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
```

</details>
