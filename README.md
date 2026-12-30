# Voxlet

**Compile sprite sheets, pixel art and 3D meshes into playable scenes.** Load a `.vxc` file in your app and control the actors from your own code. The Rust engine uses `wgpu` for drawing. Keep the original artwork and recipes for future edits.

**English** · [简体中文](README.zh-CN.md) · [Examples](examples/README.md) · [Documentation](docs/README.md) · [Benchmarks](docs/BENCHMARK_REPORT.md) · [Website](https://zhangjiadi225.github.io/voxlet/) · [Playground](https://zhangjiadi225.github.io/voxlet/playground/#gallery)

Use Voxlet to bring a sprite sheet into an app, script an actor’s movements and costume changes, or turn a mesh into an interactive voxel scene. Scripts and optional AI tools can generate, edit and check assets in batches.

For drawing pixels by hand, consider Aseprite. For building an entire game, consider Godot. For general-purpose 3D graphics in a browser, consider Three.js.

## Quick Start

### Play a sprite in React

Start in a React 18+ project that serves `public/` at the site root. Use Node.js 18+, npm and curl. The first CLI invocation downloads and caches a matching desktop binary. These commands install project dependencies only and leave agent settings untouched.

```sh
npm install --save-exact @voxlet/web
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
```

Mount this component on a page in a WebGPU browser. The example plays a two-frame star. Change a color in `star.json`, repeat the last two commands and reload the page to see the edit.

```tsx
import { VoxletStage } from '@voxlet/web';

export function Avatar() {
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

**Already have a sprite sheet?** For a four-column, two-row `sheet.png` with idle frames on top and walk frames below, use these commands in place of the star example. The component can keep the same URL.

```sh
npx voxlet dissect-sprite sheet.png --grid 4x2 --clips idle:0-3,walk:4-7 --out-vxc public/actor.vxc
npx voxlet check public/actor.vxc
npx voxlet inspect public/actor.vxc --summary --json
```

Use `actors` for the available clips and `quick_embed.host_packet_example` for a [playback command](packages/protocol/src/index.ts). Keep the browser URL `/actor.vxc` even if the example prints a local path. Before sharing a scene, also run `npx voxlet render-qa public/actor.vxc --out qa --sprite-qa` and review the rendered frames.

### Choose a package

Choose one column per host. The combined packages let the app generate assets locally. Both variants include the protocol dependency.

| Host | Playback | Generation and playback |
| --- | --- | --- |
| React on the web | `@voxlet/web` | `@voxlet/web-full` |
| React Native with Expo modules | `@voxlet/react-native-player` | `@voxlet/react-native` |

For web generation alone, use `@voxlet/compiler`. For React Native, pass a local file URI to `<VoxletView bundleUri={uri} style={{ width: 240, height: 240 }} />`. Native builds fetch the matching libraries from [GitHub Releases](https://github.com/zhangjiadi225/voxlet/releases) and check them against hashes in the npm package. See [native integration and caching](docs/INTEGRATION.md#native-distribution) for Swift, Kotlin and offline builds.

## Files to keep

| File | What it is for |
| --- | --- |
| `entity.json` | Edit the actor’s parts, drawings and motion. |
| `checks.json` | Keep edit constraints and acceptance checks with the source. |
| `.vxpack` | Reuse assets as compiler input when building other scenes. |
| `.vxc` | Load a compiled scene directly in the player. |
| `.voxlet.zip` | Reopen a Studio project with its assets, edits and storyboard. |

## Compatibility

[Voxlet 1.2.0](https://github.com/zhangjiadi225/voxlet/releases/tag/v1.2.0) is the published compatibility baseline. The quick start works with that release. This branch is preparing [1.3.0](CHANGELOG.md), including wgpu 31, `voxlet --version`, `schema entity-source` and per-actor particle motions. These additions are unavailable in the 1.2.0 packages.

Use matching CLI, player and SDK releases. Within the same major release, newer tools must open existing sources and Studio projects, compilers must read existing packs and players must load existing scenes. A scene using new capabilities may require a newer player. Breaking changes require a new major release and a [migration path](docs/ARCHITECTURE.md#兼容性约定).

## Platform evidence

The [baseline release jobs](https://github.com/zhangjiadi225/voxlet/actions/runs/52316094457) built the artifacts below before the wgpu upgrade. The [CI workflow](.github/workflows/ci.yml) includes Linux tests, Rust compile checks for Windows, iOS, Android and WebAssembly, binding tests and app builds. Cross-compilation does not measure playback on a device.

| Target | Evidence | Limits |
| --- | --- | --- |
| Desktop CLI | macOS, Linux and Windows builds. [Offscreen timings](docs/BENCHMARK_REPORT.md) on Apple M4 with Metal. | No comparable Vulkan or DX12 timings here. |
| Web | WebAssembly builds and [Studio playback and export checks](docs/archive/asset-motion/p0-acceptance.md#工作台实测与修复) with WebGPU. | Live playback requires WebGPU. The component can show a fallback on failure. No browser presentation benchmark. |
| iOS and Android | iOS framework and Android native library builds, plus [host-side checks](docs/archive/asset-motion/p0-acceptance.md#构建与覆盖边界). | No phone frame times, sustained load or thermal measurements in these records. |

## Authoring and optional tools

- **Bring your own artwork.** [Plan a sprite sheet](docs/SPRITE_PLAN.md), [split a picture into parts](docs/MODEL_PLANES.md) or convert a mesh with `npx voxlet bake-mesh model.glb --representation surfel --out-vxc public/model.vxc`. See the [CLI reference](docs/CLI.md) for video and export.
- **Edit the source.** [Airmail](examples/authoring/airmail/README.md) shows how two actors share one drawing and change colors independently. Keep `entity.json` and `checks.json` with the [editable project](docs/AUTHORING.md).
- **Try Studio.** Open [Voxlet Studio](https://zhangjiadi225.github.io/voxlet/playground/?studio=style-particle), [try a scene](docs/studio/showcases.md) and [save or export the project](docs/studio/export.md).
- **Control actors from source.** The [two-seat example](packages/web/examples/agent-runtime/) uses a local compiler-enabled web build. See [agent control](docs/AGENT_RUNTIME.md), [timing](docs/ANIMATION.md) and [particle motions](docs/EFFECTS.md#particle-animation-on-a-single-actor). Source features can differ from published packages.

### Agent setup is optional

To start a local Model Context Protocol (MCP) server, run `npx voxlet mcp` from the project. [Automatic setup](docs/CLI.md#npm-launcher-management) installs a **global** CLI, links skills and writes MCP server entries to detected Codex, Claude Code and Cursor configurations. Review the file paths and use `--agent` to select a single client. Playback and asset conversion work without setup.

In the [December 29 handoff trials](docs/AGENT_BENCHMARK.md), three of six stages timed out, both recolor attempts needed intervention and some 3D motion checks failed. Later fixture replays did not repeat the autonomous trials.

## Development

The [architecture guide](docs/ARCHITECTURE.md) maps the Rust engine, compiler, host packages and applications. See [project vision](docs/VISION.md), [Studio development](docs/studio/README.md) and [authoring capacity](docs/AUTHORING_CAPACITY.md).

```sh
pnpm run check        # Rust checks and tests, then the TypeScript packages
pnpm run build:apps   # Independent applications
```

## License

Engine code (`crates/`, `packages/`, `native/`, `apps/`, `xtask/`) and `examples/` are licensed under the **[MIT License](./LICENSE)**.

Third-party/community demonstration assets under [`showcase/`](./showcase/NOTICE.md) (and rendered previews under `docs/media/deepseek-whale-*`, `docs/media/qingming-*`) are **strictly non-commercial** and are not covered by the MIT license.
