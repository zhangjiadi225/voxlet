# Voxlet 官方性能与核心能力评估报告

**[English](./BENCHMARK_REPORT.md)** · **简体中文** · **[返回 README](../README.zh-CN.md)**

> **核心结论摘要**：基于 Apple M4（`macOS 26.6.2`，`rustc 1.100.1 --release`，原生 Metal 后端，每帧强制执行 `wgpu::Maintain::Wait` 同步等待 GPU 完成）实测：
> - **DeepSeek 大肥鱼真彩 64 帧 RGBA8 精灵动画**（`deepseek-whale-stage.vxc`，经 `fetch-and-build.sh` 拉取，原生 `upscale = 1`）：**`613 FPS`**（总帧耗时 `1.631 ms` p50，`1.673 ms` / `598 FPS` p95，CPU 仅 **`0.002 ms`**）；
> - **128³ 两级稀疏微体素外表面球壳（`66,156` 真彩表面体素 + 八面体平滑法线 + 空块跳过 3D-DDA）**：**`318 FPS`**（总帧耗时 `3.145 ms`，烘焙耗时仅 `45.8 ms`）；
> - **《清明上河图·汴水虹桥》68 角色默认场景（1080p）**：**`292 FPS`**（较旧版 `231 FPS` 提升 **`26%`**）；
> - **《清明上河图》820 角色满卷规模（1080p，`7,214` 动态 OBB 块）**：**`110 FPS`**（较旧版 `92 FPS` 提升 **`19%`**）。

---

## 1. 实测性能总表（Apple M4 Metal 严格同步计时）

| 负载场景 | 输出分辨率 (`upscale`) | 规模指标 | CPU 模拟 (`p50` / `p95`) | 含 GPU 同步总帧耗时 (`p50` / `p95`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **`deepseek-whale-stage.vxc`** | `520×520` (`1×`) | 1 角色 · 64 帧 `140×160` RGBA8 | `0.002 ms` / `0.003 ms` | **`1.631 ms`** / `1.673 ms` | **613 FPS** |
| **`test_planet.vxc` (`bake-mesh`)** | `520×520` (`1×`) | `128³` 稀疏壳 · `66,156` 表面体素 (`27.5%` 非空宏块) | `0.001 ms` / `0.008 ms` | **`3.145 ms`** / `4.797 ms` | **318 FPS** |
| **`qingming.vxc`（默认场景）** | `1920×1080` (`2×`) | 68 角色 · 66 可见区块 · 607 OBB 块 · 30 像素卡 | `0.173 ms` / `0.240 ms` | **`3.423 ms`** / `5.098 ms` | **292 FPS** |
| **`qingming.vxc`（满卷规模）** | `1920×1080` (`2×`) | 820 角色 · 66 可见区块 · 7,214 OBB 块 · 30 像素卡 | `1.181 ms` / `2.029 ms` | **`9.074 ms`** / `10.844 ms` | **110 FPS** |

---

## 2. 拆解工具耗时与产物体积实测

| 资产 / 工具命令 | 处理内容 | 实测耗时 | 压缩包体积 (LZ4 + FNV64) |
| :--- | :--- | :---: | :---: |
| **`voxlet dissect-sprite` (`aboutme-pets` 4×120 帧)** | 4 张 `5120×5400` RGBA WebP 精灵表 + JSON 元数据 → 等比抽帧 **64** 张 `140×160` RGBA8 PNG（`Union` 对齐 + 预乘 Lanczos3）+ 4 动作 | **`1172.1 ms`** | `deepseek-whale-stage.vxc` **`2613.1 KB`** |
| **`voxlet dissect-sprite --from-dir` (`crosspet` 10 状态)** | 10 张透明状态 `.webp` 立绘 → `173×160` RGBA8 PNG + 11 动作（含 `tour`） | **`134.0 ms`** | `deepseek-whale-crosspet.vxc` **`439.2 KB`** |
| **`voxlet bake-mesh` (`test_planet.obj`)** | `28×40` 曲面 UV 贴图 `.obj` → `128³` 两级 `8³` 稀疏外表面壳 + 八面体平滑法线 | **`45.8 ms`** | `66,156` 活跃体素（仅占 `1,128 / 4,096` 宏块） |
| **`voxlet build` (`qingming.vxc` v2)** | `song-bianjing` + `qingming-rainbow-bridge` → `76` 区块 + `56` 像素卡 + `68` 角色 + 落桅剧本 | **`10.9 ms`** | **`63.3 KB`** |

---

## 3. 一键复现命令

```bash
cargo build --release -p voxlet-cli
./target/release/voxlet build examples/scenes/deepseek-whale-stage/scene.json --out target/deepseek-whale-stage.vxc
./target/release/voxlet bench target/deepseek-whale-stage.vxc --actors 1 --frames 200 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qa-sphere/test_planet.vxc --actors 1 --frames 150 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
```
