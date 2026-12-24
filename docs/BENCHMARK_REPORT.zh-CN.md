# Voxlet 官方性能与产物体积评估报告

**[English](./BENCHMARK_REPORT.md)** · **简体中文** · **[返回 README](../README.zh-CN.md)**

> **核心结论摘要**：在 Apple Silicon（`Apple M4`，原生 Metal 后端，每帧强制同步等待 GPU 完成 `wgpu::Maintain::Wait`）实测下，Voxlet 运行 **1:1 动态 3D 头像微件** 达 **567 FPS**（总帧耗时 `1.76 ms`，CPU 仅 `0.012 ms`）；运行默认 68 角色 **《清明上河图·汴水虹桥过船》** 达 **231 FPS**（`4.33 ms`/帧）；当同屏扩展至 **820 名双骨骼 IK 动态角色（每帧实时光线步进 7,214 个三维有向体素包围盒，超越张择端原画全卷 814 人总规模）** 时，在 720p–1080p 下稳定保持 **92–100 FPS**，在 **2560×1440 (2K)** 分辨率下仍达 **84 FPS**。

---

## 1. 测试环境与方法学

| 项目 | 实测环境配置 |
| :--- | :--- |
| **硬件平台 / SoC** | Apple M4 (`aarch64-apple-darwin`) |
| **操作系统** | macOS `26.6.2` |
| **编译器与优化配置** | `rustc 1.100.1`（`--release`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`） |
| **图形 API 后端** | `wgpu 24.0` 原生 **Metal** |
| **计时口径（零异步掩盖）** | 严格端到端同步计时：先执行 8 帧预热，随后对每一帧完整测量 `VoxletSimulation::step(16.667)` + `VoxletGpuRenderer::render_to_view(...)` + **`device.poll(wgpu::Maintain::Wait)`**（每梯度连续采样 `150–240` 帧取 `p50` 与 `p95`）。 |
| **开启的完整渲染通道** | Pass 1A（视锥剔除 + 贪婪四边形区块网格 + 4 阶体素拐角 AO）→ Pass 1B（单次实例化 **OBB 3D-DDA 体素光线步进** + 动态自阴影 + `twist_yaw` 扭转 + 单角色色板重映射）→ Pass 1C（2.5D 风场像素卡）→ Pass 2（水面波纹/接触白沫/平面倒影 + 4 阶色带多灯笼照明 + 1px 轮廓描边）→ Pass 3（纹素对齐整数倍上采样）。 |

---

## 2. 角色规模与 3D-DDA 光线步进扩展曲线（`1 → 1,600` 名双骨骼 IK 角色）

测试负载：`examples/scenes/avatar-wukong`（单角色头像）与 `examples/scenes/qingming-rainbow-bridge`（从默认 `68` 人线性倍增至 `1,600` 名自主寻路双骨骼 IK 角色，输出分辨率 `1920×1080`，`upscale = 2` 对应 `960×540` 虚拟像素 G-Buffer）：

```mermaid
xychart-beta
    title "端到端同步帧率 (FPS) vs. 同屏双骨骼 IK 角色数量 (1920x1080 Metal)"
    x-axis ["1 (240p头像)", "1 (1080p)", "68 (虹桥默认)", "250 角色", "500 角色", "820 (全卷规模)", "1600 (2倍极限)"]
    y-axis "稳定帧率 FPS (p50 同步等待 GPU)" 0 --> 600
    bar [567, 334, 231, 192, 128, 92, 46]
```

```mermaid
xychart-beta
    title "CPU 模拟耗时 vs. 含 GPU 同步总帧耗时 (ms, p50, 1920x1080)"
    x-axis ["1 角色", "68 角色", "250 角色", "500 角色", "820 角色", "1600 角色"]
    y-axis "耗时 (ms) —— 越低越好" 0 --> 24
    line [0.014, 0.227, 0.750, 1.225, 1.945, 3.844]
    line [2.995, 4.325, 5.214, 7.805, 10.812, 21.896]
