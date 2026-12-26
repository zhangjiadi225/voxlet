<div align="center">

# VOXLET

**100% 题材无关的 Rust + `wgpu` 跨平台混合像素世界、高帧率索引增量 2D/2.5D 精灵动画与建模级 3D 稀疏微体素引擎**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Apple_M4_Metal-大肥鱼_613_FPS_%C2%B7_稀疏球壳_318_FPS_%C2%B7_820人长卷_110_FPS-FF6B35)](./docs/BENCHMARK_REPORT.zh-CN.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_原生直连-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![Live Demo](https://img.shields.io/badge/在线体验_WebGPU_工作台-zhangjiadi225.github.io%2Fvoxlet-0A84FF?logo=githubpages&logoColor=white)](https://zhangjiadi225.github.io/voxlet/)
[![License](https://img.shields.io/badge/协议-MIT-10B981)](./LICENSE)

**[English](./README.md)** · **简体中文** · **[项目愿景](./docs/VISION.zh-CN.md)** · **[在线 WebGPU 工作台（中/英双语）](https://zhangjiadi225.github.io/voxlet/)** · **[官方 Metal 性能评估报告](./docs/BENCHMARK_REPORT.zh-CN.md)**

[在线工作台](#-voxlet-studio--中英双语-webgpu-交互工作台appsstudio) · [v0.2 核心特性](#-v02-核心能力升级) · [DeepSeek 480 帧精灵包](#-deepseek-大肥鱼-480-帧索引增量精灵资产包) · [CLI 与 MCP](#-零浪费-token-的-cli-与原生-mcp-服务) · [3D 稀疏表面烘焙](#-建模级-3d-外表面稀疏微体素烘焙) · [性能实测](#-官方实测性能摘要)

</div>

---

## 智能体原生创作二维像素与三维粒子

[同一份资产源文件](./examples/authoring/inspector/entity.json)记录部件归属、关节、锚点和动作。二维按图层绘制像素，三维直接生成带位置、法线、半径和材质的粒子。智能体可以追查某一帧是谁在动、哪里被遮挡、间隙是否足够，再试改局部并重放检查。保留项目目录，下次会话就能查找、编辑和复用资产。

用外部工具拆好图层，交给 Voxlet [转成可编辑粒子](./docs/AUTHORING.md#split-one-editable-target)。也可以直接给出蒙版、图片坐标或原生粒子编号。两种来源共用一套粒子编辑逻辑，推算的背景单独保存，方便移开部件后检查和修正。

```sh
cargo build -p voxlet-cli
node examples/authoring/inspector/exercise.mjs target/debug/voxlet target/qa --render
```

打开输出目录的 `qa/` 查看画面，`trial.json` 记录每次修复尝试和前后测量。示例保留草稿，确认候选画面后再接受。[完整操作和证据边界](./docs/AUTHORING.md)

## 在线预览（GitHub Pages）

> **无需安装，直接在浏览器体验完整 WebGPU 工作台（右上角支持一键切换 `中文 / EN`）：**
>
> **https://zhangjiadi225.github.io/voxlet/**
>
> 内置 **21 个交互场景**（`9` 个二维桌宠与四向立绘、`10` 只带分层光效的 MIT 协议山海经灵兽、`2` 个三维模型），支持一键演示 **动作连播 / 跨形态变形 / 智能体交互 / HD-2D 夜景**、**像素工坊**动态像素密度调节、**5 轨道分镜时间轴**、浏览器内 **WebCodecs MP4/WebM/PNG 导出** 与 **MCP 空间诊断**。

---

## Voxlet Studio — 中英双语 WebGPU 交互工作台（`apps/studio`）

全新简约暗灰四栏 NLE 工作台（右上角内置 `🌐 中文 / EN` 实时语言切换并自动持久化）：

- **左侧素材库**支持中英文搜索、`全部 / 2D / 2.5D / 3D` 分类筛选，以及拖拽导入 `.png / .webp / .jpg / .glb / .vrm / .vxc`。
- **中间 WebGPU 实时舞台**：`120 FPS` 实时渲染，底部毛玻璃悬浮控制栏支持全素材通用的**粒子炸开（Shatter）**、**归于一点（Singularity）**、**Oklab 跨形态粒子变形**（`流散 / 旋涡 / 重构`，支持 `2D ↔ 2.5D ↔ 3D`）、昼夜切换与镜头控制。
- **右侧属性面板（动作 / 场景 / 曲线 / 创作）**：默认展开**动作与平滑衔接**、**模块化挂点（刚性骨骼实时换装）**、**粒子特效**、**跨形象粒子变形**、可折叠**智能体交互**（7 大状态、情绪粒子爆发、语音口型、像素气泡）、**HD-2D 打光/视差/景深**及可拖拽**三次贝塞尔缓动曲线**。
- **[创作](./docs/AUTHORING.md#edit-in-studio)** 内置 15 组可编辑源文件。打开后可以调整像素图层和粒子表面、按毫秒编辑独立关节关键帧、迁移动作、组合场景，并对比草稿和原始版本。
- **媒体帧计划**可独立打开视频项目或素材的 JSON 清单，按帧查看图层边界、调整变换和粒子场、导出合成参数。原视频解码和画面重建由原生工具完成。
- **底部 NLE 时间轴与分镜**：播控条、真实逐帧缩略图胶片条、`Indexed-Delta · 256c` 编码标签、**当前帧粒子概览与明细表**，以及支持全部 15 类事件和拖拽调时的 **5 轨道分镜编辑器**（动作 / 变形 / 镜头 / 光影特效 / 智能体）与 **WebCodecs 逐帧零掉帧视频导出**。

<div align="center">

<a href="https://zhangjiadi225.github.io/voxlet/">
  <img src="./docs/media/studio-nle-workstation.png" width="100%" alt="Voxlet Studio — 在线 WebGPU 像素与体素创作工作台" />
</a>

<sub><b>在线 WebGPU 工作台 — <a href="https://zhangjiadi225.github.io/voxlet/">zhangjiadi225.github.io/voxlet</a>（右上角点击 <code>中文 / EN</code> 即可切换中英文）</b></sub>

</div>

```bash
pnpm install --frozen-lockfile
pnpm run playground
```

实时编辑需要安装 Rust 的 `wasm32-unknown-unknown` 目标，以及与 `Cargo.lock` 版本一致的 `wasm-bindgen-cli`。本地命令会准备开发版编译器和场景。设置 `VOXLET_SKIP_VIDEO_DOWNLOAD=1` 可跳过可选的本地视频下载。线上工作台在单独发布后更新。

---

## v0.2 核心能力升级

- **可随机寻址的分块 `.vxc` v5 容器与 256 色索引增量编码**（`voxlet-format` + `voxlet-gpu`）：纯 LZ4 零额外依赖的独立分块容器（`VxcV5Archive`，100% 向后兼容 v2/v3/v4），内置 24 帧 8×8 运动补偿卡片 GOP、Surfel 渐进 LOD 分层与自适应 1/2/4 骨蒙皮 + 64 点局部位打包、512-bit 稀疏体素占用掩码（叶块显存省约 82%）、48-bit Smallest-Three 骨骼轨道，以及 8 槽 LRU GPU 卡片分页窗口（320–480 帧长精灵显存池仅约 **0.23 MiB**）。
- **空心 3D 表面粒子壳（`SurfelAsset`）与 2-Pass EWA 椭球光栅化**：支持 4 骨骼 GPU 蒙皮、多实例 Compute 预变换合批 + `draw_indirect`、glTF/VRM 烘焙与 EWA G-Buffer 合成。
- **L0 零生图 `craft-pixel`、统一实体 `entity.json` 与 24 FPS `dissect-video --auto-loop`**：可直接用声明式 ASCII 点阵零 API 成本制作复古精灵/挂件（`voxlet craft-pixel` / MCP `voxlet_craft_pixel`），围绕同一 `entity.json` 复用 L0–L4 资产，或通过 `ffmpeg` → PixelOE 自动生成无缝循环 `StepHold` 精灵包与机器可读 `--sprite-qa` 报告。
- **原生分辨率图文/视频粒子管线与按需 GPU Compute 持久粒子发射器**：支持 `.vxasset`/`.vxvideo` 对齐快路径 + 高斯粒子渲染、3 槽 `AsyncReadbackRing` 与 3 阶段并行 `voxlet video render`；通过 `setParticleEmitter` / `spawnParticleBurst` 按需驱动最多 `16,384` 个 GPU 物理粒子（重力/阻力/地面反弹/多批喷发），未启用时零着色器编译与显存开销。
- **零形变刚性动画与模块化骨骼挂点（Modular Sockets）**：杜绝模糊形变与果冻扭曲，2D 采用清晰离散逐帧（`StepHold`），3D 支持多蒙皮 `.glb/.vrm` 烘焙与骨骼刚性挂点实时换装（`RigSocketSpec` / `HostPacket::SetSocketPart`）。
- **像素工坊（Pixel Lab 动态像素密度条）**：图片转换前实时拖动像素密度滑块（`16 px` → 最高原分辨率），支持 `PixelOE / 最近邻 / Lanczos`、描边增强、8/16/32/64 色调色板量化、有序抖动及浏览器内 `24³–384³` 3D 体素烘焙。
- **全素材通用粒子特效与平滑过渡**：三次贝塞尔跨动作融合、Oklab 跨形象粒子变形（`2D ↔ 2.5D ↔ 3D`），以及面向任意 2D/2.5D/3D 素材的一键**粒子炸开**与**归于一点**。
- **像素智能体运行时与原生 MCP 服务（`voxlet mcp`）**：内置 7 大语义状态（待机/思考/编程/说话/庆祝/异常/休眠）、情绪爆发、口型同步、像素气泡、语义空间诊断（`voxlet inspect`）与标准 stdio JSON-RPC 2.0 MCP 工具。
- **确定性高清视频导出**：`voxlet render-video` 支持离线渲染 `MP4 / WebM / ProRes MOV / GIF / WebP / PNG 序列`（支持透明通道与分镜回放），Web 端支持 WebCodecs 逐帧零掉帧导出。

---

## 纯 npm 零二次下载接入

所有 JS/TS 端均可通过 npm 直接安装即用，**无需安装 Rust，无需额外从 GitHub 下载二进制**：

```bash
# Web / Electron / Tauri（内置精简纯渲染 WebGPU WASM 约 435 KiB gzip，零配置开箱即用）
pnpm add @voxlet/web

# React Native / Expo（通过 optionalDependencies 自动安装离线预编译 @voxlet/native-ios / @voxlet/native-android）
pnpm add @voxlet/react-native

# 资产编译与 MCP CLI（按系统架构自动分发预编译 Rust 二进制）
npx @voxlet/cli --help
```

```tsx
import { VoxletStage } from '@voxlet/web';

export function WebPreview() {
  return <VoxletStage bundleUrl="/deepseek-whale-stage.vxc" pixelUpscale={2} morphOnSwitch />;
}
```

---

## DeepSeek 大肥鱼 480 帧索引增量精灵资产包

直接基于社区真实 DeepSeek 女仆鲸鱼娘精灵图（`hunmer/aboutme-pets` / `PC2005-cloud/dsh-pet`），经 **`voxlet dissect-sprite --output-fps 12`** 完整编译为 **480 帧不抽帧 `140×160` 动画**（`120f × 4`：`idle` / `coding` / `eat_rice` / `pout`，`10.0s` 丝滑循环，`Indexed-Delta 256c`，无底座 `chunks = 0`）：

<div align="center">

| **无底座纯净昼景 (`chunks=0`)** | **待机呼吸 (`idle`)** | **敲代码 (`coding`)** | **炫白米饭 (`eat_rice`)** | **傲娇转身 (`pout`)** |
| :---: | :---: | :---: | :---: | :---: |
| <img src="./docs/media/deepseek-whale-showcase.png" width="160" alt="DeepSeek 大肥鱼无底座纯净立绘" /> | <img src="./docs/media/deepseek-whale-idle.gif" width="160" alt="大肥鱼待机呼吸" /> | <img src="./docs/media/deepseek-whale-coding.gif" width="160" alt="大肥鱼敲代码" /> | <img src="./docs/media/deepseek-whale-eat-rice.gif" width="160" alt="大肥鱼炫白米饭" /> | <img src="./docs/media/deepseek-whale-pout.gif" width="160" alt="大肥鱼傲娇转身" /> |
| <sub>`140×160` 256 色索引增量<br>无黑底底座、零色带</sub> | <sub>`idle` · 120 帧 @ 12 FPS<br>自然呼吸与眨眼</sub> | <sub>`coding` · 120 帧 @ 12 FPS<br>敲代码与灵感闪烁</sub> | <sub>`eat_rice` · 120 帧 @ 12 FPS<br>热腾腾白米饭</sub> | <sub>`pout` · 120 帧 @ 12 FPS<br>侧身傲娇鼓腮</sub> |

</div>

> **协议与素材声明**：Voxlet **引擎源码**与官方原创 **山海经 VoxDex / VoxBot** 资产均采用 **[MIT 协议](./LICENSE)**；其余社区/第三方示例素材（`examples/packs/deepseek-whale`、`examples/factory/*`、`docs/media/deepseek-whale-*` 等）**严格仅限非商用**，不包含在 MIT 授权范围内，详见各目录 `NOTICE.md`。

```tsx
import { VoxletView } from '@voxlet/react-native'; // Web 端替换为 '@voxlet/web' 的 <VoxletStage />

export function DeepSeekCompanion({ state }: { state: 'idle' | 'coding' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc"
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```

---

## 批量资产工厂流水线（`voxlet batch`）

通过一份 manifest JSON 驱动 **多核并行 CPU 拆解/烘焙 → 结构与空间校验 → 共享 GPU 设备渲染质检拼图 → `1280×720` 帧率基准报告**，统一处理 2D 多动作精灵表与 PBR 3D `.glb` 模型：

<div align="center">

<img src="./docs/media/factory-contact-sheet.png" width="100%" alt="AAA 级异构素材批量工厂 Metal GPU 质检拼图" />

<sub>
  <b>历史九素材 Metal GPU 质检拼图（<code>./examples/factory/run-factory-bench.sh</code>）</b><br />
  工作台收录 8 位 480 帧 2D AI 桌宠（<code>DeepSeek</code>、<code>Claude</code>、<code>Gemini</code>、<code>Qwen</code>、<code>GPT</code>、<code>Kimi</code>、<code>GLM</code>、<code>Grok</code>）、10 只 MIT 山海经 2.5D 灵兽、采用 MIT 协议的 VoxBot 四向立绘，以及 2 款 PBR 粒子表面模型（<code>3D 奶龙</code> 与 <code>概念超跑</code>）。
</sub>

</div>

> **第三方素材署名说明**：`CarConcept.glb`（**CC-BY 4.0**）来自 [`KhronosGroup/glTF-Sample-Assets`](https://github.com/KhronosGroup/glTF-Sample-Assets)；`nailong.fbx` 仅作本地非商用演示引用自 [`Lipeilin0307/Slacker-A-little-interesting-game`](https://github.com/Lipeilin0307/Slacker-A-little-interesting-game)；2D AI 桌宠精灵表来自社区项目 `hunmer/aboutme-pets`（**CC BY-NC-SA 4.0**，仅限非商用并须署名，未打包进引擎核心 crate）。

---

## 建模级 3D 外表面稀疏微体素烘焙（`SparseSurfaceVolume`）

只存储外表面（从 $O(N^3)$ 降维到 $O(N^2)$）的两级 `8×8×8` 稀疏宏网格，内置**逐体素真彩 RGB8** 与 **2 字节八面体压缩平滑法线**：

<div align="center">

<img src="./docs/media/sparse-surface-baker-demo.png" width="280" alt="128^3 两级稀疏外表面微体素烘焙与平滑八面体法线 Metal GPU 实机渲染" />

<sub>
  <b>实机验证：<code>voxlet bake-mesh test_planet.obj --resolution 128</code>（Apple M4 Metal，原生 <code>upscale=1</code>，实测 <code>318 FPS</code>）</b><br />
  表面分辨率 <code>128³</code> · <b>66,156</b> 个真彩 RGB8 表面体素 · <b>1,128 / 4,096（仅 <code>27.5%</code>）</b> <code>8³</code> 宏块非空 · 2 字节八面体平滑法线 + 1px 外轮廓描边。
</sub>

</div>

---

## 零浪费 Token 的 CLI 与原生 MCP 服务

```bash
# 0. L0 零生图 ASCII 点阵 -> StepHold 索引增量精灵与自动质检
./target/release/voxlet craft-pixel recipe.json --out-vxc target/pet.vxc

# 1. 多动作精灵表拆解 -> 256 色索引增量资产包
./target/release/voxlet dissect-sprite \
  --action idle:idle.webp:idle.json \
  --action coding:coding.webp:coding.json \
  --id deepseek_whale --output-fps 12 --target-height 160 --world-height 28 --align auto \
  --out-pack target/pack --out-scene target/scene

# 2. 原生 24 FPS 视频/GIF 转像素精灵（自动调用 ffmpeg + PixelOE）
./target/release/voxlet dissect-video \
  --action idle:idle.mp4 --action wave:wave.mp4 \
  --id mascot --fps 24 --target-height 160 --pixelize-mode contrast \
  --out-pack target/mascot-pack --out-scene target/mascot-scene

# 3. 按景深排列二维图层
./target/release/voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack target/diorama-pack --out-scene target/diorama-scene

# 4. 3D 建模外表面烘焙：读取 .glb / .vrm / .obj 烘焙为两级 8^3 PBR 稀疏表面壳（最高 384³）
./target/release/voxlet bake-mesh model.glb --id hero_3d --resolution 320 \
  --out-pack target/hero_3d.vxpack --out-scene target/hero_3d.vxc

# 5. 无头 GPU 确定性视频导出（MP4 / WebM / ProRes / GIF / WebP / PNG 序列）
./target/release/voxlet render-video scene.vxc --out demo.mp4 --fps 30 --duration-ms 4000 --aspect 16:9

# 6. 3D 语义空间诊断与 AI Agent 原生 MCP 服务（stdio JSON-RPC 2.0）
./target/release/voxlet inspect scene.vxc --json
./target/release/voxlet mcp
```

### AI Agent Skills 与目录导航

| 文档 / Skill | 职责说明 |
| :--- | :--- |
| [`AGENTS.md`](./AGENTS.md) | 仓库目录总图、核心约束与 Skill 路由表 |
| [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) | **使用指南**：CLI 子命令、工作台、MCP、RN/Web/iOS/Android 接入与 `HostPacket` 协议 |
| [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) | **生产指南**涵盖 2D 精灵、24 FPS 视频拆解、2.5D 图层景深、3D 稀疏表面烘焙与强制 GPU 视觉质检 |

---

## 官方实测性能摘要

> 完整数据与复现命令详见 **[`docs/BENCHMARK_REPORT.zh-CN.md`](./docs/BENCHMARK_REPORT.zh-CN.md)**。

基于 **Apple M4**（`macOS 26.6.2`，`rustc 1.100.1 --release`，原生 Metal 后端，每帧强制 `wgpu::Maintain::Wait` 同步等待 GPU 完成）实测：

| 负载场景 | 输出分辨率 (`upscale`) | 角色 / 物体数 | CPU 模拟 (`p50`) | 含 GPU 同步总帧耗时 (`p50`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **DeepSeek 大肥鱼真彩精灵 (`deepseek-whale-stage`)** | `520×520` (`1×` 原生) | **1**（RGBA8 / 索引增量） | **`0.002 ms`** | **`1.631 ms`** | **613 FPS** |
| **128³ 稀疏微体素球壳 (`test_planet.vxc`)** | `520×520` (`1×` 原生) | **1**（66,156 表面体素） | **`0.001 ms`** | **`3.145 ms`** | **318 FPS** |
| **清明上河图·虹桥（默认 68 角色）** | `1920×1080` (`2×`) | **68**（607 OBB 块） | **`0.173 ms`** | **`3.423 ms`** | **292 FPS** |
| **清明上河图满卷规模（820 角色）** | `1920×1080` (`2×`) | **820**（7,214 OBB 块） | **`1.181 ms`** | **`9.074 ms`** | **110 FPS** |

---

## 跨平台支持与宿主接入

| 平台 / 框架 | 底层图形 API | 原生产物 / 包 | 状态 |
| :--- | :--- | :--- | :--- |
| **iOS**（真机 & 模拟器） | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | 双架构动态 Framework 打包脚本就绪（`cargo xtask package-ios`） |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | 独立 Gradle Library 与 JNI 视图就绪（需本机 Android NDK/SDK） |
| **React Native / Expo** | **Metal / Vulkan**（原生独立帧循环） | [`@voxlet/react-native`](./packages/react-native) (`<VoxletView />`) | TS 包与 Expo Fabric 原生桥已通过构建 |
| **Web 浏览器** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) + [`apps/studio`](./apps/studio) | 已上线 [GitHub Pages 在线体验](https://zhangjiadi225.github.io/voxlet/) |
| **macOS / Windows / Linux** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) (`voxlet`) | **已在 macOS Metal 完成全部功能实跑与验证** |

---

## 快速校验与构建

```bash
pnpm run check   # cargo clippy -D warnings + cargo test --workspace + pnpm run build:ts
```

## 开源协议

**引擎源码**（`crates/*`、`packages/*`、`native/*`、`apps/*`、`xtask/*`）采用 **[MIT 协议](./LICENSE)**，个人、开源与商业项目均可自由使用与集成。

**视觉资源与示例素材**：官方原创资产（`examples/packs/shanhai-dex`、`examples/packs/voxbot-*`）采用 **MIT** 协议；其余第三方/社区素材（`examples/packs/deepseek-whale`、`examples/factory/*`、`docs/media/deepseek-whale-*` 及在线演示站社区条目）**严格仅限非商用**，不包含在引擎 MIT 协议范围内。第三方署名详见各目录 `NOTICE.md`。
