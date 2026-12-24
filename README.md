<div align="center">

# VOXLET

**Domain-Agnostic Rust + `wgpu` Cross-Platform Hybrid Pixel World, Stateful 3D Avatar & Choreography Engine**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Perf-567_FPS_Avatar_%C2%B7_231_FPS_Qingming_%C2%B7_92_FPS_%40_820_Actors-FF6B35)](./docs/BENCHMARK_REPORT.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_Native_Surface-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![License](https://img.shields.io/badge/License-MIT_%2F_Apache--2.0-2EA043)](./Cargo.toml)

**English** · **[简体中文](./README.zh-CN.md)** · **[📊 Official Benchmark Report](./docs/BENCHMARK_REPORT.md)**

[Multi-Action Avatars](#-stateful-3d-avatars--multi-action-matrix) · [Living Worlds](#-macro-living-world--spatial-choreography) · [Why Voxlet](#-why-voxlet) · [GPU Pipeline](#-hybrid-4-primitive-gpu-architecture) · [Performance](#-verified-performance-summary) · [Cross-Platform](#-cross-platform-matrix--host-embeddings) · [Quick Start](#-quick-start)

<br />

<img src="./docs/media/qingming-living-scroll.gif" width="100%" alt="Voxlet Flagship Showcase — Along the River During the Qingming Festival (Rainbow Bridge Mast-Lowering Choreography)" />

<sub>
  <b>Official Macro-World Showcase — <i>Along the River During the Qingming Festival: Rainbow Bridge</i> (《清明上河图·汴水虹桥过船》)</b><br />
  76 greedy-meshed <code>32³</code> sparse chunks · 677 GPU-raymarched 3D-DDA OBB voxel bricks · 56 wind-driven 2.5D pixel cards · 68 autonomous 2-bone IK actors · compiled into a single <b>63.2 KB</b> <code>.vxc</code> bundle running at <b>231 FPS</b> (1080p Metal).
</sub>

</div>

---

## 🎭 Stateful 3D Avatars & Multi-Action Matrix (`examples/packs/iconic-avatars`)

Want an **expressive, ultra-lightweight (`11 KB`), 60/120Hz 3D pixel companion** for your **AI Agent UI, Chat App, Live Stream Overlay, React Native App, or Game**—smaller than a single static PNG avatar?

Unlike 2.5D sprite-stacking (which tears into "Venetian-blind" slice gaps whenever a character tilts, jumps, or spins a prop), every limb, necktie, basketball, GPU card, and `360°` whirling staff below is raymarched in true 3D via **Instanced OBB 3D-DDA** with analytic 2-bone IK. Each character ships with **3 runtime-switchable semantic states** (`Thinking / Idle` · `Speaking / Active` · `Ultimate / Celebrate`) inside a single **`11.0 KB` `iconic-avatars.vxpack`**:

<div align="center">

| Character & Rig | 🧠 State 1: `Thinking / Alert` | 💬 State 2: `Speaking / Active` | 🔥 State 3: `Ultimate / Celebrate` |
| :--- | :---: | :---: | :---: |
| **Monkey King Wukong**<br>**齐天大圣·悟空**<br>`wukong_rig` | <img src="./docs/media/wukong-think.gif" width="184" alt="Wukong Cloud Lookout" /><br>`think_cloud_lookout`<br><sub>One-leg balance, planted staff & brow-shade scan (`金鸡独立·手搭凉棚`)</sub> | <img src="./docs/media/wukong-active.gif" width="184" alt="Wukong 360 Staff Whirl" /><br>`active_staff_whirl`<br><sub>Continuous <b>360° 3D propeller whirl</b> of the glowing <i>Ruyi Jingu Bang</i></sub> | <img src="./docs/media/wukong-ult.gif" width="184" alt="Wukong Sky Cleave" /><br>`ult_sky_cleave`<br><sub>High aerial leap & overhead molten-gold staff cleave (`腾空立棍劈山`)</sub> |
| **Idol Hooper**<br>**练习生·篮球少年**<br>`idol_hooper_rig` | <img src="./docs/media/idol-dribble.gif" width="184" alt="Idol Crossover Dribble" /><br>`dribble_crossover`<br><sub>Low stance rapid left-to-right 3D basketball crossover</sub> | <img src="./docs/media/idol-dance.gif" width="184" alt="Idol Tieshankao Groove" /><br>`dance_tieshankao`<br><sub>Cradled ball & snappy rhythmic <b>铁山靠</b> shoulder-bump groove</sub> | <img src="./docs/media/idol-ult.gif" width="184" alt="Idol 360 Windmill Dunk" /><br>`ult_windmill_dunk`<br><sub><b>360° mid-air spin</b> & two-hand overhead court slam dunk</sub> |
| **Donald Trump**<br>**特朗普**<br>`trump_rig` | <img src="./docs/media/trump-point.gif" width="184" alt="Trump Point & Thumbs-Up" /><br>`think_point`<br><sub>Folded-arm scrutiny → sharp forward finger point & high thumbs-up</sub> | <img src="./docs/media/trump-talk.gif" width="184" alt="Trump Accordion Speech" /><br>`talk_accordion`<br><sub>Signature rhythmic <b>Accordion Hands</b> speech & swinging crimson tie</sub> | <img src="./docs/media/trump-ult.gif" width="184" alt="Trump YMCA Rally Dance" /><br>`celebrate_ymca`<br><sub>Full double-fist pump <b>YMCA hip-shimmy</b> rally dance</sub> |
| **Jensen Huang**<br>**皮衣老黄**<br>`jensen_rig` | <img src="./docs/media/jensen-think.gif" width="184" alt="Jensen Inspecting Chip" /><br>`think_inspect_chip`<br><sub>Pushing up black-rimmed eyeglasses while inspecting silicon</sub> | <img src="./docs/media/jensen-talk.gif" width="184" alt="Jensen Keynote GPU Reveal" /><br>`talk_keynote_reveal`<br><sub>Leather-jacket GTC keynote presentation of glowing dual-fan RTX GPU</sub> | <img src="./docs/media/jensen-ult.gif" width="184" alt="Jensen Overclock Trophy Lift" /><br>`celebrate_overclock`<br><sub>Hoisting the glowing emerald-LED RTX GPU high overhead like a trophy</sub> |

<img src="./docs/media/iconic-allstars-stage.gif" width="100%" alt="Iconic All-Stars 4-Character Live Stage GIF" />
<sub><b>All-Stars Crossover Stage (`examples/scenes/iconic-allstars-stage`)</b> — 4 independent IK rigs (46 raymarched 3D voxel volumes) rendered in <b>1 single instanced GPU draw call</b>.</sub>

</div>

### Switch Avatar States Live in 5 Lines of React Native or Web React

Drive any character's action state directly from your LLM/agent/app state via `@voxlet/protocol` (`playActorClip`)—**zero per-frame JS bridge overhead**:

```tsx
import { VoxletView } from '@voxlet/react-native'; // or <VoxletStage /> from '@voxlet/web'

export function AgentCompanionAvatar({ status }: { status: 'thinking' | 'streaming' | 'done' }) {
  const clipId =
    status === 'thinking'  ? 'think_cloud_lookout' :
    status === 'streaming' ? 'active_staff_whirl'  : 'ult_sky_cleave';

  return (
    <VoxletView
      style={{ width: 120, height: 120 }}
      bundleUri="file:///.../avatar-wukong.vxc" // Only 11.6 KB! Runs at 567 FPS (0.012 ms CPU)
      packet={{ cmd: 'playActorClip', actor_id: 'hero_avatar', clip_id: clipId }}
    />
  );
}
```

---

## 🏯 Macro Living World & Spatial Choreography (`examples/packs/song-bianjing`)

All Song Dynasty creative assets ship outside the engine as a standalone **`4.3 KB` `song-bianjing.vxpack`** Asset Pack (`11` standard MagicaVoxel `.vox` parts, `2` `.png` 2.5D sprites, `3` `.rig.json` skeletons) shared across multiple official scenes:

| **Aged-Silk Daylight (`night_blend = 0.0`)** | **Bianjing Lantern Night (`night_blend = 0.92`)** |
| :---: | :---: |
| <img src="./docs/media/qingming-scroll-day.png" width="100%" alt="Qingming Scroll Daylight" /> | <img src="./docs/media/qingming-scroll-night.png" width="100%" alt="Qingming Scroll Lantern Night" /> |
| <sub>Texel-snapped oblique handscroll camera, 1px sepia-ink outlines & swaying 2.5D willows</sub> | <sub>Glowing upper-story lattice windows, street lantern pools & planar Bian River reflections</sub> |

| **4-Beat Spatial Choreography (`虹桥落桅过船`)** | **Zero-Duplication Pack Reuse (`waterside-tavern`)** |
| :---: | :---: |
| <img src="./docs/media/qingming-choreography-4panel.png" width="100%" alt="4-Beat Mast Lowering Choreography" /> | <img src="./docs/media/waterside-tavern-day.png" width="100%" alt="Waterside Tavern Vignette" /> |
| <sub>`ActorXWindow` trigger smoothly pitches the 24-voxel ship mast `-72°` flat to clear the hollow woven-timber Rainbow Bridge while 10 bridge spectators turn to watch & point</sub> | <sub>A compact `43.7 KB` riverside tavern quick-start scene importing the exact same `song-bianjing` Asset Pack</sub> |

---

## 🚀 Why Voxlet?

1. **True 3D Hybrid Pixel Rendering (Zero Slice Gaps)**
   Unifies four pixel primitives in one virtual pixel G-Buffer:
   - **`SparseWorldChunk` (`32×32×32`)** — Frustum-culled cross-chunk Greedy Quad Meshing with baked 4-level Voxel Corner Ambient Occlusion for hollow bridges, open-porch interiors, and terrain.
   - **`VoxelBrickAsset` (Dynamic OBB 3D-DDA)** — Articulated characters, vehicles, and props raymarched per-pixel inside back-face-culled oriented bounding boxes on the GPU with exact `@builtin(frag_depth)`, dynamic self-AO, `twist_yaw` torso twist, and per-actor palette remapping.
   - **`PixelCardAsset` (2.5D Wind-Field Sprites)** — Depth-tested pixel billboards & hanging cloth banners driven by a stepped GPU wind field (`HangingBanner`, `CameraBillboardYaw`, `FixedPlane`).
   - **`EnvironmentSpec` (Water, Multi-Layer Decks & Cel Lighting)** — Analytic river ripples, hull/pier contact whitewater foam, screen-space planar reflections, 4-band cel-quantized point lights, and `< 0.1 ms` fullscreen 1px outlines.

2. **100% Domain-Agnostic Kernel + `.vxpack` Asset Packs**
   `crates/*` contains **zero built-in themes or hardcoded presets**. Reusable assets live in standalone Asset Packs (`pack.json` source folders or LZ4-compressed `.vxpack` binaries) composed of standard MagicaVoxel `.vox` files, RGBA8 `.png` sprites, compact named 256-slot palettes, and `.rig.json` motion libraries.

3. **Continuous Autonomous Life + Director Choreography**
   - **Autonomous Simulation**: Citizens patrol closed-loop arc-length `NavSpline` lanes with automatic stride-matched walk cycles (eliminating foot-sliding), pause at `SplineStop` market stalls, and climb arched `ElevatedDeckSpan` bridges while buoyant boats sail directly underneath.
   - **Director Cues**: Declarative spatial (`ActorXWindow`) and temporal (`TimeWindow`) envelopes drive multi-actor climaxes (`BoneRotationOverride` + `CrowdReaction`).

4. **NSH-Style Native Mobile, React Native & WebGPU Architecture**
   Modeled after `longbridge/nsh`: one shared Rust + `wgpu` runtime (`voxlet-format` + `voxlet-sim` + `voxlet-gpu` + `voxlet-ffi`) attaches directly to native OS GPU surfaces (`CAMetalLayer` on iOS, `TextureView` / `ANativeWindow` on Android, WebGPU `<canvas>` on Web). High-frequency `60/120 Hz` frame loops and pan/pinch gestures run entirely on the native side.

---

## 🧠 Hybrid 4-Primitive GPU Architecture

```mermaid
flowchart LR
    subgraph Authoring["Offline Authoring & Asset Packs"]
        VOX["Standard .vox + .png + .rig.json"] --> PACK["Asset Pack\n(pack.json / .vxpack VXP1)"]
        PACK --> COMP["voxlet-compiler\n(CSG + Pack Linker + Validator)"]
        SCENE["Declarative Scene\n(scene.json)"] --> COMP
        COMP --> VXC["Compact World Bundle\n(.vxc VXC1 · LZ4 + FNV64)"]
    end

    subgraph Runtime["Zero-GC Rust Runtime Kernel"]
        VXC --> SIM["voxlet-sim\n(Quat TRS · 2-Bone IK · Splines · Director)"]
        SIM --> SNAP["SimFrameSnapshot"]
        SNAP --> P1["Pass 1: Unified Pixel G-Buffer\n1A Greedy Chunks · 1B OBB 3D-DDA · 1C Wind Cards"]
        P1 --> P2["Pass 2: Aesthetic Composite\nWater Reflections/Foam · 4-Band Cel · 1px Outlines"]
        P2 --> P3["Pass 3: Crisp Blit\nTexel-Snapped Camera & Nearest Upscale"]
    end

    subgraph Hosts["Native & Cross-Platform Surfaces (voxlet-ffi)"]
        P3 --> IOS["iOS Metal\nVoxletKit.xcframework"]
        P3 --> AND["Android Vulkan\nvoxlet.aar (TextureView)"]
        P3 --> RN["React Native / Expo\n@voxlet/react-native"]
        P3 --> WEB["Web WASM + WebGPU\n@voxlet/web + Studio"]
        P3 --> CLI["Headless GPU CLI\nvoxlet render-qa / bench"]
    end
```

---

## 📊 Verified Performance Summary

> Full multi-tier scaling curves, resolution matrices (`720p` → `2560×1440`), binary footprint audits, and reproduction commands are published in **[`docs/BENCHMARK_REPORT.md`](./docs/BENCHMARK_REPORT.md)**.

Measured on **Apple M4** (`macOS 26.6.2`, `rustc 1.100.1 --release`, Metal backend, `2×` pixel upscale, strict synchronous `wgpu::Maintain::Wait` GPU fence wait per frame):

| Workload Tier | Resolution | Rigged IK Actors | Raymarched OBB Bricks / Frame | CPU Sim + IK (`p50`) | Total Sync Frame (`p50`) | Sustained FPS |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **1:1 Avatar Badge (`avatar-wukong`)** | `240×240` | **1** | 13 | **`0.012 ms`** | **`1.763 ms`** | **567 FPS** |
| **Qingming Rainbow Bridge (Default)** | `1920×1080` | **68** | 607 | **`0.227 ms`** | **`4.325 ms`** | **231 FPS** |
| **Bustling River District** | `1920×1080` | **250** | 2,294 | **`0.750 ms`** | **`5.214 ms`** | **192 FPS** |
| **Dense Festival Crowd** | `1920×1080` | **500** | 4,466 | **`1.225 ms`** | **`7.805 ms`** | **128 FPS** |
| **Full Qingming Scroll Scale (814+)** | `1920×1080` | **820** | 7,214 | **`1.945 ms`** | **`10.812 ms`** | **92 FPS** *(100 FPS @ 720p, 84 FPS @ 2K)* |
| **2× Full-Scroll Stress Test** | `1920×1080` | **1,600** | **14,044** | **`3.844 ms`** | **`21.896 ms`** | **46 FPS** |

- **Ultra-Compact Asset Bundles**: `song-bianjing.vxpack` = **`4.3 KB`** · `iconic-avatars.vxpack` (4 characters, 29 `.vox` models, 12 clips) = **`11.0 KB`** · `avatar-wukong.vxc` = **`11.6 KB`** · full `qingming.vxc` = **`63.2 KB`**.

---

## 📱 Cross-Platform Matrix & Host Embeddings

| Platform / Host | Graphics API | Native Artifact / Package | Current Verification Status |
| :--- | :--- | :--- | :--- |
| **iOS** (Device & Simulator) | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | **Verified** (`ios-arm64` + `ios-arm64-simulator` dynamic framework built via `cargo xtask package-ios`, isolating Rust unwind tables from Hermes) |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | Standalone Gradle AAR project & JNI surface code ready (`cargo xtask package-android` requires host Android NDK/SDK) |
| **React Native / Expo** | **Metal / Vulkan** (Zero-JS-bridge render loop) | [`@voxlet/react-native`](./packages/react-native) (`<VoxletView />`) | TypeScript package & Expo Fabric iOS/Android native view modules built |
| **Web Browser** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) (`<VoxletStage />`) + [`apps/studio`](./apps/studio) | `voxlet_ffi.wasm` (`1.7 MB`), `@voxlet/web`, and `@voxlet/studio` built (run `wasm-bindgen-cli` via `xtask` for browser glue) |
| **macOS / Windows / Linux** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) (`voxlet`) | **Verified** headless GPU rendering, asset packaging, validation & benchmarking on macOS Metal |

---

## 🗂️ Repository Structure

```text
voxlet/
├── crates/                         # Pure Rust Engine & Offline Toolchain (100% Domain-Agnostic)
│   ├── voxlet-format/              #   .vxc (Scene Bundle) & .vxpack (Asset Pack) LZ4 + FNV-1a 64-bit codecs
│   ├── voxlet-sim/                 #   Modular 3D simulation: camera, director, skeleton, ik, spline, packet
│   ├── voxlet-gpu/                 #   Modular wgpu renderer: gbuffer, pipelines, mesher, shaders/*.wgsl
│   ├── voxlet-ffi/                 #   Minimal runtime C-ABI (iOS), JNI (Android), & wasm-bindgen (Web)
│   ├── voxlet-compiler/            #   Parameterized CSG builders, .vox & .png codecs, pack/scene compiler, validator
│   └── voxlet-cli/                 #   Native CLI: `pack-build`, `build`, `check`, `render-qa`, `bench`
├── xtask/                          # Cross-platform packager (`package-ios`, `package-android`, `package-web`)
├── native/                         # Standalone Native GPU Views (usable with or without React Native)
│   ├── ios/                        #   Swift `VoxletAppView` (CAMetalLayer) -> `VoxletKit.xcframework`
│   └── android/                    #   Standalone Gradle Library (`VoxletView.kt`) -> `voxlet.aar`
├── packages/                       # TypeScript / React Host Bindings
│   ├── protocol/                   #   `@voxlet/protocol` — Single source of truth for Host <-> Engine packets
│   ├── web/                        #   `@voxlet/web` — WASM/WebGPU `<VoxletStage />` React component
│   └── react-native/               #   `@voxlet/react-native` — Expo Fabric `<VoxletView />` native GPU bridge
├── apps/
│   └── studio/                     # `@voxlet/studio` WebGPU interactive handscroll & avatar workbench
├── docs/
│   ├── BENCHMARK_REPORT.md         # Official Multi-Scale Metal GPU Performance & Footprint Report (EN)
│   ├── BENCHMARK_REPORT.zh-CN.md   # Official Performance & Footprint Report (简体中文)
│   └── media/                      # Lossless GPU-rendered showcase PNGs & 24-frame animated GIFs
├── examples/                       # Official Reusable Asset Packs & Data-Driven Showcase Scenes
│   ├── packs/
│   │   ├── song-bianjing/          #   Song Dynasty Architecture, Citizens & Vessels Pack (`4.3 KB` .vxpack)
│   │   └── iconic-avatars/         #   Multi-State Iconic Avatars Pack: 4 rigs × 3 clips (`11.0 KB` .vxpack)
│   └── scenes/
│       ├── qingming-rainbow-bridge/#   Flagship 《清明上河图·汴水虹桥过船》 (68 actors + mast-lowering choreography)
│       ├── waterside-tavern/       #   Compact 《汴水临河酒肆小景》 reusing `song-bianjing`
│       ├── avatar-wukong/          #   Stateful 3D Avatar: Monkey King Wukong (3 runtime clips)
│       ├── avatar-idol-hooper/     #   Stateful 3D Avatar: Basketball Suspender Idol (3 runtime clips)
│       ├── avatar-trump/           #   Stateful 3D Avatar: Donald Trump (3 runtime clips)
│       ├── avatar-jensen/          #   Stateful 3D Avatar: Leather-Jacket Jensen (3 runtime clips)
│       └── iconic-allstars-stage/  #   4-Character Crossover All-Stars Stage
└── skills/
    └── voxlet-craft/               # Companion AI Agent Skill enforcing `voxlet check` & GPU `render-qa`
```

---

## ⚡ Quick Start

```bash
# 1. Run all Rust unit & official Asset Pack / Scene integration tests
cargo test --workspace

# 2. Package standalone redistributable .vxpack Asset Packs
cargo run --release -p voxlet-cli -- pack-build examples/packs/song-bianjing/pack.json --out target/song-bianjing.vxpack
cargo run --release -p voxlet-cli -- pack-build examples/packs/iconic-avatars/pack.json --out target/iconic-avatars.vxpack

# 3. Compile scenes into compact LZ4 .vxc bundles & validate IK/loop-seam continuity
cargo run --release -p voxlet-cli -- build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
cargo run --release -p voxlet-cli -- check target/qingming.vxc

# 4. Render any specific avatar action state (`--clip`) into a 24-frame animated GIF on headless GPU
cargo run --release -p voxlet-cli -- render-qa examples/scenes/avatar-wukong/scene.json --clip think_cloud_lookout --out target/qa-wukong --width 300 --height 300 --upscale 2 --gif-frames 24 --gif-width 200 --gif-height 200 --gif-step-ms 75 --gif-delay-ms 60 --tour

# 5. Run 820-actor full-scroll scale GPU benchmark at 1080p
cargo run --release -p voxlet-cli -- bench target/qingming.vxc --actors 820 --frames 180 --width 1920 --height 1080 --upscale 2

# 6. Build TypeScript packages & cross-platform binary artifacts
pnpm install && pnpm run build:ts
cargo xtask package-web
cargo xtask package-ios
```

---

## 📄 License

Licensed under either of [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0) or [MIT License](https://opensource.org/licenses/MIT) at your option.
