# Changelog

## 1.2.0

### Added

- Run `npx -y @voxlet/cli setup` to install the global CLI, link all 15 skills and register the MCP server for detected Codex, Claude Code and Cursor clients. Select a single client with `--agent`. Use `voxlet update` and `voxlet uninstall` to manage the installation.
- Agents can work with persistent world sites, query poses and export standalone drawings.

### Changed

- Seven npm packages cover the shared protocol, three web variants, two React Native variants and the CLI. The combined variants still share a single engine for generation and playback.
- Native builds and the CLI fetch versioned files from GitHub Releases, verify their checksums and reuse a local cache. The SDKs exclude the CLI, MCP server, skills, Studio and sample assets.

### Upgrade notes

- React Native apps should keep one bridge and remove any explicit `@voxlet/native-*` dependencies. Pure native apps can use the [iOS and Android archives](skills/voxlet-usage/references/host-integration.md#native-distribution) directly.
- Allow access to GitHub Releases on the first native build or CLI invocation. Offline builders can reuse a populated cache for the same version and target. The app itself needs no network access to load the engine.

## 1.1.0

### Added

- Playback-only packages for iOS, Android and React Native. Use the existing native package names for on-device generation and playback in one library per architecture.
- A standalone WebAssembly compiler (`@voxlet/compiler`) and a combined web package (`@voxlet/web-full`). The web player remains available as `@voxlet/web`.
- Timed particle scenes, linked actors, and live previews of world edits. Studio now shows live scene metrics.

### Changed

- Mobile release builds optimize for size. Sprite sheets compile in memory without writing and reloading an intermediate asset pack.
- Engine packages exclude Studio, sample assets, skills and command-line tools. The separate CLI packages preserve executable permissions.

### Upgrade notes

- Update the compiler and player together. The current scene (`.vxc`) and asset pack (`.vxpack`) readers expect version 6. Rebuild older binaries from their sources before loading them.
- Install one SDK variant per host. For example, choose `@voxlet/react-native` for local generation and playback or `@voxlet/react-native-player` for playback alone.
