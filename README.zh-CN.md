<div align="center">

# VOXLET

**用 Rust 和 `wgpu` 构建的跨平台引擎，支持可编辑像素画、粒子动画和三维体素世界。**

[![Rust](https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/wgpu-24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![WebGPU](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![React Native](https://img.shields.io/badge/React_Native-Expo_%2F_Fabric-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![License](https://img.shields.io/badge/License-MIT-10B981)](./LICENSE)

**[English](./README.md)** · **简体中文** · **[项目愿景](./docs/VISION.zh-CN.md)** · **[创作工作流](./docs/AUTHORING.md)** · **[性能报告](./docs/BENCHMARK_REPORT.zh-CN.md)** · **[在线 Studio](https://zhangjiadi225.github.io/voxlet/)**

</div>

---

## 项目简介

你可以在 [Voxlet Studio 创作台](https://zhangjiadi225.github.io/voxlet/) 里动手，也可以让智能体协助创作。把[图片拆成可编辑部件](docs/MODEL_PLANES.md)，让[笔触跟着笔尖显现](docs/MOTION_LINKS.md)，或在[运行中的世界里试改](docs/LIVE_WORLD_EDITS.md)，看过效果再发布。网页、iOS、Android 和离线导出共用同一套播放引擎。

- **看效果。** 在 [Studio](docs/studio/README.md) 试播[官方案例](docs/studio/showcases.md)，把九尾的星冠套到机器人上。可以[保存工程或提取粒子](docs/studio/export.md)。
- **改素材。** [云端邮差](examples/authoring/airmail/README.md)演示两个角色如何共用一份源稿并独立改色。保留 `entity.json` 和检查规则才能继续做部件级编辑。[粒子世界工作流](docs/PARTICLE_WORLDS.md)支持命名分层、无显卡预览和场景版本管理。仅支持 v5 源稿、v3 工作台工程、v6 播放场景和 v6 资产包。
- **接入引擎。** 应用加载 `.vxc` 场景、发送指令并读取执行结果。源稿编译、智能体决策和演示预设可以留在运行时之外。

[文档导航](docs/README.md) · [模块与格式版本](docs/ARCHITECTURE.md) · [官方开源素材](examples/)

## 用智能体指挥实时角色

从[双席接力示例](packages/web/examples/agent-runtime/)开始。人在网页上指定下一轮发起方，两个本地策略分别提交动作，Voxlet 负责移动、播放和绘制。参见[源码构建与智能体接入](docs/AGENT_RUNTIME.md)、[动作与时间轴](docs/ANIMATION.md)、[原生特效](docs/EFFECTS.md)和[精灵图切分](docs/SPRITE_PLAN.md)。示例需要带编译器的网页开发版本。

## 快速开始

### 通过 npm 安装（无需安装 Rust）

```bash
# Web / Electron / Tauri（内置精简纯渲染 WebGPU WASM）
pnpm add @voxlet/web

# React Native / Expo（自动通过 optionalDependencies 安装离线原生包）
pnpm add @voxlet/react-native

# 独立开发工具。嵌入引擎无需安装此包
npx @voxlet/cli --help
```

### 选择引擎包

按应用需要选一列。生成与播放在同一应用内运行时，合并版共用一份引擎。若智能体在服务器上生成，客户端只需播放版。下表列出当前源码的打包目标，新增包随对应版本发布后才可从 npm 安装。

| 接入环境 | 仅播放 | 本地生成并播放 |
| --- | --- | --- |
| 网页 | `@voxlet/web` | `@voxlet/web-full` |
| React Native / Expo | `@voxlet/react-native-player` | `@voxlet/react-native` |
| 原生 iOS | `@voxlet/native-ios-player` | `@voxlet/native-ios` |
| 原生 Android | `@voxlet/native-android-player` | `@voxlet/native-android` |

只需生成的智能体可用 `@voxlet/compiler`。它提供 WebAssembly（可嵌入的二进制模块）和调用接口，省去渲染器、画布和 React 依赖。网页合并版通过 `@voxlet/web-full/wasm` 提供同一套生成接口。移动端跨平台组件自动选择对应原生库，无需额外安装另一列。

引擎分发包只含引擎、接入代码、类型和必要的包信息。Studio 工作台、示例素材、技能、MCP 工具服务和命令行程序独立分发。维护者可用 `pnpm run package:engine` 准备各端引擎，再用 `pnpm run pack:engine` 在 `target/engine-pack/` 检查各压缩包、展开体积和单架构二进制大小。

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

# 4. 构建、查询与编辑版本化 v5 实体（详见 docs/AUTHORING.md）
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

网页和桌面应用通过 SDK（宿主接入组件）调用 Rust 引擎。依赖方向为 `apps/* → packages/* → crates/*`。命令行直接使用 Rust 模块，详见[架构与职责](docs/ARCHITECTURE.md)。

| 目录 | 职责 | 协议 |
| :--- | :--- | :--- |
| `crates/` | Rust 核心库与 CLI（`voxlet-format`、`sim`、`gpu`、`compiler`、`authoring`、`ffi`、`cli`） | MIT |
| `packages/` | 对外发布的 npm SDK（`@voxlet/protocol`、`web`、`react-native`、`cli`、`native-*`、`cli-platforms/*`） | MIT |
| `native/` | iOS Swift（`VoxletKit.xcframework`）与 Android Kotlin/JNI（`voxlet.aar`）原生桥接 | MIT |
| `xtask/` | 跨平台构建与发包脚本（`package-{web,ios,android,cli,npm}`） | MIT |
| `examples/` | 轻量 MIT 官方示例与测试夹具（`airmail`、`voxbot-*`、`shanhai-dex`、`inspector`、`flex`、`vessel`、`bust`） | MIT |
| `apps/studio/` | WebGPU 引擎演示与试用入口（`@voxlet/studio`） | MIT |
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

# 本地开发。首次运行按 docs/studio/README.md 准备网页引擎
pnpm --filter @voxlet/studio dev

# 完整演示库含长卷和拆件预览，需要 FFmpeg 和可用的图形渲染环境
# 脚本使用 VOXLET_BIN 指定的工具，默认按需构建开发版命令行工具
pnpm --filter @voxlet/studio run playground

# 启动桌面宠物开发预览
pnpm --filter @voxlet/desktop-pet dev
```

### 延伸文档

- [`docs/VISION.zh-CN.md`](./docs/VISION.zh-CN.md) — 项目愿景与 L0–L4 分级边界
- [`docs/AUTHORING.md`](./docs/AUTHORING.md) — 可编辑 2D/3D 实体工作流与跨端会话
- [`docs/AUTHORING_CAPACITY.md`](./docs/AUTHORING_CAPACITY.md) — 增量编译与容量压测说明
- [`skills/voxlet-usage/SKILL.md`](./skills/voxlet-usage/SKILL.md) 与 [`skills/voxlet-craft/SKILL.md`](./skills/voxlet-craft/SKILL.md) — Agent 使用与资产制作技能文档

---

## 开源协议

引擎源码（`crates/`、`packages/`、`native/`、`apps/`、`xtask/`）与 `examples/` 采用 **[MIT 协议](./LICENSE)**。

[`showcase/`](./showcase/NOTICE.md) 中的第三方/社区展示素材（以及 `docs/media/deepseek-whale-*`、`docs/media/qingming-*` 渲染预览图）**严格仅限非商用**，不包含在 MIT 协议授权范围内。
