# Voxlet

A domain-agnostic, high-performance **Rust + `wgpu` cross-platform hybrid pixel world & choreography engine** built for **iOS (`VoxletKit.xcframework` / `CAMetalLayer`)**, **Android (`voxlet.aar` / `TextureView` + Vulkan)**, **React Native / Expo (`@voxlet/react-native`, modeled after `longbridge/nsh`)**, **Web (`@voxlet/web` WASM + WebGPU)**, and **Headless GPU AI Tooling (`voxlet` CLI)**.

Engine crates are **100% genre- and theme-agnostic (zero built-in presets)**, while reusable creative assets are distributed as standalone **Asset Packs (`pack.json` / `.vxpack`)** showcased by the official Song Dynasty **`song-bianjing`** pack and **《清明上河图·汴水虹桥过船》** handscroll scene under `examples/`.

---

## Repository Architecture

```text
voxlet/
├── crates/                         # Pure Rust Engine & Offline Toolchain (100% Domain-Agnostic)
│   ├── voxlet-format/              #   .vxc (Scene Bundle) & .vxpack (Asset Pack) LZ4+FNV64 codecs
│   ├── voxlet-sim/                 #   Modular 3D simulation: camera, director, skeleton, ik, spline, packet
│   ├── voxlet-gpu/                 #   Modular wgpu renderer: gbuffer, mesher, camera_uniform, shaders/*.wgsl
│   ├── voxlet-ffi/                 #   Minimal runtime C-ABI (iOS), JNI (Android), & wasm-bindgen (Web)
│   ├── voxlet-compiler/            #   Parameterized CSG builders, .vox & .png codecs, pack/scene compiler, validator
│   └── voxlet-cli/                 #   Native CLI: `pack-build`, `build`, `check`, `render-qa`, `bench`
├── xtask/                          # Cross-platform packager (`package-ios`, `package-android`, `package-web`)
├── native/                         # Standalone Native Views (usable with or without React Native)
│   ├── ios/                        #   Swift `VoxletAppView` -> `VoxletKit.xcframework`
│   └── android/                    #   Standalone Gradle Library (`VoxletView.kt`) -> `voxlet.aar`
├── packages/                       # TypeScript / React Host Bindings
│   ├── protocol/                   #   `@voxlet/protocol` — Single source of truth for Host <-> Engine packets
│   ├── web/                        #   `@voxlet/web` — WASM/WebGPU `<VoxletStage />` React component
│   └── react-native/               #   `@voxlet/react-native` — Expo Fabric `<VoxletView />` native GPU bridge
├── apps/
│   └── studio/                     # `@voxlet/studio` WebGPU interactive handscroll director workbench
├── examples/                       # Official Reusable Asset Packs & Data-Driven Showcase Scenes
│   ├── packs/
│   │   └── song-bianjing/          #   Official Song Dynasty Asset Pack (`pack.json`, `.vox`, `.png`, `.rig.json`)
│   └── scenes/
│       ├── qingming-rainbow-bridge/#   Flagship 《清明上河图·汴水虹桥过船》 (68 actors + mast-lowering choreography)
│       └── waterside-tavern/       #   Compact 《汴水临河酒肆小景》 reusing the same `song-bianjing` pack
└── skills/
    └── voxlet-craft/               # Companion AI Agent Skill for authoring packs, scenes, & GPU visual QA
```

---

## Quick Start

```bash
# 1. Run all Rust unit & official example integration tests
cargo test --workspace

# 2. Package the standalone Song Dynasty Asset Pack into a redistributable .vxpack binary
cargo run --release -p voxlet-cli -- pack-build examples/packs/song-bianjing/pack.json --out target/song-bianjing.vxpack

# 3. Compile the flagship 《清明上河图·汴水虹桥过船》 scene into a compact LZ4 .vxc bundle
cargo run --release -p voxlet-cli -- build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc

# 4. Render deterministic headless GPU QA sheets (day, lantern night, 4-panel mast choreography, GIF)
cargo run --release -p voxlet-cli -- render-qa target/qingming.vxc --out target/qa --width 1440 --height 720 --upscale 2

# 5. Run 820-actor full-scroll scale GPU benchmark at 1080p
cargo run --release -p voxlet-cli -- bench target/qingming.vxc --actors 820 --frames 180

# 6. Build TypeScript packages & cross-platform binary artifacts
pnpm run build:ts
cargo xtask package-web
cargo xtask package-ios
```
