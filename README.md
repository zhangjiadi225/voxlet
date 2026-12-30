# Voxlet

**Voxlet turns sprite sheets and 3D models into interactive characters and worlds.** Direct the same character from an app or an AI agent on the web, iOS, Android and desktop. The engine renders pixels, voxels and particles in real time with Rust and `wgpu`.

[**Play the demos**](https://zhangjiadi225.github.io/voxlet/playground/?lang=en) · [**Open Studio**](https://zhangjiadi225.github.io/voxlet/playground/?lang=en&studio=style-particle) · [**Desktop app**](apps/desktop-pet/README.md#start-locally) · [**Quick start**](#quick-start) · [Website](https://zhangjiadi225.github.io/voxlet/) · [Docs](docs/README.md) · [简体中文](README.zh-CN.md)

[![A barge approaches Rainbow Bridge as crowds gather along the Bian River](https://zhangjiadi225.github.io/voxlet/playground/playground/bianhe-particles.png)][qingming]

**[Qingming · The Bian River][qingming]** · 40-second real-time tour · Requires WebGPU · [Non-commercial artwork](showcase/scenes/qingming-living-scroll/NOTICE.md)

[qingming]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=qingming
[flight]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&work=particle
[spirits]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=qingqiu&spirit=lake
[city]: https://zhangjiadi225.github.io/voxlet/playground/?lang=en&show=isometric

## What you can build

- **Interactive artwork.** Pan from Rainbow Bridge to the wharf and switch to night. The [Qingming scene](showcase/scenes/qingming-living-scroll/README.md) has 103 people. As the boatmen lower the mast, spectators lean over the bridge and travelers pass the stalls.
- **Characters and scenes for your app.** Use [Studio](docs/studio/README.md) to track a passing train as in [Vertical city][city]. Make a moving character scatter and reassemble with one of [eight particle motions](docs/EFFECTS.md#particle-animation-on-a-single-actor).
- **A desktop companion.** [Voxlet Desktop Pet](apps/desktop-pet/README.md) gives the courier a transparent, always-on-top window. She watches the pointer, greets you on tap and wanders across the desktop. Furnish her room or [pair an AI assistant](apps/desktop-pet/README.md#create-an-original-world) to design it. Preview and approve the design before saving it locally.

## When to choose Voxlet

**Reuse a character and change what drives it.** Press **Lantern** in the [Star courier demo](https://zhangjiadi225.github.io/voxlet/playground/?lang=en&work=anime) and she raises her lantern. Desktop Pet loads the [same character file](apps/studio/art/featured/README.md) and chooses actions based on the pointer and her daily routine. Keep parts and actions in the [editable source](docs/AUTHORING.md). Each app loads the `.vxc` scene and sends commands to individual actors.

| Project | When to start there | How Voxlet differs |
| --- | --- | --- |
| [Agent Sprite Forge](https://github.com/0x0funky/agent-sprite-forge#what-it-makes) | Generate 2D moves, gear and maps from a prompt or reference. Export Godot assets or a [playable HTML game](https://github.com/0x0funky/agent-sprite-forge/blob/main/docs/playable-games.md). | Bring detailed art from an artist or external model. You can [import a uniform sprite sheet](docs/CLI.md#2-voxlet-dissect-sprite) from Forge for playback. Give the lantern its own part and attachment point to control it separately. |
| [Three.js](https://github.com/mrdoob/three.js) | Load [glTF models](https://threejs.org/docs/pages/GLTFLoader.html) directly, customize materials and lighting, or support [WebGL 2 browsers](https://threejs.org/docs/pages/WebGPURenderer.html). | [Bake the model into voxels or surface particles](docs/CLI.md#6-voxlet-bake-mesh) and mix it with 2D sprites. Web playback requires WebGPU. |
| [Babylon.js](https://www.babylonjs.com/) | Build a 3D game with [physics plugins](https://doc.babylonjs.com/features/featuresDeepDive/physics/) for collisions and an inspector for debugging levels. | Your app decides the game rules. Voxlet handles actor motion, equipment, cameras and [timed effects](docs/EFFECTS.md). |

**Agents can edit a character and direct it live.** Use the [Voxlet Craft skill](skills/voxlet-craft/SKILL.md) to revise a saved character, or [connect an agent](docs/AGENT_RUNTIME.md) to a running scene. In the [two-seat example](packages/web/examples/agent-runtime/), each agent inspects its actor, chooses an action and checks the result. Record a round and replay it in Studio.

**One model can perform many actions.** When [Nine Tails](https://zhangjiadi225.github.io/voxlet/playground/?lang=en&work=qingqiu) spreads her tails, [joints move the existing particles](docs/ARCHITECTURE.md#粒子原型与动作). Local deformations store offsets for the affected points only. Scenes can also share identical data. Across 12 scenes including [Starfall Lake][spirits], sharing cut [file storage by 19.9%](docs/BENCHMARK_REPORT.md#shared-scene-storage), from 46.59 to 37.31 MiB.

## Quick Start

Make a two-frame star in a React 18+ project that serves `public/` at the site root. Use Node.js 18+, npm and curl. The first command that runs `voxlet` downloads and caches the matching command-line tool.

```sh
npm install --save-exact @voxlet/web
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
```

**Try the star on desktop.** Drag `public/actor.vxc` into [Desktop Pet](apps/desktop-pet/README.md#imported-bundles-and-compatibility) to play it without replacing your saved companion. File playback requires the Voxlet WebAssembly player and WebGPU.

**Embed it on the web.** Mount the component in a WebGPU browser. Edit the palette in `star.json`, repeat the last two commands and reload to see your changes.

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

For your own scene, find the actor ID with `npx voxlet inspect public/actor.vxc --summary --json`. Try [Flight of light][flight], choose **Eclipse** and drag the slider to 42% to see particles from the butterfly form a disk.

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

The engine, SDKs, apps and [official examples](examples/) use the [MIT license](LICENSE). Community assets under [`showcase/`](showcase/NOTICE.md), including [Qingming][qingming], are **strictly non-commercial**.
