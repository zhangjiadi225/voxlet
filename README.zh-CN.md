# Voxlet

**把精灵表、像素画和三维网格编译成可播放的场景。** 应用加载 `.vxc` 文件，就能用自己的代码控制角色。引擎用 Rust 编写，通过 `wgpu`（跨平台图形库）绘制画面。保留原画和制作配方，后续就能继续改。

[English](README.md) · **简体中文** · [官方示例](examples/README.md) · [文档导航](docs/README.md) · [性能报告](docs/BENCHMARK_REPORT.zh-CN.md) · [官网](https://zhangjiadi225.github.io/voxlet/) · [试玩](https://zhangjiadi225.github.io/voxlet/playground/#gallery)

如果你手头已有精灵表，想把角色放进应用，用代码控制动作、换装和粒子效果，或把三维模型转成交互式体素场景，可以从下面的示例开始。也可以用脚本或可选的智能体工具批量制作、修改和检查素材。

主要想手绘像素画，可以考虑 Aseprite。要开发完整游戏，可以考虑 Godot。需要通用的网页三维渲染，可以考虑 Three.js。

## 快速开始

### 在 React 网页里播放一个角色

在已有的 React 18 及以上版本项目中操作，确保 `public/` 下的文件能从网站根路径访问。需要 Node.js 18 及以上版本、npm 和 curl。第一次运行 CLI（命令行工具）时会下载并缓存匹配的桌面程序。下面的安装只给当前项目添加依赖，智能体配置保持不变。

```sh
npm install --save-exact @voxlet/web
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
```

把下面的组件放进页面，用支持 WebGPU（浏览器图形接口）的浏览器打开，就能看到一颗用两帧动画绘制的星星。修改 `star.json` 里的颜色，重新执行最后两条命令并刷新页面，即可看到变化。

```tsx
import { VoxletStage } from '@voxlet/web';

export function Avatar() {
  return (
    <VoxletStage
      bundleUrl="/actor.vxc"
      style={{ width: 240, height: 240 }}
      transparent
      fallback={<span>场景暂时无法加载</span>}
    />
  );
}
```

**已经有精灵表？** 如果 `sheet.png` 有四列两行，上排待机、下排行走，安装后可用下面三条命令替换星星示例。组件继续使用同一个地址。

```sh
npx voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
npx voxlet inspect public/actor.vxc --summary --json
```

检查结果里的 `actors` 列出角色和可用动作，`quick_embed.host_packet_example` 给出一条[播放指令](packages/protocol/src/index.ts)。示例里可能包含本地文件路径，网页地址仍用 `/actor.vxc`。交付场景前还要运行 `npx voxlet render-qa public/actor.vxc --out qa --sprite-qa`，查看实际绘制的画面。

### 选择接入包

每个应用按需求选一列。合并版可在应用内生成素材，两种版本都会安装共享协议包。

| 应用 | 仅播放 | 生成并播放 |
| --- | --- | --- |
| React 网页 | `@voxlet/web` | `@voxlet/web-full` |
| 带 Expo 模块的 React Native 应用 | `@voxlet/react-native-player` | `@voxlet/react-native` |

网页只需生成素材时，用 `@voxlet/compiler`。移动端用 `<VoxletView bundleUri={uri} style={{ width: 240, height: 240 }} />` 加载本地文件。原生构建时从 [GitHub Releases](https://github.com/zhangjiadi225/voxlet/releases) 获取匹配的库，按 npm 包内记录的摘要校验。Swift、Kotlin 接入和离线构建见[原生分发与缓存](docs/INTEGRATION.md#native-distribution)。

## 应该保留哪些文件

| 文件 | 用途 |
| --- | --- |
| `entity.json` | 继续修改角色的部件、画稿和动作 |
| `checks.json` | 随源稿保留编辑约束和验收规则 |
| `.vxpack` | 编译其他场景时复用其中的素材 |
| `.vxc` | 应用里的播放器直接加载这个场景 |
| `.voxlet.zip` | 用 Studio（网页工作台）恢复工程里的素材、编辑状态和分镜 |

## 兼容性

[已发布的 1.2.0](https://github.com/zhangjiadi225/voxlet/releases/tag/v1.2.0) 是兼容起点，可以运行上面的快速示例。当前源码正在准备 [1.3.0](CHANGELOG.md)，新增的 `voxlet --version`、`schema entity-source`、单角色粒子动画和 wgpu 31 尚未包含在 1.2.0 安装包中。

命令行工具、播放器和开发包按同一个项目版本选用。同一主版本内，新工具必须能打开已有源稿和 Studio 工程，新编译器必须能读取已有资产包，新播放器必须能直接加载已有场景。使用新能力的场景可能需要更新播放器。破坏兼容性的改动须升级主版本并提供[迁移路径](docs/ARCHITECTURE.md#兼容性约定)。

## 平台验证范围

[基线版本的发布任务](https://github.com/zhangjiadi225/voxlet/actions/runs/52316094457)在升级 wgpu 前完成了下列平台的构建。[CI（持续集成）流程](.github/workflows/ci.yml)配置了 Linux 测试、Windows、iOS、Android 和网页目标的 Rust 编译检查、接入层测试和应用构建。这些检查无法说明设备的实际播放表现。

| 目标 | 已有记录 | 仍缺少的证据 |
| --- | --- | --- |
| 桌面命令行 | macOS、Linux 和 Windows 构建成功。Apple M4 的 Metal 图形后端有[离屏计时](docs/BENCHMARK_REPORT.zh-CN.md) | 缺少同口径的 Vulkan 和 DX12 数据 |
| 网页 | 已构建 WebAssembly（网页运行模块），有 [Studio 播放和导出记录](docs/archive/asset-motion/p0-acceptance.md#工作台实测与修复) | 实时播放依赖 WebGPU，初始化失败时组件可显示替代内容。缺少浏览器实际上屏计时 |
| iOS 与 Android | 已构建 iOS 框架和 Android 原生库，另有[宿主侧检查](docs/archive/asset-motion/p0-acceptance.md#构建与覆盖边界) | 这些记录未测手机真机帧耗时、持续负载和温度变化 |

## 创作与可选工具

- **导入素材。** [切分精灵表](docs/SPRITE_PLAN.md)、[把图片拆成部件](docs/MODEL_PLANES.md)，或用 `npx voxlet bake-mesh model.glb --representation surfel --out-vxc public/model.vxc` 将网格转成表面粒子。视频和导出选项见[命令参考](docs/CLI.md)。
- **修改源稿。** [云端邮差](examples/authoring/airmail/README.md)演示两个角色如何共用一份画稿并独立改色。请随[可编辑工程](docs/AUTHORING.md)保留 `entity.json` 和 `checks.json`。
- **试用工作台。** 在 [Voxlet Studio 创作台](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&studio=style-particle)里[试播案例](docs/studio/showcases.md)，再[保存工程或导出](docs/studio/export.md)。
- **从源码控制角色。** [双席接力示例](packages/web/examples/agent-runtime/)使用带编译器的网页开发版。参见[智能体接入](docs/AGENT_RUNTIME.md)、[动作时序](docs/ANIMATION.md)与[角色粒子动画](docs/EFFECTS.md#particle-animation-on-a-single-actor)。源码中的新功能可能尚未发布。

### 按需接入智能体

在项目里运行 `npx voxlet mcp` 可启动本地 MCP（供智能体调用工具的协议）服务。[自动安装](docs/CLI.md#npm-launcher-management)会**全局安装**命令行工具、链接技能，并把服务写入检测到的 Codex、Claude Code 和 Cursor 客户端配置。可先查看文件路径，再用 `--agent` 指定单个客户端。播放和转换素材都不需要执行 `setup`。

[12 月 29 日的创作交接试验](docs/AGENT_BENCHMARK.md)中，6 个阶段有 3 个超时，两次改色都需要人工介入，部分三维动作检查失败。后续只复测了固定样例，未重跑独立委托。

## 本地开发与构建

[架构说明](docs/ARCHITECTURE.md)介绍引擎、编译器、接入包和应用的职责。另见[项目愿景](docs/VISION.zh-CN.md)、[工作台开发](docs/studio/README.md)和[创作容量](docs/AUTHORING_CAPACITY.md)。

```sh
pnpm run check        # Rust 静态检查和测试，随后构建 TypeScript 接入包
pnpm run build:apps   # 构建独立应用
```

## 开源协议

引擎源码（`crates/`、`packages/`、`native/`、`apps/`、`xtask/`）与 `examples/` 采用 **[MIT 协议](./LICENSE)**。

[`showcase/`](./showcase/NOTICE.md) 中的第三方/社区展示素材（以及 `docs/media/deepseek-whale-*`、`docs/media/qingming-*` 渲染预览图）**严格仅限非商用**，不包含在 MIT 协议授权范围内。
