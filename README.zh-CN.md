# Voxlet

**Voxlet 是一款制作互动角色和场景的开源引擎。** 从像素画、精灵表或三维模型开始，做出一个能在网页、手机和桌面上复用的角色。应用或 AI 智能体可以实时控制角色动作、镜头和粒子特效。

[**试玩作品**](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh) · [**打开创作台**][studio] · [**桌面应用**](apps/desktop-pet/README.md#start-locally) · [**快速接入**](#快速开始) · [官网](https://zhangjiadi225.github.io/voxlet/) · [文档](docs/README.md) · [English](README.md)

[![汴河两岸商铺林立，漕船正驶向人群熙攘的虹桥](https://zhangjiadi225.github.io/voxlet/playground/playground/bianhe-particles.png)][qingming]

**[清明上河图 · 汴河行旅][qingming]** · 40 秒实时巡游 · 需支持 WebGPU（网页图形接口） · [素材仅限非商用](showcase/scenes/qingming-living-scroll/NOTICE.md)

点图进入长卷，试着把镜头移到虹桥，再切到夜景。[画里的 103 个人物](showcase/scenes/qingming-living-scroll/README.md)按各自的节奏活动。船工降桅时，桥上有人探身张望，岸边的行人还在赶路。

[studio]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&studio=featured-anime
[qingming]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=qingming
[flight]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=particle
[spirits]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=qingqiu&spirit=lake
[city]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=isometric

## 一份角色文件，两个应用

长卷里的人物按分镜行动。[星桥信使](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=anime)还会回应你的操作。网页和桌面应用都从 [`starbridge.vxc`](apps/studio/art/featured/README.md) 加载她的模型和动作，各自决定她下一步做什么。

**在网页里点「提灯」，她就举起灯笼。** 想让火花晚半秒出现？打开 [Studio（创作台）][studio]，选「创作 → 打开原作分镜」。在[《掌灯人》的独立副本](docs/studio/showcases.md)中，把第一项的「触发时间 (ms)」从 `650` 改成 `1150`，再点「播放」。

**在桌面上轻点她，她会和你打招呼。** 打开 [Voxlet Desktop Pet（桌面伙伴）](apps/desktop-pet/README.md#living-on-the-desktop)，她会看向鼠标，还会按自己的作息散步、打盹。你在创作台里改的分镜不会影响她的日常。

你还可以[把自己的 AI 智能体接入桌面应用](apps/desktop-pet/README.md#pair-an-external-agent)。试着说「给她建一间书屋，窗边放条长凳，门外通向花园」。在桌面上预览并确认保存后，再请它「让她坐到窗边」。

## 快速开始

先做一颗只有两帧动画的小星星，再用同一份文件在桌面和网页上播放。需要 React 18 及以上版本、Node.js 18 及以上版本、npm 和 curl。确保网站根路径能访问项目 `public/` 目录里的文件。首次运行 `voxlet` 时会下载并缓存对应版本的命令行工具。

```sh
npm install --save-exact @voxlet/web
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
```

**在桌面上试播。** 把 `public/actor.vxc` 拖进[桌面伙伴](apps/desktop-pet/README.md#imported-bundles-and-compatibility)，就能看到星星，原来的伙伴和存档会保留。播放文件需要 Voxlet 的 WebAssembly（网页运行模块）播放器和 WebGPU。

**嵌入网页。** 把下面的组件放进页面，用支持 WebGPU 的浏览器打开。试着修改 `star.json` 里的调色板，再执行最后两条命令并刷新页面。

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

**让星星散开再重组。** 「日蚀」是 Voxlet 1.3.0 提供的[八种角色粒子动画](docs/EFFECTS.md#particle-animation-on-a-single-actor)之一。在 `Star` 函数外定义这条指令，给 `<VoxletStage>` 加上 `packet={eclipse}` 属性。场景加载后，这段动画会持续九秒。

```ts
const eclipse = {
  cmd: 'playActorParticles', actor_id: 'hero_sprite',
  motion: 'eclipse', duration_ms: 9000,
} as const;
```

换用自己的场景时，运行 `npx voxlet inspect public/actor.vxc --summary --json` 查找角色标识。也可以打开[流光蝶][flight]，选「日蚀」，把进度拖到 42%，看蝶翼上的粒子汇成吸积盘。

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

## 让智能体指挥角色

智能体可以用 [Voxlet Craft（角色与场景创作技能）](skills/voxlet-craft/SKILL.md) 修改[源稿](docs/AUTHORING.md)里的部件和动作。场景运行时，智能体也可以[查询角色能做什么、发出指令、检查执行结果](docs/AGENT_RUNTIME.md)。在[双人接力示例](packages/web/examples/agent-runtime/)里，两个智能体各自操控一个角色。你可以录下一局，回到创作台重放。

## 性能

Voxlet 用 Rust 编写，通过 `wgpu`（跨平台图形库）实时绘制像素、体素和粒子。

[青丘九尾](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=qingqiu)开尾时，[关节带动原有粒子](docs/ARCHITECTURE.md#粒子原型与动作)，局部形变只记录受影响的粒子及其偏移。包括[万灵泽][spirits]在内的 12 个场景共享相同的数据块后，文件总大小从 46.59 MiB 降到 37.31 MiB，[节省 19.9% 的存储空间](docs/BENCHMARK_REPORT.zh-CN.md#场景共享存储)。

使用 Voxlet 1.3.0，在 Apple M4 上通过 Metal（苹果图形接口）以 1280×720 原尺寸绘制。每轮同步测量 150 帧，各项耗时取三轮结果的中位数。下表是**离屏渲染**数据，不含试玩页的演出控制和浏览器上屏过程。

| 场景 | 场景文件大小 | 末帧活跃表面粒子数 | 帧耗时中位数 | 帧耗时第 95 百分位 |
| --- | ---: | ---: | ---: | ---: |
| [流光蝶][flight] | 1.24 MiB | 49,838 | 1.48 毫秒 | 1.83 毫秒 |
| [垂直都市][city] | 5.99 MiB | 650,000 | 7.45 毫秒 | 8.33 毫秒 |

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

引擎、开发包、应用和[官方示例](examples/)采用 [MIT 协议](LICENSE)。[`showcase/`](showcase/NOTICE.md) 中的社区素材（含[《清明上河图》][qingming]）**严格仅限非商用**。
