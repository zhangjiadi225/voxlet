<div align="center">

# VOXLET

**100% 题材无关的 Rust + `wgpu` 跨平台混合像素世界、真彩 2D/2.5D 精灵动画与建模级 3D 稀疏微体素引擎**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/Apple_M4_Metal-大肥鱼_611_FPS_%C2%B7_稀疏球壳_318_FPS_%C2%B7_820人长卷_110_FPS-FF6B35)](./docs/BENCHMARK_REPORT.zh-CN.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_原生直连-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![License](https://img.shields.io/badge/License-MIT_%2F_Apache--2.0-2EA043)](./Cargo.toml)

**[English](./README.md)** · **简体中文** · **[📊 官方 Metal 性能评估报告](./docs/BENCHMARK_REPORT.zh-CN.md)**

[DeepSeek 大肥鱼精灵还原](#-deepseek-大肥鱼二次元真彩精灵拆解与动作还原) · [建模级 3D 稀疏表面烘焙](#-建模级-3d-外表面稀疏微体素烘焙) · [拆解与烘焙 CLI](#-开箱即用零浪费-token-的-2d--25d--3d-拆解工具) · [清明上河图长卷](#-宏大长卷示例清明上河图汴水虹桥) · [性能实测](#-官方实测性能摘要) · [跨平台架构](#-跨平台支持与宿主接入)

</div>

---

## 🐋 DeepSeek 大肥鱼二次元真彩精灵拆解与动作还原（`examples/packs/deepseek-whale`）

告别低精度代码凑方块和 255 色索引失真！以下 **DeepSeek“大肥鱼”（蓝发呆毛、鲸鳍耳饰、深蓝白女仆装、圆润蓝鲸尾）** 四套动作完全由真实 4×4 精灵图输入 **`voxlet dissect-sprite`** 一条命令（**耗时仅 `29.4 ms`**）自动完成：绿幕洪泛抠图 + 2px 抗溢色去边 + 头部重心基线对齐 + 无损 **RGBA8 真彩 `PixelCardAsset`** + 16 帧/4 动作骨骼状态机打包，再由本机 Metal GPU 原生 `upscale = 1` 直出（**实测 `611 FPS` / CPU 仅 `0.002 ms`**）：

<div align="center">

| **原生真彩昼景 (`upscale=1`)** | **待机呼吸摇尾 (`idle`)** | **R1 深度思考 (`think`)** | **炫白米饭 (`eat_rice`)** | **傲娇鼓腮 (`pout`)** |
| :---: | :---: | :---: | :---: | :---: |
| <img src="./docs/media/deepseek-whale-showcase.png" width="160" alt="DeepSeek 大肥鱼原生真彩立绘" /> | <img src="./docs/media/deepseek-whale-idle.gif" width="160" alt="大肥鱼待机摇尾" /> | <img src="./docs/media/deepseek-whale-think.gif" width="160" alt="大肥鱼思考亮灯泡" /> | <img src="./docs/media/deepseek-whale-eat-rice.gif" width="160" alt="大肥鱼炫白米饭" /> | <img src="./docs/media/deepseek-whale-pout.gif" width="160" alt="大肥鱼傲娇鼓腮" /> |
| <sub>`121×160` 无损 RGBA8<br>零色带、零绿边</sub> | <sub>`idle` · 4 帧循环<br>轻呼吸与鲸尾摆动</sub> | <sub>`think` · 4 帧循环<br>托腮思考 + 发光灯泡</sub> | <sub>`eat_rice` · 4 帧循环<br>端碗举筷炫白米饭</sub> | <sub>`pout` · 4 帧循环<br>叉腰鼓腮“别叫我大肥鱼”</sub> |

</div>

```tsx
import { VoxletView } from '@voxlet/react-native'; // Web 端替换为 '@voxlet/web' 的 <VoxletStage />

export function DeepSeekCompanion({ state }: { state: 'idle' | 'think' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc" // 16 帧真彩 RGBA8 动画，611 FPS（CPU 0.002 ms）
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
    />
  );
}
```

---

## 🌐 建模级 3D 外表面稀疏微体素烘焙（`SparseSurfaceVolume`）

真正逼近高质量 3D 建模画质的关键不是实心填满体素，而是**只存外表面（从 $O(N^3)$ 降维到 $O(N^2)$）+ 平滑法线 + 真彩贴图**：

<div align="center">

<img src="./docs/media/sparse-surface-baker-demo.png" width="280" alt="128^3 两级稀疏外表面微体素烘焙与平滑八面体法线 Metal GPU 实机渲染" />

<sub>
  <b>实机验证：`voxlet bake-mesh test_planet.obj --resolution 128`（Apple M4 Metal，原生 `upscale=1`，实测 `318 FPS`）</b><br />
  表面分辨率 `128³` · <b>66,156</b> 个真彩 RGB8 表面体素 · <b>1,128 / 4,096（仅 `27.5%`）</b> `8³` 宏块非空（空块零显存、DDA 一步跳过）· <b>2 字节八面体压缩平滑法线</b>（零乐高台阶高光）+ 1px 外轮廓描边。
</sub>

</div>

---

## 🛠️ 开箱即用、零浪费 Token 的 2D / 2.5D / 3D 拆解工具

所有资产导入与拆解全部内置为纯 Rust 高速 CLI 子命令，无需手写冗长 JSON 或让大模型凭空拼方块：

```bash
# 1. 2D 精灵表拆解：自动洪泛抠图 + 2px 抗溢色 + 头部重心基线对齐 + 切帧/动作骨骼一键生成
./target/release/voxlet dissect-sprite sheet.png \
  --id deepseek_whale --grid 4x4 --target-height 160 --world-height 28 \
  --clips "idle:0-3,think:4-7,eat_rice:8-11,pout:12-15" --fps 6 --bg-tolerance 70 \
  --out-pack examples/packs/deepseek-whale \
  --out-scene examples/scenes/deepseek-whale-stage

# 2. 2.5D 多图层拆解：自动抠图并按景深排布（支持完整的 yaw/pitch/roll 平面关节摇曳）
./target/release/voxlet dissect-layers --id diorama \
  --layer bg:back.png:12:0:36:0.01 \
  --layer fg:char.png:0:0:22:0.03 \
  --out-pack examples/packs/diorama --out-scene examples/scenes/diorama-stage

# 3. 3D 建模外表面烘焙：读取真实 .glb / .obj（含材质与 UV 贴图）烘焙为两级 8^3 稀疏表面壳
./target/release/voxlet bake-mesh model.glb --id hero_3d --resolution 128 \
  --out-pack target/hero_3d.vxpack --out-scene target/hero_3d.vxc
```

---

## 🏯 宏大长卷示例：《清明上河图·汴水虹桥过船》（`examples/packs/song-bianjing`）

引擎同时保留四原语混合世界能力，支持将 `32³` 贪婪网格建筑、动态体素角色/漕船、2.5D 风场像素卡、水面波纹倒影与 `ActorXWindow` 空间导演编排整合在同一个 `63.3 KB` 的 `.vxc` 包中：

<div align="center">

<img src="./docs/media/qingming-living-scroll.gif" width="100%" alt="清明上河图虹桥落桅过船实机动图" />

| **白昼绢本 (`night_blend = 0.0`)** | **元宵灯火 (`night_blend = 0.92`)** |
| :---: | :---: |
| <img src="./docs/media/qingming-scroll-day.png" width="100%" alt="清明上河图白昼" /> | <img src="./docs/media/qingming-scroll-night.png" width="100%" alt="清明上河图夜景" /> |

</div>

---

## 📊 官方实测性能摘要

> 完整数据与复现命令详见 **[`docs/BENCHMARK_REPORT.zh-CN.md`](./docs/BENCHMARK_REPORT.zh-CN.md)**。

基于 **Apple M4**（`macOS 26.6.2`，`rustc 1.100.1 --release`，原生 Metal 后端，每帧强制 `wgpu::Maintain::Wait` 同步等待 GPU 完成）实测：

| 负载场景 | 输出分辨率 (`upscale`) | 角色 / 物体数 | CPU 模拟 (`p50`) | 含 GPU 同步总帧耗时 (`p50`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **DeepSeek 大肥鱼真彩精灵 (`deepseek-whale-stage`)** | `520×520` (`1×` 原生) | **1**（16 帧 RGBA8） | **`0.002 ms`** | **`1.637 ms`** | **611 FPS** |
| **128³ 稀疏微体素球壳 (`test_planet.vxc`)** | `520×520` (`1×` 原生) | **1**（66,156 表面体素） | **`0.001 ms`** | **`3.145 ms`** | **318 FPS** |
| **清明上河图·虹桥（默认 68 角色）** | `1920×1080` (`2×`) | **68**（607 OBB 块） | **`0.173 ms`** | **`3.423 ms`** | **292 FPS** |
| **清明上河图满卷规模（820 角色）** | `1920×1080` (`2×`) | **820**（7,214 OBB 块） | **`1.181 ms`** | **`9.074 ms`** | **110 FPS** |

---

## 📱 跨平台支持与宿主接入

| 平台 / 框架 | 底层图形 API | 原生产物 / 包 | 状态 |
| :--- | :--- | :--- | :--- |
| **iOS**（真机 & 模拟器） | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | 双架构动态 Framework 打包脚本就绪（`cargo xtask package-ios`） |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | 独立 Gradle Library 与 JNI 视图就绪（需本机 Android NDK/SDK） |
| **React Native / Expo** | **Metal / Vulkan**（原生独立帧循环） | [`@voxlet/react-native`](./packages/react-native) (`<VoxletView />`) | TS 包与 Expo Fabric 原生桥已通过构建 |
| **Web 浏览器** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) + [`apps/studio`](./apps/studio) | `pnpm run build:ts` 全量编译通过 |
| **macOS / Windows / Linux** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) (`voxlet`) | **已在 macOS Metal 完成全部功能实跑与验证** |

---

## ⚡ 快速校验与构建

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm run build:ts
```

## 📄 开源协议

本项目采用 [MIT](https://opensource.org/licenses/MIT) 或 [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) 双重许可协议，任选其一即可。
