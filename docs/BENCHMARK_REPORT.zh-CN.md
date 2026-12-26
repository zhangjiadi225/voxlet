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

## 3. 批量资产工厂流水线基准（`voxlet batch`，9 个全明星 AAA 资产）

通过 `./examples/factory/run-factory-bench.sh` 在 **Apple M4**（`macOS 26.6.2`，`rustc 1.100.1 --release`，原生 Metal 后端）上实测，混合 **6 个 128 帧 2D 动画精灵表**（`hunmer/aboutme-pets`，`output_fps: 10`）与 **3 个 `320³` AAA PBR 3D 主角模型**（超跑 / 3D 奶龙 / 3D 大肥鱼 VRM，Cook-Torrance GGX + 清漆 + 三点影棚布光 + 程序化软箱 IBL + 平滑半球缝隙 AO + ACES Filmic 色调映射）：

- **多核 CPU 加速比**：**`11,629.4 ms`（单核，`0.77 assets/s`）→ `2,424.6 ms`（9 线程，`3.71 assets/s`）= `4.80×`**。
- **GPU QA `3×3` 质检拼图**（9 张 `480×480` + 拼接）：**`1,249.4 ms`**。
- **GPU 同步基准**（540 帧 `1280×720`，`upscale=1`）：**`2,228.7 ms`**，8/9 资产稳定 **`613–621 FPS`**（31.8 万体素 `deepseek_whale_3d` **`311 FPS`**），**Chrome WebGPU 实机 `90–120 FPS`**。
- **总体积压缩**：**`106,211.2 KB` 原始 → `38,887.5 KB` `.vxc`（`0.37×`）**，共 **`768` 帧 RGBA8 + `971,432` 个稀疏 3D 微体素**。

| 资产 | 类型 | 分辨率 | 内容 | 拆解/烘焙 (9t) | 编译 | 原始 KB | `.vxc` KB | 压缩比 | GPU `p50 / p95` | FPS `p50` |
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

### 双帧平滑着色器尾延迟优化（`deepseek-whale-stage.vxc`, `1280×720`, 120f）

| 配置 | 模拟 + IK (`p50 / p95`) | 帧耗时 `p50` | 帧耗时 `p95` | `p95` 加速 |
| :--- | :---: | :---: | :---: | :---: |
| 优化前（`upscale=1`，离散变形） | `0.004 / 0.017 ms` | `1.480 ms` (676 FPS) | `10.601 ms` (94 FPS) | baseline |
| 优化后（`upscale=1`，双帧 `fs_card`） | `0.007 / 0.010 ms` | `1.946 ms` (514 FPS) | **`3.419 ms` (292 FPS)** | **3.1×** |
| 优化后（`upscale=2`，双帧 `fs_card`） | `0.008 / 0.010 ms` | `1.933 ms` (517 FPS) | **`2.048 ms` (488 FPS)** | **5.2×** |

---

## 4. 在本地运行当前基准

上文保留了旧版 9 个素材的实测结果。当前脚本使用 6 个 128 帧精灵和 2 个最长边为 256 的粒子表面模型，单线程和并行结果分别写入 `examples/factory/out-1t/` 和 `examples/factory/out-par/`。Studio 单独读取 `examples/factory/out/` 中的 10 个示例素材。

```bash
cargo build --release -p voxlet-cli
./examples/factory/run-factory-bench.sh
./target/release/voxlet build examples/scenes/deepseek-whale-stage/scene.json --out target/deepseek-whale-stage.vxc
./target/release/voxlet bench target/deepseek-whale-stage.vxc --actors 1 --frames 200 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qa-sphere/test_planet.vxc --actors 1 --frames 150 --width 520 --height 520 --upscale 1
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
```
