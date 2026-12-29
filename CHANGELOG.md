# Changelog

## 1.3.0 (unreleased)

- Add eight particle motions per actor, layered motion, part picking and session replay. Support scoped drawing and material edits and saved contact checks.
- Studio shows sampled render-loop rates and distinguishes pre-rendered video from live playback. Replacing a video clears the example’s recorded measurements.
- Retire the VoxBot demos. Mesh import uses Juniper, the relay uses Jiuwei and existing projects retain their embedded scenes.
- Include a dedicated README in each of the seven npm packages. Start with the [examples](examples/README.md), [host integration guide](docs/INTEGRATION.md) or [CLI reference](docs/CLI.md).
- Fix a crash when importing a 3D model as a particle surface in Studio. The WebAssembly compiler now samples the mesh on the calling thread.
- Upgrade the renderer to wgpu 31.0.1. Benchmark output distinguishes internal scene size from output size. Published timings predate this upgrade.
- `voxlet --version` reports the release shared by the CLI and SDKs.
- Use `voxlet schema entity-source --example` for editable sources. The original command remains available to existing scripts.

## 1.2.0

This release is the [compatibility baseline](docs/ARCHITECTURE.md#兼容性约定) for existing files and public interfaces.

### Added

- Optional `setup` installs the global CLI, links skills and registers the MCP server for detected Codex, Claude Code and Cursor clients. Limit setup to one client with `--agent`. Use `voxlet update` and `voxlet uninstall` to manage the installation.
- Agents can work with persistent world sites, query poses and export standalone drawings.

### Changed

- Seven npm packages cover the shared protocol, three web variants, two React Native variants and the CLI. The combined variants still share a single engine for generation and playback.
- Native builds and the CLI fetch versioned files from GitHub Releases, verify their checksums and reuse a local cache. The SDKs exclude the CLI, MCP server, skills, Studio and sample assets.

### Upgrade notes

- React Native apps should keep one bridge and remove any explicit `@voxlet/native-*` dependencies. Pure native apps can use the [iOS and Android archives](docs/INTEGRATION.md#native-distribution) directly.
- Allow access to GitHub Releases on the first native build or CLI invocation. Offline builders can reuse a populated cache for the same version and target. The app itself needs no network access to load the engine.

[Earlier release notes](https://github.com/zhangjiadi225/voxlet/blob/v1.2.0/CHANGELOG.md#110)