```

| 负载梯度 | 输出分辨率 | 同屏 IK 角色数 | 每帧动态 OBB 体素块数 | GPU Draw Calls（区块 + OBB + 像素卡） | CPU 模拟 + IK (`p50` / `p95`) | 含 GPU 同步总帧耗时 (`p50` / `p95`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **动态头像微件 (`avatar-wukong`)** | `240×240` | **1** | 13 | `4 + 1 + 0` | `0.012 ms` / `0.030 ms` | **`1.763 ms`** / `4.345 ms` | **567 FPS** |
| **全屏单角色特写 (`avatar-wukong`)** | `1920×1080` | **1** | 13 | `4 + 1 + 0` | `0.014 ms` / `0.060 ms` | **`2.995 ms`** / `5.716 ms` | **334 FPS** |
| **清明上河图·虹桥（默认场景）** | `1920×1080` | **68** | 607 | `66 + 1 + 1` | `0.227 ms` / `0.839 ms` | **`4.325 ms`** / `8.232 ms` | **231 FPS** |
| **汴河繁华街区（中等人群）** | `1920×1080` | **250** | 2,294 | `66 + 1 + 1` | `0.750 ms` / `1.080 ms` | **`5.214 ms`** / `6.726 ms` | **192 FPS** |
| **高密节庆人流（密集人群）** | `1920×1080` | **500** | 4,466 | `66 + 1 + 1` | `1.225 ms` / `2.147 ms` | **`7.805 ms`** / `11.997 ms` | **128 FPS** |
| **清明上河图全卷满编（814+ 人）** | `1920×1080` | **820** | 7,214 | `66 + 1 + 1` | `1.945 ms` / `2.622 ms` | **`10.812 ms`** / `13.683 ms` | **92 FPS** *（纯市民模型可达 113 FPS）* |
| **双倍全卷极限压力测试** | `1920×1080` | **1,600** | **14,044** | `66 + 1 + 1` | `3.844 ms` / `12.055 ms` | **`21.896 ms`** / `35.512 ms` | **46 FPS** |

---

## 3. 分辨率与虚拟像素放大倍率扫描（固定 `820` 名角色 / `7,214` 个 OBB 体素块）

由于 Voxlet 先在纹素对齐的虚拟像素 G-Buffer（`输出分辨率 / pixel_upscale`）中完成几何、光线步进与光照合成，最后做整数倍最近邻锐利上采样，因此即使在高分屏（2K / Retina）下片元开销也极度可控：

| 典型宿主档位 | 输出物理分辨率 | `pixel_upscale` | 虚拟像素 G-Buffer | CPU 模拟 (`p50`) | 含 GPU 同步总帧耗时 (`p50` / `p95`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **移动端 / 卡片内嵌视口** | `1280×720` | `2×` | `640×360` | `1.978 ms` | **`9.962 ms`** / `12.469 ms` | **100 FPS** |
| **1080p 经典粗颗粒像素档** | `1920×1080` | `3×` | `640×360` | `2.248 ms` | **`10.360 ms`** / `16.672 ms` | **97 FPS** |
| **1080p 精细长卷标准档** | `1920×1080` | `2×` | `960×540` | `1.945 ms` | **`10.812 ms`** / `13.683 ms` | **92 FPS** |
| **2K / QHD 桌面导演工作台** | `2560×1440` | `2×` | `1280×720` | `1.796 ms` | **`11.975 ms`** / `14.513 ms` | **84 FPS** |

---

## 4. 资产压缩率、编译耗时与跨端运行库体积审计

| 产物文件 | 内容构成 | 实测体积 | 编译 / 打包耗时 |
| :--- | :--- | :---: | :---: |
| **`song-bianjing.vxpack`** | 256 槽宋画青绿/夜市色板 + 11 个 `.vox` 部件 + 2 张 `.png` 卡 + 3 套骨骼 | **`4.3 KB`** (LZ4 + FNV64) | **`3.6 ms`** |
| **`iconic-avatars.vxpack`** | 潮玩自发光色板 + 29 个高精 `.vox` 头像/道具部件 + 4 套角色（**共 12 套动作**） | **`11.0 KB`** (LZ4 + FNV64) | **`3.7 ms`** |
| **`avatar-wukong.vxc`** | 齐天大圣 1:1 独立动态 3D 头像场景（含全部 3 套可实时切换动作） | **`11.6 KB`** (LZ4 + FNV64) | **`2.0 ms`** |
| **`waterside-tavern.vxc`** | 《汴水临河酒肆小景》（20 个稀疏区块 + 4 名可动角色/船只） | **`43.7 KB`** (LZ4 + FNV64) | **`2.3 ms`** |
| **`qingming.vxc`** | 完整 `320×160×96`《清明上河图·虹桥过船》（76 块 + 56 卡 + 68 角色 + 剧本） | **`63.2 KB`** (LZ4 + FNV64) | **`11.4 ms`** |
| **`voxlet_ffi.wasm`** | WebAssembly 完整引擎内核（`format` + `sim` + `gpu` + `wgpu`，未 Gzip） | **`1.7 MB`** | `10.7 s` (`--release`) |
| **`VoxletKit` (iOS `arm64`)** | iOS 独立动态 Metal Framework（含 `VoxletAppView` + `wgpu` + Rust 核心） | **`6.7 MB`**（单架构切片） | `10.6 s` (`--release`) |

---

## 5. 高性能背后的 4 项关键架构收益

1. **动态体素 `O(1)` Draw Call 批处理**：无论同屏是 `1` 名角色还是 `1,600` 名角色（`14,044` 个独立运动的三维体素部件），所有 `VoxelBrickAsset` 均通过单张 `u32` 紧凑体素池 Storage Buffer 在 **`1` 次 Instanced OBB Draw Call**（`draw_indexed(0..36, 0, 0..N)`）中完成提交。
2. **OBB 代理盒背面剔除（`2.6×` 光线步进提速）**：对有向包围盒开启 `wgpu::Face::Back` 背面剔除后，每个覆盖像素仅从正面入口触发一次 3D-DDA 片元步进，将 820 角色 1080p 帧耗时从 `~23 ms` 直接压降至 `~9–10 ms`。
3. **零 GC 纯线性 CPU 模拟（单名 IK 角色仅需 `~2.4 微秒`）**：在单线程 Rust 中完成弧长样条寻路、拱桥多层高程吸附、四元数骨骼层级矩阵求值与四肢解析式双骨骼 IK，平均每名角色仅耗时 **`2.4 µs`**（820 人合计仅 `1.95 ms`），且在移动端与 RN 中完全绕过 JS 线程逐帧通信。
4. **比单张静态 PNG 头像还小的 3D 动态资产包**：整个包含 3 套三维动作与全套部件的齐天大圣 3D 头像包仅 **`11.6 KB`**，在移动网络或小程序/App 热更新场景下几乎零加载延迟。

---

## 6. 一键复现本报告压测数据

```bash
# 编译 Release 版 CLI 与测试场景包
cargo build --release -p voxlet-cli
./target/release/voxlet build examples/scenes/avatar-wukong/scene.json --out target/avatar-wukong.vxc
./target/release/voxlet build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc

# 依次运行单头像微件与千人级满卷扩展压测
./target/release/voxlet bench target/avatar-wukong.vxc --actors 1 --frames 240 --width 240 --height 240 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 68 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 250 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 500 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 820 --frames 150 --width 1920 --height 1080 --upscale 2
./target/release/voxlet bench target/qingming.vxc --actors 1600 --frames 150 --width 1920 --height 1080 --upscale 2
```
