# Changelog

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
