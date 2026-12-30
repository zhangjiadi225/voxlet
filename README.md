# Voxlet

**Build interactive worlds with pixels, voxels and particles.** Animate characters in Studio, then control their poses, effects and cameras from your web or mobile app. Voxlet runs on Rust and `wgpu`.

[**Play the demos**](https://zhangjiadi225.github.io/voxlet/playground/?lang=en) · [**Open Studio**](https://zhangjiadi225.github.io/voxlet/playground/?lang=en&studio=style-particle) · [**Quick start**](#quick-start) · [Website](https://zhangjiadi225.github.io/voxlet/) · [Docs](docs/README.md) · [简体中文](README.zh-CN.md)

| [![A butterfly with blue and gold particle wings][wings]][flight] | [<picture><source media="(prefers-color-scheme: dark)" srcset="https://zhangjiadi225.github.io/voxlet/playground/playground/featured-qingqiu-lake.png"><img src="https://zhangjiadi225.github.io/voxlet/playground/playground/featured-qingqiu.png" alt="Nine Tails and the spirits of Starfall Lake"></picture>][spirits] | [![A neon harbor with a railway bridge][port]][city] |
| :---: | :---: | :---: |
| [**Flight of light**][flight]<br>Watch wings scatter and reform. | [**Starfall Lake**][spirits]<br>See ten creatures transform. | [**Vertical city**][city]<br>Ride the night train. |

Open a scene in a **WebGPU** browser. With reduced motion enabled, press the gold play button. [Explore all five works and the Qingming scroll](docs/studio/README.md).

[flight]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=particle
[spirits]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=qingqiu&spirit=lake
[city]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=isometric
[wings]: https://zhangjiadi225.github.io/voxlet/playground/playground/featured-particle.png
[port]: https://zhangjiadi225.github.io/voxlet/playground/playground/featured-isometric.png

## Quick Start

Make a two-frame star in a React 18+ project that serves `public/` at the site root. Use Node.js 18+, npm and curl. The first CLI command downloads and caches the matching desktop binary.

```sh
npm install --save-exact @voxlet/web
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
```

Mount the component in a WebGPU browser. Edit the palette in `star.json`, repeat the last two commands and reload to see your changes.

```tsx
import { VoxletStage } from '@voxlet/web';

export function Star() {
  return (
    <VoxletStage
      bundleUrl="/actor.vxc"
      style={{ width: 240, height: 240 }}
      transparent
      fallback={<span>Scene unavailable</span>}
    />
  );
}
```

**Try a particle effect with Voxlet 1.3.0 or later.** Define this command outside `Star` and add `packet={eclipse}` to `<VoxletStage>`. When the scene loads, the star disperses and reforms over nine seconds.

```ts
const eclipse = {
  cmd: 'playActorParticles', actor_id: 'hero_sprite',
  motion: 'eclipse', duration_ms: 9000,
} as const;
```

For your own scene, find the actor ID with `npx voxlet inspect public/actor.vxc --summary --json`. [See the eight particle motions](docs/EFFECTS.md#particle-animation-on-a-single-actor).

<details>
<summary>Start with a sprite sheet instead</summary>

For a four-column, two-row sheet with idle frames on top and walk frames below, replace the star recipe and conversion with these commands. Keep the same component and URL.

```sh
npx voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
npx voxlet render-qa public/actor.vxc --out qa --sprite-qa
```

Review the rendered frames before sharing. Keep the artwork and [editable sources](docs/AUTHORING.md) for later changes.

</details>

## Engine features

- **Mix 2D and 3D.** Put a pixel sprite, a voxel world and a [mesh sampled as surface particles](docs/CLI.md#6-voxlet-bake-mesh) in the same scene.
- **Direct particle motion.** In [Flight of light][flight], choose Eclipse and scrub to 42% to see the disk. The renderer samples the character's current pose.
- **Animate parts.** In [Nine Tails](https://zhangjiadi225.github.io/voxlet/playground/?lang=en&work=qingqiu), the tails unfurl in sequence. Joints carry motion down the chain. Local deformations store only the points that move.
- **Reuse geometry.** [Starfall Lake][spirits] and the individual creatures share asset chunks. The [renderer](docs/ARCHITECTURE.md#粒子原型与动作) skips unchanged pose parameters.
- **Choreograph a scene.** [Vertical city][city] times sparks to wheel contact. Sync weather and joint-bound [effects](docs/EFFECTS.md) to a camera move.
- **Work with agents.** Use the [CLI](docs/CLI.md) or a Model Context Protocol (MCP) server to inspect an actor, try an edit and check the result. The [two-seat example](packages/web/examples/agent-runtime/) lets two agents control separate actors.

## Performance

Voxlet 1.3.0 on Apple M4 with Metal, 1280×720 at 1×. Each column of timings reports the median of three runs of 150 synchronous frames. These are **offscreen** scene timings, excluding the Playground show controls and browser presentation.

| Scene | Scene file | Active surface points on the last frame | Median frame | 95th percentile |
| --- | ---: | ---: | ---: | ---: |
| Flight of light | 1.24 MiB | 49,838 | 1.48 ms | 1.83 ms |
| Vertical city | 5.99 MiB | 650,000 | 7.45 ms | 8.33 ms |

[Reproduce the measurements](docs/BENCHMARK_REPORT.md#voxlet-130) · [Inspect live playback](docs/AGENT_RUNTIME.md#inspect-performance)

## Packages and documentation

Choose one package per app platform. All players include the shared protocol dependency.

| Platform | Playback | Compile and play |
| --- | --- | --- |
| React with WebGPU | [`@voxlet/web`](packages/web/README.md) | [`@voxlet/web-full`](packages/web/README.web-full.md) |
| React Native with Expo modules | [`@voxlet/react-native-player`](packages/react-native/README.player.md) | [`@voxlet/react-native`](packages/react-native/README.md) |

Use [`@voxlet/compiler`](packages/web/README.compiler.md) for browser compilation alone, [`@voxlet/cli`](packages/cli/README.md) for conversion and checks, and [`@voxlet/protocol`](packages/protocol/README.md) for TypeScript commands and events.

### Compatibility

Match the CLI, player and native library versions. The star works from [1.2.0](https://github.com/zhangjiadi225/voxlet/releases/tag/v1.2.0). Per-actor particle effects require [1.3.0](CHANGELOG.md#130). Newer releases in the same major line read existing sources, projects, packs and scenes. New capabilities may require a newer player. [Compatibility policy](docs/ARCHITECTURE.md#兼容性约定).

### Platform evidence

Web playback requires WebGPU. On iOS and Android, native builds fetch and verify [versioned libraries](docs/INTEGRATION.md#native-distribution). [Build checks](.github/workflows/ci.yml) cover desktop, web and mobile targets. Phone frame times and sustained thermal performance remain unmeasured here.

[Examples](examples/README.md) · [Integration](docs/INTEGRATION.md) · [Studio projects and export](docs/studio/export.md) · [Agent control](docs/AGENT_RUNTIME.md) · [Architecture](docs/ARCHITECTURE.md)

<details>
<summary>Source files, development and agent setup</summary>

- Keep `entity.json` and `checks.json` for edits. Reuse assets from a `.vxpack`, play a `.vxc` or reopen a Studio project from a `.voxlet.zip`.
- From the repository root, run `pnpm run check` for the engine and SDKs and `pnpm run build:apps` for the independent apps.
- `npx voxlet mcp` starts a local tool server. The optional [`setup`](docs/CLI.md#npm-launcher-management) installs the CLI globally, links skills and writes client settings. Playback and conversion work without setup. See the [agent trials and limitations](docs/AGENT_BENCHMARK.md).

</details>

### License

The engine, SDKs, apps and [official examples](examples/) use the [MIT license](LICENSE). Community assets under [`showcase/`](showcase/NOTICE.md), including [Qingming](https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=qingming), are **strictly non-commercial**.
