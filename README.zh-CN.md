<div align="center">

# VOXLET

**100% 题材无关的 Rust + `wgpu` 跨平台混合像素世界、真彩 2D/2.5D 精灵动画与建模级 3D 稀疏微体素引擎**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Apple_M4_Metal-大肥鱼_613_FPS_%C2%B7_稀疏球壳_318_FPS_%C2%B7_820人长卷_110_FPS-FF6B35)](./docs/BENCHMARK_REPORT.zh-CN.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_原生直连-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![Live Demo](https://img.shields.io/badge/在线体验-GitHub_Pages-0EA5E9?logo=githubpages&logoColor=white)](https://zhangjiadi225.github.io/voxlet/)
[![License](https://img.shields.io/badge/协议-AGPL--3.0_%2F_商业授权-E11D48)](./COMMERCIAL_LICENSE.md)

**[English](./README.md)** · **简体中文** · **[🚀 在线 WebGPU 工作台](https://zhangjiadi225.github.io/voxlet/)** · **[📊 官方 Metal 性能评估报告](./docs/BENCHMARK_REPORT.zh-CN.md)**

[DeepSeek 大肥鱼资产包](#-deepseek-大肥鱼二次元真彩精灵资产包) · [Playground 交互工作台](#-交互式-playgroundappsstudio) · [Agent Skills 使用与生产指南](#-ai-agent-skills-与目录导航) · [建模级 3D 稀疏表面烘焙](#-建模级-3d-外表面稀疏微体素烘焙) · [清明上河图长卷](#-宏大长卷示例清明上河图汴水虹桥) · [性能实测](#-官方实测性能摘要)

</div>

---

## 📦 纯 npm 零二次下载接入

所有 JS/TS 端均可通过 npm 直接安装即用，**无需安装 Rust，无需额外从 GitHub 下载二进制**：

```bash
# Web / Electron / Tauri（内置约 794 KB WebGPU WASM，零配置开箱即用）
pnpm add @voxlet/web

# React Native / Expo（通过 optionalDependencies 自动安装离线预编译 @voxlet/native-ios / @voxlet/native-android）
pnpm add @voxlet/react-native

# 资产编译 CLI（按系统架构自动分发预编译 Rust 二进制）
npx @voxlet/cli --help
```

```tsx
import { VoxletStage } from '@voxlet/web';

export function WebPreview() {
  return <VoxletStage bundleUrl="/deepseek-whale-stage.vxc" pixelUpscale={2} />;
}
```

## 🐋 DeepSeek 大肥鱼二次元真彩精灵资产包（`examples/packs/deepseek-whale`）

直接基于社区真实 DeepSeek 女仆鲸鱼娘精灵图（`hunmer/aboutme-pets` / `PC2005-cloud/dsh-pet`），经 **`voxlet dissect-sprite`** 拆解为 **128 帧 `140×160` 无损 RGBA8 资产包**（`32f × 4`：`idle` / `coding` / `eat_rice` / `pout`，默认 `3.2s` 自然节奏 + GPU 双帧线性插值），在 Apple M4 Metal 原生 `upscale = 1` 下实测 **`634 FPS` / CPU 仅 `0.002 ms`**：

<div align="center">

| **原生真彩昼景 (`upscale=1`)** | **待机呼吸 (`idle`)** | **敲代码 (`coding`)** | **炫白米饭 (`eat_rice`)** | **傲娇转身 (`pout`)** |
| :---: | :---: | :---: | :---: | :---: |
| <img src="./docs/media/deepseek-whale-showcase.png" width="160" alt="DeepSeek 大肥鱼原生真彩立绘" /> | <img src="./docs/media/deepseek-whale-idle.gif" width="160" alt="大肥鱼待机呼吸" /> | <img src="./docs/media/deepseek-whale-coding.gif" width="160" alt="大肥鱼敲代码" /> | <img src="./docs/media/deepseek-whale-eat-rice.gif" width="160" alt="大肥鱼炫白米饭" /> | <img src="./docs/media/deepseek-whale-pout.gif" width="160" alt="大肥鱼傲娇转身" /> |
| <sub>`140×160` 无损 RGBA8<br>零色带、零黑边</sub> | <sub>`idle` · 16 帧循环<br>闭眼呼吸待机</sub> | <sub>`coding` · 16 帧循环<br>掏笔记本发光想点子</sub> | <sub>`eat_rice` · 16 帧循环<br>端热腾腾白米饭</sub> | <sub>`pout` · 16 帧循环<br>侧身傲娇鼓腮</sub> |

</div>

> **协议与素材声明**：Voxlet **引擎源码**采用 **GNU AGPL-3.0 + 商业授权双协议**（未获商业授权使用必须按 AGPL-3.0 开源，含 Web/网络服务；闭源商用请私聊 **`@zhangjiadi225`** 获取授权，详见 [`COMMERCIAL_LICENSE.md`](./COMMERCIAL_LICENSE.md)）。**仓库内全部示例资源与渲染素材**（`examples/packs/*`、`examples/scenes/*`、`examples/factory/*`、`docs/media/*`）均**严格仅限非商用**，详见 [`examples/packs/deepseek-whale/NOTICE.md`](./examples/packs/deepseek-whale/NOTICE.md) 与 [`examples/factory/NOTICE.md`](./examples/factory/NOTICE.md)。

```tsx
import { VoxletView } from '@voxlet/react-native'; // Web 端替换为 '@voxlet/web' 的 <VoxletStage />

export function DeepSeekCompanion({ state }: { state: 'idle' | 'coding' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc" // 64 帧真彩 RGBA8 动画，613 FPS（CPU 0.002 ms）
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```

---

## 🏭 批量资产工厂流水线（`voxlet batch`）

通过一份 manifest JSON 驱动 **多核并行 CPU 拆解/烘焙 → 结构校验 → 共享 GPU 设备渲染质检拼图 → `1280×720` 帧率基准报告**，统一处理 2D 多动作精灵表、多状态立绘目录与带贴图 3D `.glb` 模型：

<div align="center">

<img src="./docs/media/factory-contact-sheet.png" width="100%" alt="9 个 AAA 级异构素材批量工厂 Metal GPU 质检拼图" />

<sub>
  <b>实机 Metal GPU 质检拼图 — 9 / 9 全部通过（<code>./examples/factory/run-factory-bench.sh</code>）</b><br />
  第 1–2 排：<code>deepseek_whale</code>、<code>claude_pet</code>、<code>gemini_pet</code>、<code>qwen_pet</code>、<code>gpt_pet</code>、<code>kimi_pet</code>（均 128 帧 @ 10 FPS） ·
  第 3 排（<code>320³</code> AAA 影棚级 PBR）：<code>CarConcept.glb</code>（<b>480k 体素</b>，清漆金属超跑）、<code>Nailong.glb</code>（<b>173k 体素</b>，3D 奶龙）、<code>DeepSeek-chan.vrm</code>（<b>318k 体素</b>，3D 大肥鱼 VRM）
</sub>

</div>

| 指标 | Apple M4 Metal 实测值（`1280×720`, `upscale=1`） |
| :--- | :--- |
| **9 个全明星 AAA 资产并行总耗时** | **`2.42 s`**（9 线程，**`3.71 assets/s`**，相对单核 `11.63 s` 加速 **`4.80×`**） |
| **GPU 质检拼图（9 张 `480×480` + 拼接）** | **`1.25 s`**（含暗调影棚 PBR 展台与 4 盏点光源） |
| **总产出内容规模** | **`768` 帧 RGBA8** + **`971,432` 个稀疏 3D PBR 微体素** |
| **体积压缩比** | **`106.2 MB` 原始 → `38.9 MB` `.vxc`（`0.37×`）** · 3D 主角压缩 **4.1×–13.9×**（`DeepSeek-chan.vrm`: `32.8 MB → 2.77 MB`） |
| **运行时稳定帧率** | 8/9 资产 **`613–621 FPS`**（31.8 万体素 `deepseek_whale_3d` **`311 FPS`**），Chrome WebGPU 实机 **`90–120 FPS`** |

> **第三方素材署名说明**：`CarConcept.glb`（**CC-BY 4.0**）来自 [`KhronosGroup/glTF-Sample-Assets`](https://github.com/KhronosGroup/glTF-Sample-Assets)；`DeepSeek-chan.vrm`（**CC BY-NC-SA 4.0**）来自 [`tegnike/deepseek-chan-vrm`](https://github.com/tegnike/deepseek-chan-vrm)；`nailong.fbx` 仅作本地非商用演示引用自 [`Lipeilin0307/Slacker-A-little-interesting-game`](https://github.com/Lipeilin0307/Slacker-A-little-interesting-game)；6 个 128 帧 2D 角色精灵表来自社区项目 `hunmer/aboutme-pets`（**CC BY-NC-SA 4.0**，仅限非商用并须署名，未打包进引擎核心 crate）。

---

## 🎮 四栏 NLE 实时交互工作台（`apps/studio`）

全新工程级 **VOXLET STUDIO** 四栏 WebGPU 工作台：左侧**物料区与动作列表**（`All / 2D / 2.5D / 3D` 筛选 + 本地导入 `.vxc`）、中间 **WebGPU 实时视口**（`120 FPS` GPU 双帧平滑插值、**像素炸开**、**归点还原**、**跨动作粒子变形**）、右侧**属性配置 + 可拖拽三次贝塞尔曲线**、底部**可拉伸剪辑时间轴**（播控、真实逐帧 RGBA8 缩略图胶片条、运动量柱条与**当前帧粒子数据**摘要/120 行明细表）：

<div align="center">

<img src="./docs/media/studio-nle-workstation.png" width="100%" alt="VOXLET STUDIO 四栏 NLE WebGPU 工作台" />

</div>

```bash
pnpm run playground
```

> **在线 WebGPU 体验**：直接打开 **[zhangjiadi225.github.io/voxlet](https://zhangjiadi225.github.io/voxlet/)**（推荐 Chrome / Edge / Safari 26+ WebGPU 浏览器；不支持 WebGPU 的环境自动回退到 Metal 实机参考图）。

---

## 🤖 AI Agent Skills 与目录导航

| 文档 / Skill | 职责说明 |
| :--- | :--- |
| [`AGENTS.md`](./AGENTS.md) | 仓库目录总图、核心约束与 Skill 路由表 |
| [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) | **使用指南**：全部 8 个 CLI 子命令、Playground 启动、RN/Web/iOS/Android 接入与 `HostPacket` 协议 |
| [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) | **生产指南**：2D 精灵、2.5D 分层、3D 稀疏表面烘焙、大世界编排配方与强制视觉 QA 检查清单 |

---

## 🌐 建模级 3D 外表面稀疏微体素烘焙（`SparseSurfaceVolume`）

真正逼近高质量 3D 建模画质的关键不是实心填满体素，而是**只存外表面（从 $O(N^3)$ 降维到 $O(N^2)$）+ 平滑法线 + 真彩贴图**：

<div align="center">

<img src="./docs/media/sparse-surface-baker-demo.png" width="280" alt="128^3 两级稀疏外表面微体素烘焙与平滑八面体法线 Metal GPU 实机渲染" />

<sub>
  <b>实机验证：`voxlet bake-mesh test_planet.obj --resolution 128`（Apple M4 Metal，原生 `upscale=1`，实测 `318 FPS`）</b><br />
  表面分辨率 `128³` · <b>66,156</b> 个真彩 RGB8 表面体素 · <b>1,128 / 4,096（仅 `27.5%`）</b> `8³` 宏块非空（空块零显存、DDA 一步跳过）· <b>2 字节八面体压缩平滑法线</b>（零乐高台阶高光）+ 1px 外轮廓描边。
</sub>

</div>

---

## 🛠️ 开箱即用、零浪费 Token 的 2D / 2.5D / 3D 拆解工具

所有资产导入与拆解全部内置为纯 Rust 高速 CLI 子命令，无需手写冗长 JSON 或让大模型凭空拼方块：

```bash
# 1a. 多动作元数据精灵表拆解（直读 aboutme-pets / dsh-pet 与 aldegad/sprite-gen JSON）
#     内置软透明线性色彩反混去绿边、孤立噪点清理、--stride/--max-frames 等比抽帧、
#     预乘 Alpha Lanczos3 缩放与 --align auto|union|per-frame 对齐
./target/release/voxlet dissect-sprite \
  --action idle:idle.webp:idle.json \
  --action coding:coding.webp:coding.json \
  --id deepseek_whale --max-frames 16 --target-height 160 --world-height 28 --align auto \
  --out-pack examples/packs/deepseek-whale/.fetched/pack \
  --out-scene examples/packs/deepseek-whale/.fetched/scene

# 1b. 多状态独立透明立绘目录一键打包（如 lokicorvus/crosspet characters/deepseek/）
./target/release/voxlet dissect-sprite \
  --from-dir raw_crosspet --states idle,thinking,writing,swim,eat \
  --id deepseek_crosspet --target-height 160 --world-height 28 --fps 2 \
  --out-pack target/crosspet-pack --out-scene target/crosspet-scene

# 1c. 单张绿幕/网格精灵表拆解（支持 --grid CxR、--auto-slice 或 --manifest meta.json）
./target/release/voxlet dissect-sprite sheet.png \
  --id hero --grid 4x4 --target-height 160 --world-height 28 \
  --clips "idle:0-3,think:4-7" --fps 6 --bg-tolerance 70 \
  --out-pack target/hero-pack --out-scene target/hero-scene

# 2. 2.5D 多图层拆解：自动抠图并按景深排布（支持完整的 yaw/pitch/roll 平面关节摇曳）
./target/release/voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack examples/packs/diorama --out-scene examples/scenes/diorama-stage

# 3. 3D 建模外表面烘焙：读取真实 .glb / .obj（含材质与 UV 贴图）烘焙为两级 8^3 稀疏表面壳
./target/release/voxlet bake-mesh model.glb --id hero_3d --resolution 128 \
  --out-pack target/hero_3d.vxpack --out-scene target/hero_3d.vxc

# 4. 批量资产工厂流水线（多核并行 CPU + GPU 质检拼图 + 帧率基准报告）
./target/release/voxlet batch examples/factory/.cache/manifest.json \
  --out examples/factory/out --render-qa --qa-size 360 --bench-frames 60 --upscale 2
```

---

## 🏯 宏大长卷示例：《清明上河图·汴水虹桥过船》（`examples/packs/song-bianjing`）

引擎同时保留四原语混合世界能力，支持将 `32³` 贪婪网格建筑、动态体素角色/漕船、2.5D 风场像素卡、水面波纹倒影与 `ActorXWindow` 空间导演编排整合在同一个 `63.3 KB` 的 `.vxc` 包中：

<div align="center">

<img src="./docs/media/qingming-living-scroll.gif" width="100%" alt="清明上河图虹桥落桅过船实机动图" />

| **白昼绢本 (`night_blend = 0.0`)** | **元宵灯火 (`night_blend = 0.92`)** |
| :---: | :---: |
| <img src="./docs/media/qingming-scroll-day.png" width="100%" alt="清明上河图白昼" /> | <img src="./docs/media/qingming-scroll-night.png" width="100%" alt="清明上河图夜景" /> |

</div>

---

## 📊 官方实测性能摘要

> 完整数据与复现命令详见 **[`docs/BENCHMARK_REPORT.zh-CN.md`](./docs/BENCHMARK_REPORT.zh-CN.md)**。

基于 **Apple M4**（`macOS 26.6.2`，`rustc 1.100.1 --release`，原生 Metal 后端，每帧强制 `wgpu::Maintain::Wait` 同步等待 GPU 完成）实测：

| 负载场景 | 输出分辨率 (`upscale`) | 角色 / 物体数 | CPU 模拟 (`p50`) | 含 GPU 同步总帧耗时 (`p50`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **DeepSeek 大肥鱼真彩精灵 (`deepseek-whale-stage`)** | `520×520` (`1×` 原生) | **1**（64 帧 RGBA8） | **`0.002 ms`** | **`1.631 ms`** | **613 FPS** |
| **128³ 稀疏微体素球壳 (`test_planet.vxc`)** | `520×520` (`1×` 原生) | **1**（66,156 表面体素） | **`0.001 ms`** | **`3.145 ms`** | **318 FPS** |
| **清明上河图·虹桥（默认 68 角色）** | `1920×1080` (`2×`) | **68**（607 OBB 块） | **`0.173 ms`** | **`3.423 ms`** | **292 FPS** |
| **清明上河图满卷规模（820 角色）** | `1920×1080` (`2×`) | **820**（7,214 OBB 块） | **`1.181 ms`** | **`9.074 ms`** | **110 FPS** |

---

## 📱 跨平台支持与宿主接入

| 平台 / 框架 | 底层图形 API | 原生产物 / 包 | 状态 |
| :--- | :--- | :--- | :--- |
| **iOS**（真机 & 模拟器） | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | 双架构动态 Framework 打包脚本就绪（`cargo xtask package-ios`） |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | 独立 Gradle Library 与 JNI 视图就绪（需本机 Android NDK/SDK） |
| **React Native / Expo** | **Metal / Vulkan**（原生独立帧循环） | [`@voxlet/react-native`](./packages/react-native) (`<VoxletView />`) | TS 包与 Expo Fabric 原生桥已通过构建 |
| **Web 浏览器** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) + [`apps/studio`](./apps/studio) | `pnpm run build:ts` 全量编译通过 |
| **macOS / Windows / Linux** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) (`voxlet`) | **已在 macOS Metal 完成全部功能实跑与验证** |

---

## ⚡ 快速校验与构建

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm run build:ts
```

## 📄 开源协议

**引擎源码**（`crates/*`、`packages/*`、`native/*`、`apps/studio/*`、`xtask/*`）采用双协议授权：
1. **[GNU AGPL-3.0](./LICENSE)** — 免费用于开源项目（含 Web/SaaS/网络服务），但必须按 AGPL-3.0 协议完整开源衍生源码。
2. **[商业授权](./COMMERCIAL_LICENSE.md)** — 如需闭源商用、豁免 AGPL-3.0 开源义务，请私聊作者 GitHub **`@zhangjiadi225`** 获取书面授权。

**所有视觉资源与示例素材**（`examples/packs/*`、`examples/scenes/*`、`examples/factory/*`、`docs/media/*` 及 GitHub Pages 在线演示站）**全部严格仅限非商用**，不包含在引擎商业授权范围内。第三方素材来源与署名详见各目录 `NOTICE.md`。
