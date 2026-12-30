# Voxlet

**Voxlet 把精灵表和三维模型变成可交互的角色与场景。** 在网页、iOS、Android 和桌面上，应用或智能体都能控制同一个角色。引擎用 Rust 编写，通过 `wgpu`（跨平台图形库）实时绘制像素、体素和粒子。

[**试玩作品**](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh) · [**编辑场景**](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&studio=style-particle) · [**桌面应用**](apps/desktop-pet/README.md#start-locally) · [**快速接入**](#快速开始) · [官网](https://zhangjiadi225.github.io/voxlet/) · [文档](docs/README.md) · [English](README.md)

[![汴河两岸商铺林立，漕船正驶向人群熙攘的虹桥](https://zhangjiadi225.github.io/voxlet/playground/playground/bianhe-particles.png)][qingming]

**[清明上河图 · 汴河行旅][qingming]** · 40 秒实时巡游 · 需支持 WebGPU（网页图形接口） · [素材仅限非商用](showcase/scenes/qingming-living-scroll/NOTICE.md)

[qingming]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=qingming
[flight]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=particle
[spirits]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=qingqiu&spirit=lake
[city]: https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&show=isometric

## 用 Voxlet 能做什么

- **互动长卷。** 从虹桥逛到码头，再切到夜景。[《清明上河图》](showcase/scenes/qingming-living-scroll/README.md)里有 103 个人物。船工降桅时，桥上有人探身观望，岸边有人赶路。
- **应用里的角色与场景。** 在 [Studio（创作台）](docs/studio/README.md)里编排[垂直都市][city]的列车跟拍镜头。应用还可以让正在运动的角色散成粒子，再聚回原形。引擎提供[八种角色粒子动画](docs/EFFECTS.md#particle-animation-on-a-single-actor)。
- **桌面伙伴。** [Voxlet Desktop Pet](apps/desktop-pet/README.md) 让星桥信使住在透明置顶窗口里。她会看向鼠标、回应轻点、在桌面散步。你可以自己布置房间，也可以[让外部智能体设计](apps/desktop-pet/README.md#create-an-original-world)，预览并确认后再存到本机。

## 什么时候选 Voxlet

**想让同一个角色在不同应用里有不同反应时，选 Voxlet。** 点网页版[星桥信使](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=anime)的「提灯」，她就举起灯笼。桌面应用加载[同一份角色文件](apps/studio/art/featured/README.md)，根据鼠标位置和她的作息安排动作。[源稿](docs/AUTHORING.md)保留部件和动作，各端加载 `.vxc` 场景文件，按角色发送指令。

| 项目 | 什么时候优先选它 | 选 Voxlet 有什么取舍 |
| --- | --- | --- |
| [Agent Sprite Forge](https://github.com/0x0funky/agent-sprite-forge/blob/main/README.zh-CN.md) | 从提示词或参考图生成成套的二维动作、装备和地图，导出 Godot 素材或[可玩的单页游戏](https://github.com/0x0funky/agent-sprite-forge/blob/main/docs/playable-games.md)。 | 精细原画由画师或外部模型提供。可以[导入 Forge 的等格精灵表](docs/CLI.md#2-voxlet-dissect-sprite)播放动作。要独立控制灯笼，还需拆出部件、设置挂点。 |
| [Three.js](https://github.com/mrdoob/three.js) | 直接加载 [glTF 三维模型](https://threejs.org/docs/pages/GLTFLoader.html)，自定义材质和光照，或需要[兼顾 WebGL 2 浏览器](https://threejs.org/docs/pages/WebGPURenderer.html)。 | 先把模型[转换成体素或表面粒子](docs/CLI.md#6-voxlet-bake-mesh)，再与二维角色同场播放。网页端需要 WebGPU。 |
| [Babylon.js](https://www.babylonjs.com/) | 开发三维游戏，需要[物理插件](https://doc.babylonjs.com/features/featuresDeepDive/physics/)处理碰撞、用场景检查器调试关卡。 | 游戏规则由应用决定。Voxlet 接收指令，处理角色动作、装备、镜头和[特效时间线](docs/EFFECTS.md)。 |

**智能体能接手改稿，也能现场指挥。** 用 [Voxlet Craft（角色与场景创作技能）](skills/voxlet-craft/SKILL.md)修改已有角色，或让[智能体接入正在运行的场景](docs/AGENT_RUNTIME.md)。在[双席接力示例](packages/web/examples/agent-runtime/)里，两个智能体各自操控一个角色，查询动作、发出指令，再检查结果。你可以录下一局，回到 Studio 重放。

**一套造型可以承载多个动作。** [青丘九尾](https://zhangjiadi225.github.io/voxlet/playground/?lang=zh&work=qingqiu)开尾时，[关节带动原有粒子](docs/ARCHITECTURE.md#粒子原型与动作)，局部形变只记录受影响的粒子及其偏移。不同场景也能共享相同的数据块。包括[万灵泽][spirits]在内的 12 个场景从 46.59 MiB 降到 37.31 MiB，[节省 19.9% 的文件存储空间](docs/BENCHMARK_REPORT.zh-CN.md#场景共享存储)。

## 快速开始

在 React 18 及以上版本的项目里制作一颗两帧动画的小星星。确保网站根路径能访问 `public/` 里的文件，并准备好 Node.js 18 及以上版本、npm 和 curl。首次运行 `voxlet` 时会下载并缓存对应版本的命令行工具。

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

**让星星播放粒子动画（Voxlet 1.3.0 及以上）。** 在 `Star` 函数外定义这条指令，给 `<VoxletStage>` 加上 `packet={eclipse}` 属性。场景加载后，星星会在九秒内散开再重组。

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

引擎、开发包、应用和[官方示例](examples/)采用 [MIT 协议](LICENSE)。[`showcase/`](showcase/NOTICE.md) 中的社区素材（含[《清明上河图》][qingming]）**严格仅限非商用**。
