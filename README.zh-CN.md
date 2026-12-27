<div align="center">

# VOXLET

**跨端 Rust + `wgpu` 混合像素与微体素渲染引擎及资产编译器。**

[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/wgpu-24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![WebGPU](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![React Native](https://img.shields.io/badge/React_Native-Expo_%2F_Fabric-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![License](https://img.shields.io/badge/License-MIT-10B981)](./LICENSE)

**[English](./README.md)** · **简体中文** · **[项目愿景](./docs/VISION.zh-CN.md)** · **[创作工作流](./docs/AUTHORING.md)** · **[性能报告](./docs/BENCHMARK_REPORT.zh-CN.md)** · **[在线 Studio](https://zhangjiadi225.github.io/voxlet/)**

</div>

---

## 项目简介

Voxlet 将 2D 精灵、分层切图、短视频与 3D 网格确定性地编译为紧凑的 `.vxc` / `.vxpack` 资产包，并通过同一套 **Rust + `wgpu`** 运行时一致地运行在 **WebGPU、iOS Metal、Android Vulkan、React Native 与无头高清视频导出**中。

- **混合渲染内核（`voxlet-gpu`）**：在可随机寻址的分块 `.vxc` v5/v6 容器（v5 分块基础 + 能力门控 v6 骨骼/视角驱动、稀疏形变与离散外观扩展）内统一承载无损 RGBA8 / 256 色 Indexed-Delta 2D/2.5D 精灵（`StepHold` 零形变）、3D `8×8×8` 稀疏 PBR 微体素外表面、4 骨骼蒙皮 3D 表面粒子壳（2-Pass EWA）、Oklab 跨形态粒子变形与按需 GPU 粒子发射器，并配有独立的原生分辨率 `.vxvideo` / `.vxasset` 媒体渲染路径。
- **确定性资产编译器（`voxlet-compiler`）**：支持精灵表、视频、RGBA 分层、零生图 ASCII 点阵及 `.glb` / `.vrm` / `.obj` 网格输入，自动完成去背去溢色、调色板锁定、锚点防抖对齐与循环裁切。
- **可编辑实体系统（`voxlet-authoring`）**：围绕单一版本化 `entity.json`（v2–v4）同时维护 2D 像素层与 3D 表面粒子，支持独立关节关键帧轨道、参数/视角驱动、稀疏表面形变、多视角校准、隔离回放取证、规则守卫试改与视觉审批闭环。
- **CLI 与 Agent 工具链（`voxlet-cli`）**：内置 18 个统一注册子命令、原生 stdio JSON-RPC 2.0 MCP 服务（`voxlet mcp`）、语义场景诊断（`voxlet inspect`）、结构与空间校验（`voxlet check`）、无头 GPU 质检（`voxlet render-qa`）与确定性视频导出（`voxlet render-video`）。

---

## 用智能体指挥实时角色

从[双席接力示例](packages/web/examples/agent-runtime/)开始。人在网页上指定下一轮发起方，两个本地策略分别提交动作，Voxlet 负责移动、播放和绘制。参见[源码构建与智能体接入](docs/AGENT_RUNTIME.md)、[动作与时间轴](docs/ANIMATION.md)、[原生特效](docs/EFFECTS.md)和[精灵图切分](docs/SPRITE_PLAN.md)。示例需要带编译器的网页开发版本。

## 快速开始

### 通过 npm 安装（无需安装 Rust）

```bash
# Web / Electron / Tauri（内置精简纯渲染 WebGPU WASM，约 435 KiB gzip）
pnpm add @voxlet/web

# React Native / Expo（自动通过 optionalDependencies 安装离线原生包）
pnpm add @voxlet/react-native

# 资产编译与 MCP CLI（自动匹配平台预编译二进制）
npx @voxlet/cli --help
```

### 在 Web 或 React Native 中嵌入

```tsx
import { VoxletStage } from '@voxlet/web';

export function AvatarStage() {
  return (
    <VoxletStage
      bundleUrl="/scene.vxc"
      pixelUpscale={2}
      transparent
      packet={{ cmd: 'playActorClip', actor_id: 'hero', clip_id: 'idle' }}
    />
  );
}
```

```tsx
import { VoxletView } from '@voxlet/react-native';

export function NativeAvatar() {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///path/to/scene.vxc"
      transparent
      packet={{ cmd: 'playActorClip', actor_id: 'hero', clip_id: 'idle' }}
    />
  );
}
```

### 接入 MCP Server

```json
{
  "mcpServers": {
    "voxlet": {
      "command": "npx",
      "args": ["-y", "@voxlet/cli", "mcp"]
    }
  }
}
```

---

## 常用 CLI 与创作工作流

```bash
# 1. L0 零生图：直接由声明式 ASCII 点阵编译动画精灵
voxlet schema pixel-grid --example > pet.json
voxlet craft-pixel pet.json --out-vxc target/pet.vxc

# 2. L1 2D 精灵表或视频转 256 色 Indexed-Delta 精灵包
voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc target/hero.vxc
voxlet dissect-video walk.mp4 --fps 24 --auto-loop --out-vxc target/walker.vxc

# 3. L3 3D 网格（.glb / .vrm / .obj）烘焙为稀疏微体素或表面粒子壳
voxlet bake-mesh model.glb --representation surfel --resolution 256 --out-vxc target/model.vxc

# 4. 构建、查询与编辑版本化 v2–v4 实体（详见 docs/AUTHORING.md）
voxlet entity build examples/authoring/inspector/entity.json --out target/inspector \
  --checks examples/authoring/inspector/checks.json

# 5. 校验、空间检视、无头 GPU 质检与高清视频导出
voxlet check target/hero.vxc
voxlet inspect target/hero.vxc --summary --json
voxlet render-qa target/hero.vxc --out target/qa --sprite-qa
voxlet render-video target/hero.vxc --out target/hero.mp4 --fps 30 --duration-ms 3000
```

运行 `voxlet --help` 或 `voxlet <command> --help` 查看全部 18 个子命令与 JSON 模板。

---

## 仓库目录结构

核心引擎、对外发布的 SDK 与 MIT 示例与下游应用及非商用展示资源严格隔离（单向依赖 `apps/* → packages/* → crates/*`）：

| 目录 | 职责 | 协议 |
| :--- | :--- | :--- |
| `crates/` | Rust 核心库与 CLI（`voxlet-format`、`sim`、`gpu`、`compiler`、`authoring`、`ffi`、`cli`） | MIT |
| `packages/` | 对外发布的 npm SDK（`@voxlet/protocol`、`web`、`react-native`、`cli`、`native-*`、`cli-platforms/*`） | MIT |
| `native/` | iOS Swift（`VoxletKit.xcframework`）与 Android Kotlin/JNI（`voxlet.aar`）原生桥接 | MIT |
| `xtask/` | 跨平台构建与发包脚本（`package-{web,ios,android,cli,npm}`） | MIT |
| `examples/` | 轻量 MIT 官方示例与测试夹具（`voxbot-*`、`shanhai-dex`、`inspector`、`flex`、`vessel`、`bust`） | MIT |
| `apps/studio/` | 独立 WebGPU 工作台与在线演示站（`@voxlet/studio`） | MIT |
| `apps/desktop-pet/` | 独立 Tauri v2 透明桌面伴侣宿主（`@voxlet/desktop-pet`） | MIT |
| `showcase/` | 非商用第三方展示场景、资产包与压测脚本（见 [`showcase/NOTICE.md`](./showcase/NOTICE.md)） | 仅限非商用 |

---

## 跨平台支持与基准性能

| 目标平台 | 图形后端 | 包 / 原生壳 | 状态 |
| :--- | :--- | :--- | :--- |
| **桌面端 / CLI** | Metal · Vulkan · DX12 | [`crates/voxlet-cli`](./crates/voxlet-cli) | 已在 macOS Metal 完成端到端验证 |
| **Web 浏览器** | WebGPU (`wasm32`) | [`@voxlet/web`](./packages/web) | 内置 WASM，依赖浏览器 WebGPU |
| **React Native / Expo** | Metal · Vulkan | [`@voxlet/react-native`](./packages/react-native) | TS 封装与原生桥就绪 |
| **iOS / Android** | Metal · Vulkan | [`native/ios`](./native/ios)、[`native/android`](./native/android) | `xtask` 打包脚本就绪 |

**Apple M4** 严格同步 Metal 实测（每帧 `wgpu::Maintain::Wait`，完整方法与数据见 [`docs/BENCHMARK_REPORT.zh-CN.md`](./docs/BENCHMARK_REPORT.zh-CN.md)）：

| 测试负载 | 分辨率 (`upscale`) | CPU 模拟 (`p50`) | 同步总帧耗时 (`p50`) | 帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: |
| 真彩 2D 精灵（1 角色） | `520×520` (`1×`) | `0.002 ms` | `1.631 ms` | **613 FPS** |
| `128³` 稀疏微体素外壳（6.6 万体素） | `520×520` (`1×`) | `0.001 ms` | `3.145 ms` | **318 FPS** |
| 宏观体素场景（68 角色，607 动态块） | `1920×1080` (`2×`) | `0.173 ms` | `3.423 ms` | **292 FPS** |
| 宏观体素满卷规模（820 角色，7,214 动态块） | `1920×1080` (`2×`) | `1.181 ms` | `9.074 ms` | **110 FPS** |

---

## 本地开发与构建

```bash
# 核心引擎与 SDK 校验（Rust clippy + 全工作区测试 + 核心 TS 包构建）
pnpm run check

# 独立应用构建（Studio 与 Desktop Pet）
pnpm run build:apps

# 独立启动 Studio 工作台
pnpm --filter @voxlet/studio run build:wasm
pnpm --filter @voxlet/studio run playground

# 启动桌面宠物开发预览
pnpm --filter @voxlet/desktop-pet dev
```

延伸文档：
- [`docs/VISION.zh-CN.md`](./docs/VISION.zh-CN.md) — 项目愿景与 L0–L4 分级边界
- [`docs/AUTHORING.md`](./docs/AUTHORING.md) — 可编辑 2D/3D 实体工作流与跨端会话
- [`docs/AUTHORING_CAPACITY.md`](./docs/AUTHORING_CAPACITY.md) — 增量编译与容量压测说明
- [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) 与 [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) — Agent 使用与资产制作技能文档

---

## 开源协议

引擎源码（`crates/`、`packages/`、`native/`、`apps/`、`xtask/`）与 `examples/` 采用 **[MIT 协议](./LICENSE)**。

[`showcase/`](./showcase/NOTICE.md) 中的第三方/社区展示素材（以及 `docs/media/deepseek-whale-*`、`docs/media/qingming-*` 渲染预览图）**严格仅限非商用**，不包含在 MIT 协议授权范围内。
