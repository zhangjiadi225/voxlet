# Voxlet

**用像素、体素和粒子搭建实时互动的场景。** 在 Studio（创作台）里编排角色动作，再从网页或移动应用中控制姿态、特效和镜头。引擎用 Rust 编写，通过 `wgpu`（跨平台图形库）绘制画面。

[**试玩作品**](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh) · [**编辑场景**](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&studio=style-particle) · [**快速接入**](#快速开始) · [官网](https://zhangjiadi225.github.io/voxlet/) · [文档](docs/README.md) · [English](README.md)

| [![蓝金色粒子组成的蝶翼][wings]][flight] | [<picture><source media="(prefers-color-scheme: dark)" srcset="https://zhangjiadi225.github.io/voxlet/playground/playground/featured-qingqiu-lake.png"><img src="https://zhangjiadi225.github.io/voxlet/playground/playground/featured-qingqiu.png" alt="万灵泽中的九尾与神兽"></picture>][spirits] | [![霓虹灯下的港口与铁路桥][port]][city] |
| :---: | :---: | :---: |
| [**流光蝶**][flight]<br>看蝶翼坍缩成盘，再聚拢成形 | [**万灵泽**][spirits]<br>看十只幼兽依次进化 | [**垂直都市**][city]<br>跟着列车穿过雨夜港口 |

点图进入实时演出。浏览器需支持 **WebGPU**（网页图形接口）。如果系统开启了「减少动态效果」，点金色播放按钮即可开始。[查看五件作品和《清明上河图》的玩法](docs/studio/README.md)。

[flight]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=particle
[spirits]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=qingqiu&spirit=lake
[city]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=isometric
[wings]: https://zhangjiadi225.github.io/voxlet/playground/playground/featured-particle.png
[port]: https://zhangjiadi225.github.io/voxlet/playground/playground/featured-isometric.png

## 快速开始

在 React 18 及以上版本的项目里制作一颗两帧动画的小星星。确保网站根路径能访问 `public/` 里的文件，并准备好 Node.js 18 及以上版本、npm 和 curl。首次运行 CLI（命令行工具）时会下载并缓存匹配的桌面程序。

```sh
npm install --save-exact @voxlet/web
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
```

把下面的组件放进页面，用支持 WebGPU 的浏览器打开。试着修改 `star.json` 里的调色板，再执行最后两条命令并刷新页面。

```tsx
import { VoxletStage } from '@voxlet/web';

export function Star() {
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

**让星星播放粒子动画（Voxlet 1.3.0 及以上）。** 在 `Star` 函数外定义这条指令，给 `<VoxletStage>` 加上 `packet={eclipse}` 属性。场景加载后，星星会在九秒内散开再重组。

```ts
const eclipse = {
  cmd: 'playActorParticles', actor_id: 'hero_sprite',
  motion: 'eclipse', duration_ms: 9000,
} as const;
```

换用自己的场景时，运行 `npx voxlet inspect public/actor.vxc --summary --json` 查找角色标识。[查看八种粒子动画](docs/EFFECTS.md#particle-animation-on-a-single-actor)。

<details>
<summary>已有精灵表时怎样接入</summary>

如果 `sheet.png` 有四列两行，上排待机、下排行走，安装后可以用下面的命令替换星星示例的制作步骤。组件和场景地址保持不变。

```sh
npx voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
npx voxlet render-qa public/actor.vxc --out qa --sprite-qa
```

分享场景前请检查实际渲染的画面。保留原画和[可编辑源稿](docs/AUTHORING.md)，方便日后修改。

</details>

## 引擎能力

- **混合渲染。** 把二维像素角色、体素世界和[三维网格采样出的表面粒子](docs/CLI.md#6-voxlet-bake-mesh)放在同一场景。
- **粒子动画。** 在[流光蝶][flight]里选择「日蚀」，把进度拖到 42% 看吸积盘。渲染器按角色当前姿态采样。
- **分层与关节。** [青丘九尾](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=qingqiu)的尾巴依次展开。尾根带动尾尖，局部形变只记录发生位移的点。
- **复用与增量更新。** [万灵泽][spirits]和单只神兽的场景共用素材分块。[渲染器](docs/ARCHITECTURE.md#粒子原型与动作)会跳过未变化的姿态参数。
- **演出编排。** [垂直都市][city]里的火星随车轮触轨迸出。用[特效轨道](docs/EFFECTS.md)把天气和挂在关节上的特效与镜头同步。
- **智能体协作。** 通过[命令行](docs/CLI.md)或 MCP（智能体调用工具的协议）检查角色、试改并核对结果。[双席接力示例](packages/web/examples/agent-runtime/)展示两个智能体怎样分别控制角色。

## 性能

使用 Voxlet 1.3.0，在 Apple M4 上通过 Metal（苹果图形接口）以 1280×720 原尺寸绘制。每轮同步测量 150 帧，各项耗时取三轮结果的中位数。下表是**离屏渲染**数据，不含试玩页的演出控制和浏览器上屏过程。

| 场景 | 场景文件大小 | 末帧活跃表面粒子数 | 帧耗时中位数 | 帧耗时第 95 百分位 |
| --- | ---: | ---: | ---: | ---: |
| 流光蝶 | 1.24 MiB | 49,838 | 1.48 毫秒 | 1.83 毫秒 |
| 垂直都市 | 5.99 MiB | 650,000 | 7.45 毫秒 | 8.33 毫秒 |

[复测方法与原始读数](docs/BENCHMARK_REPORT.zh-CN.md#voxlet-130) · [查看实时播放数据](docs/AGENT_RUNTIME.md#inspect-performance)

## 接入包与文档

每个应用按平台和用途选一个包。播放器会自动安装共享协议包。

| 平台 | 仅播放 | 编译并播放 |
| --- | --- | --- |
| 支持 WebGPU 的 React 网页 | [`@voxlet/web`](packages/web/README.md) | [`@voxlet/web-full`](packages/web/README.web-full.md) |
| 使用 Expo 模块的 React Native 应用 | [`@voxlet/react-native-player`](packages/react-native/README.player.md) | [`@voxlet/react-native`](packages/react-native/README.md) |

只在浏览器里编译素材时用 [`@voxlet/compiler`](packages/web/README.compiler.md)。批量转换和检查用 [`@voxlet/cli`](packages/cli/README.md)。指令与事件的 TypeScript 类型见 [`@voxlet/protocol`](packages/protocol/README.md)。

### 兼容性

命令行工具、播放器和原生库按同一版本选用。星星示例从 [1.2.0](https://github.com/zhangjiadi225/voxlet/releases/tag/v1.2.0) 起可用，单角色粒子动画需要 [1.3.0](CHANGELOG.md#130) 及以上版本。同一主版本内，新版能读取已有源稿、工程、素材包和场景。使用新能力的场景可能需要更新播放器。详见[兼容性约定](docs/ARCHITECTURE.md#兼容性约定)。

### 平台验证范围

网页实时播放需要 WebGPU。iOS 和 Android 构建时会下载并校验[对应版本的原生库](docs/INTEGRATION.md#native-distribution)。[构建检查](.github/workflows/ci.yml)覆盖桌面、网页和移动端。这里尚无手机真机帧耗时和持续负载下的温度数据。

[官方示例](examples/README.md) · [平台接入](docs/INTEGRATION.md) · [工作台工程与导出](docs/studio/export.md) · [智能体控制](docs/AGENT_RUNTIME.md) · [引擎架构](docs/ARCHITECTURE.md)

<details>
<summary>源稿、开发与智能体配置</summary>

- 保留 `entity.json` 和 `checks.json` 供后续编辑。`.vxpack` 是可复用的素材包，`.vxc` 用于播放，`.voxlet.zip` 可恢复创作台工程。
- 在仓库根目录运行 `pnpm run check` 检查引擎和开发包，运行 `pnpm run build:apps` 构建独立应用。
- `npx voxlet mcp` 启动项目内的工具服务。可选的 [`setup`](docs/CLI.md#npm-launcher-management) 会全局安装命令行工具、链接技能并写入客户端配置。普通播放和转换无需这一步。参见[智能体创作试验与局限](docs/AGENT_BENCHMARK.md)。

</details>

### 开源协议

引擎、开发包、应用和[官方示例](examples/)采用 [MIT 协议](LICENSE)。[`showcase/`](showcase/NOTICE.md) 中的社区素材（含[《清明上河图》](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=qingming)）**严格仅限非商用**。
