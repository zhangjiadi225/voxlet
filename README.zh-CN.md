<div align="center">

# VOXLET

**100% 题材无关的 Rust + `wgpu` 跨平台混合像素世界、多状态 3D 动态头像与动画编排引擎**

[![Rust](https://img.shields.io/badge/Rust-2021_Edition-DEA584?logo=rust&logoColor=white)](./Cargo.toml)
[![wgpu](https://img.shields.io/badge/GPU-wgpu_24_(Metal_%C2%B7_Vulkan_%C2%B7_DX12_%C2%B7_WebGPU)-5C7CFA)](./crates/voxlet-gpu)
[![Benchmark](https://img.shields.io/badge/实测性能-头像_567_FPS_%C2%B7_虹桥_231_FPS_%C2%B7_820人满卷_92_FPS-FF6B35)](./docs/BENCHMARK_REPORT.zh-CN.md)
[![React Native](https://img.shields.io/badge/React_Native_%2F_Expo-Fabric_原生直连-61DAFB?logo=react&logoColor=black)](./packages/react-native)
[![WebAssembly](https://img.shields.io/badge/Web-WASM_%2B_WebGPU-654FF0?logo=webassembly&logoColor=white)](./packages/web)
[![License](https://img.shields.io/badge/License-MIT_%2F_Apache--2.0-2EA043)](./Cargo.toml)

**[English](./README.md)** · **简体中文** · **[📊 官方性能评估报告](./docs/BENCHMARK_REPORT.zh-CN.md)**

[多状态动态 3D 头像矩阵](#-多状态动态-3d-头像与破圈名人动作矩阵) · [清明上河图长卷](#-宏大长卷世界与多角色空间协同编排) · [核心特性](#-为什么选择-voxlet) · [混合 GPU 架构](#-四原语混合-gpu-架构) · [性能报告摘要](#-官方实测性能摘要) · [跨平台接入](#-跨平台支持与宿主接入) · [快速上手](#-快速上手)

<br />

<img src="./docs/media/qingming-living-scroll.gif" width="100%" alt="Voxlet 官方标杆长卷 — 《清明上河图·汴水虹桥过船》实机 Metal GPU 渲染动图" />

<sub>
  <b>官方宏大长卷标杆 —— 《清明上河图·汴水虹桥过船》本机 Metal GPU 实机直出</b><br />
  76 个贪婪网格化 <code>32³</code> 稀疏区块 · 677 个 GPU 3D-DDA 光线步进动态体素块 · 56 张风场 2.5D 像素卡 · 68 名双骨骼 IK 自主市民与漕船 · 完整世界压缩后仅 <b>63.2 KB</b>（<code>.vxc</code>），1080p 稳定 <b>231 FPS</b>。
</sub>

</div>

---

## 🎭 多状态动态 3D 头像与破圈名人动作矩阵（`examples/packs/iconic-avatars`）

想给你的 **AI Agent 客户端、对话助手、直播挂件、React Native 移动应用或游戏** 嵌入一个**比单张静态 PNG 图标还小（仅 `11 KB`）、却能跑满 `120Hz` 且支持实时状态切换的真 3D 像素角色**？

传统 2.5D 切片堆叠一旦做跳跃、转身或大幅挥舞道具就会出现“百叶窗断层”。而在 Voxlet 的 **单次 Draw Call 实例化 OBB 3D-DDA 体素光线步进管线** 下，以下 4 位破圈角色每位均内置 **3 套语义化实时切换动作方案**（`思考/审视态` · `演说/输出态` · `大招/欢呼态`，4 名角色共 29 个 `.vox` 部件 + 12 套骨骼动作打包为 `iconic-avatars.vxpack` 总体积仅 **`11.0 KB`**）：

<div align="center">

| 角色与骨骼 ID | 🧠 动作方案一：`思考 / 侦察态` | 💬 动作方案二：`演说 / 输出态` | 🔥 动作方案三：`大招 / 欢呼态` |
| :--- | :---: | :---: | :---: |
| **齐天大圣·悟空**<br>`wukong_rig` | <img src="./docs/media/wukong-think.gif" width="184" alt="悟空金鸡独立搭凉棚" /><br>`think_cloud_lookout`<br><sub><b>金鸡独立·立棍手搭凉棚</b>左右远眺（极适合 AI 检索/思考态）</sub> | <img src="./docs/media/wukong-active.gif" width="184" alt="悟空360度耍棍花" /><br>`active_staff_whirl`<br><sub>发光如意金箍棒 <b>360° 连续三维耍棍花</b>（适合流式输出态）</sub> | <img src="./docs/media/wukong-ult.gif" width="184" alt="悟空腾空立棍劈山" /><br>`ult_sky_cleave`<br><sub>黑神话风<b>腾空跃起·双手蓄力劈棍</b>（适合任务完成高光态）</sub> |
| **练习生·篮球少年**<br>`idol_hooper_rig` | <img src="./docs/media/idol-dribble.gif" width="184" alt="练习生胯下交叉运球" /><br>`dribble_crossover`<br><sub>低姿左右手<b>快速交叉拍球</b>（3D 篮球精确落地回弹）</sub> | <img src="./docs/media/idol-dance.gif" width="184" alt="练习生铁山靠" /><br>`dance_tieshankao`<br><sub>左手夹球、连续脆响<b>“铁山靠”撞肩律动</b></sub> | <img src="./docs/media/idol-ult.gif" width="184" alt="练习生360度转身暴扣" /><br>`ult_windmill_dunk`<br><sub>原地起跳 <b>360° 空中转体双手大风车暴扣</b>（可见背部 X 背带）</sub> |
| **Donald Trump**<br>**特朗普**<br>`trump_rig` | <img src="./docs/media/trump-point.gif" width="184" alt="特朗普抱臂审视与指人点赞" /><br>`think_point`<br><sub>抱臂歪头审视 → 突然<b>前倾指人 + 高举大拇指点赞</b></sub> | <img src="./docs/media/trump-talk.gif" width="184" alt="特朗普手风琴演说" /><br>`talk_accordion`<br><sub>经典双手开合<b>“拉手风琴”演说</b> + 超长红领带摆动</sub> | <img src="./docs/media/trump-ult.gif" width="184" alt="特朗普YMCA摇摆舞" /><br>`celebrate_ymca`<br><sub>标志性双拳交替上举 <b>YMCA 左右扭胯拉票舞</b></sub> |
| **皮衣老黄**<br>**Jensen Huang**<br>`jensen_rig` | <img src="./docs/media/jensen-think.gif" width="184" alt="老黄推黑框眼镜审视芯片" /><br>`think_inspect_chip`<br><sub>单手托卡、右手抬起<b>推黑框眼镜</b>端详架构</sub> | <img src="./docs/media/jensen-talk.gif" width="184" alt="老黄发布会秀显卡" /><br>`talk_keynote_reveal`<br><sub>黑色机车皮衣 GTC 发布会双手展示<b>发光双风扇 RTX 显卡</b></sub> | <img src="./docs/media/jensen-ult.gif" width="184" alt="老黄算力全开高举显卡欢呼" /><br>`celebrate_overclock`<br><sub>算力全开！像举起大力神杯一样<b>双手过顶高举发光核弹显卡跳跃欢呼</b></sub> |

<img src="./docs/media/iconic-allstars-stage.gif" width="100%" alt="破圈名人堂四角色同台飙戏动图" />
<sub><b>破圈名人堂同台剧场（`examples/scenes/iconic-allstars-stage`）</b> —— 4 套独立双骨骼 IK 角色（46 个动态体素包围盒）由 <b>单次 Instanced GPU Draw Call</b> 同步驱动。</sub>

</div>

### 5 行代码接入 React Native / Web，把 AI 状态直接绑定到角色动作

通过 `@voxlet/protocol` 的 `playActorClip` 指令，宿主应用可根据 LLM 思考、流式生成或任务完成状态**毫秒级切换任意角色的动作方案**，全程零逐帧 JS 桥接开销：

```tsx
import { VoxletView } from '@voxlet/react-native'; // Web 端直接替换为 '@voxlet/web' 的 <VoxletStage />

export function AgentCompanionAvatar({ status }: { status: 'thinking' | 'streaming' | 'done' }) {
  const clipId =
    status === 'thinking'  ? 'think_cloud_lookout' :
    status === 'streaming' ? 'active_staff_whirl'  : 'ult_sky_cleave';

  return (
    <VoxletView
      style={{ width: 120, height: 120 }}
      bundleUri="file:///.../avatar-wukong.vxc" // 仅 11.6 KB！实测 567 FPS（CPU 仅 0.012 ms/帧）
      packet={{ cmd: 'playActorClip', actor_id: 'hero_avatar', clip_id: clipId }}
    />
  );
}
```

---

## 🏯 宏大长卷世界与多角色空间协同编排（`examples/packs/song-bianjing`）

所有宋代营造与人物船只素材均作为外部独立资产包 **`song-bianjing.vxpack`（仅 `4.3 KB`）** 分发（内含 11 个标准 MagicaVoxel `.vox` 模型、2 张 `.png` 2.5D 像素卡与 3 套 `.rig.json` 骨骼动作库），供不同场景零拷贝复用：

| **宋画绢本青绿白昼 (`night_blend = 0.0`)** | **汴京元宵万家灯火 (`night_blend = 0.92`)** |
| :---: | :---: |
| <img src="./docs/media/qingming-scroll-day.png" width="100%" alt="清明上河图白昼长卷" /> | <img src="./docs/media/qingming-scroll-night.png" width="100%" alt="清明上河图元宵夜景" /> |
| <sub>纹素对齐斜轴散点长卷相机（零亚像素闪烁）、1px 赭墨轮廓描边与风场垂柳招幌</sub> | <sub>孙羊正店二楼花窗透光、街面灯笼光斑与汴河水面像素级实时倒影</sub> |

| **四幕空间触发剧情编排（`虹桥落桅过船`）** | **同一资产包跨场景复用（`waterside-tavern`）** |
| :---: | :---: |
| <img src="./docs/media/qingming-choreography-4panel.png" width="100%" alt="虹桥落桅过船四幕编排" /> | <img src="./docs/media/waterside-tavern-day.png" width="100%" alt="汴水临河酒肆小景" /> |
| <sub>漕船驶入 `ActorXWindow` 区间时，24 体素高船桅平滑后仰俯平 `72°` 穿过镂空贯木拱虹桥，桥面 10 名围观市民同步转身探看指点，出桥后船桅自动重新升起</sub> | <sub>轻量入门场景《汴水临河酒肆小景》（`43.7 KB` `.vxc`），零重复资产直接引用 `song-bianjing` 资产包</sub> |

---

## 🚀 为什么选择 Voxlet？

1. **真 3D 四原语混合像素管线（彻底告别 2.5D 切片断层）**
   - **`SparseWorldChunk`（`32×32×32` 稀疏世界区块）**：按 `8³` 位掩码子块压缩，视锥剔除 + 跨区块贪婪四边形网格化（Greedy Meshing）+ 4 阶体素拐角 AO，原生支持镂空拱桥与敞轩酒楼内部穿行。
   - **`VoxelBrickAsset`（GPU OBB 3D-DDA 动态体素部件）**：在开启背面剔除的有向包围盒内由片元着色器逐像素做 3D-DDA 光线步进并写入精确 `@builtin(frag_depth)`，支持 `twist_yaw` 躯干扭转、实时自阴影与单实例色板重映射。
   - **`PixelCardAsset`（2.5D 风场深度像素卡）**：参与真实三维深度遮挡的像素挂旗与垂柳帘幕，由 GPU 步进风场驱动飘动。
   - **`EnvironmentSpec`（流体水面、多层高程桥面与色带光照）**：解析式汴河水波、船首/桥墩接触白沫、屏幕空间平面倒影、4 阶色带多灯笼照明及 `< 0.1 ms` 全屏 1px 描边。

2. **100% 题材无关内核 + `.vxpack` 可复用资产包体系**
   引擎核心 `crates/*` **零硬编码题材、零内置预设**。色板、标准 MagicaVoxel `.vox` 模型、`.png` 像素卡与 `.rig.json` 四元数/IK 骨骼封装为独立资产包（`pack.json` 源码目录或 LZ4 `.vxpack` 二进制包）。

3. **持续自治生活模拟 + 导演级空间协同编排**
   - **持续生活模拟**：弧长参数化 `NavSpline` 闭合样条寻路 + 步幅速度自动匹配（零滑步）+ `SplineStop` 驻足作揖 + `ElevatedDeckSpan` 多层桥面高程吸附（桥上行人如织、桥下漕船穿行）。
   - **导演编排系统**：通过 `ActorXWindow` 或 `TimeWindow` 声明式触发骨骼旋转覆写（`BoneRotationOverride`）与群体围观反应（`CrowdReaction`）。

4. **参考 `longbridge/nsh` 的原生移动端、React Native 与 WebGPU 嵌入架构**
   单一 Rust + `wgpu` 运行时直连各端原生 GPU 图层（iOS `CAMetalLayer` + `CADisplayLink`、Android `TextureView` / `ANativeWindow` + `Choreographer`、Web `<canvas>` WebGPU），`60/120 Hz` 渲染循环与手势完全在原生侧闭环执行。

---

## 🧠 四原语混合 GPU 架构

```mermaid
flowchart LR
    subgraph Authoring["离线创作与独立资产包"]
        VOX["标准 .vox + .png + .rig.json"] --> PACK["独立资产包\n(pack.json / .vxpack VXP1)"]
        PACK --> COMP["voxlet-compiler\n(参数化 CSG + 资产链接 + 连续性校验)"]
        SCENE["声明式场景\n(scene.json)"] --> COMP
        COMP --> VXC["紧凑世界包\n(.vxc VXC1 · LZ4 + FNV64)"]
    end

    subgraph Runtime["零 GC 纯 Rust 运行时内核"]
        VXC --> SIM["voxlet-sim\n(四元数骨骼 · 双骨骼 IK · 样条寻路 · 导演编排)"]
        SIM --> SNAP["SimFrameSnapshot"]
        SNAP --> P1["Pass 1: 统一像素 G-Buffer\n1A 贪婪网格块 · 1B OBB 3D-DDA · 1C 风场像素卡"]
        P1 --> P2["Pass 2: 风格化合成\n水面倒影/白沫 · 4 阶色带灯光 · 1px 轮廓描边"]
        P2 --> P3["Pass 3: 锐利像素放大\n纹素对齐相机 & Nearest 整数倍上采样"]
    end

    subgraph Hosts["跨平台原生宿主接入 (voxlet-ffi)"]
        P3 --> IOS["iOS Metal\nVoxletKit.xcframework"]
        P3 --> AND["Android Vulkan\nvoxlet.aar (TextureView)"]
        P3 --> RN["React Native / Expo\n@voxlet/react-native"]
        P3 --> WEB["Web WASM + WebGPU\n@voxlet/web + Studio"]
        P3 --> CLI["无头 GPU 命令行\nvoxlet render-qa / bench"]
    end
```

---

## 📊 官方实测性能摘要

> 完整 `1 → 1,600` 角色扩展曲线、`720p → 2560×1440` 分辨率矩阵、跨端二进制体积审计与一键复现命令详见 **[`docs/BENCHMARK_REPORT.zh-CN.md`](./docs/BENCHMARK_REPORT.zh-CN.md)**。

基于 **Apple M4**（`macOS 26.6.2`，`rustc 1.100.1 --release`，原生 Metal 后端，`2×` 整数像素放大，每帧严格执行 `wgpu::Maintain::Wait` 同步等待 GPU 完成）实测：

| 负载档位 | 输出分辨率 | 同屏 IK 角色数 | 每帧光线步进 OBB 体素块 | CPU 模拟 + IK (`p50`) | 含 GPU 同步总帧耗时 (`p50`) | 稳定帧率 (`p50`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **1:1 动态头像微件 (`avatar-wukong`)** | `240×240` | **1** | 13 | **`0.012 ms`** | **`1.763 ms`** | **567 FPS** |
| **清明上河图·虹桥（默认 68 角色）** | `1920×1080` | **68** | 607 | **`0.227 ms`** | **`4.325 ms`** | **231 FPS** |
| **汴河繁华街区（中等人群）** | `1920×1080` | **250** | 2,294 | **`0.750 ms`** | **`5.214 ms`** | **192 FPS** |
| **高密节庆人流（密集人群）** | `1920×1080` | **500** | 4,466 | **`1.225 ms`** | **`7.805 ms`** | **128 FPS** |
| **清明上河图全卷满编（814+ 人）** | `1920×1080` | **820** | 7,214 | **`1.945 ms`** | **`10.812 ms`** | **92 FPS** *（720p 100 FPS / 2K 84 FPS）* |
| **双倍全卷极限压力测试** | `1920×1080` | **1,600** | **14,044** | **`3.844 ms`** | **`21.896 ms`** | **46 FPS** |

- **超轻量可分发包体**：`song-bianjing.vxpack` = **`4.3 KB`** · `iconic-avatars.vxpack`（4 角色 / 29 个 `.vox` 部件 / 12 套动作）= **`11.0 KB`** · `avatar-wukong.vxc` = **`11.6 KB`** · 完整 `qingming.vxc` = **`63.2 KB`**。

---

## 📱 跨平台支持与宿主接入

| 平台 / 框架 | 底层图形 API | 原生产物 / 包 | 当前实证状态 |
| :--- | :--- | :--- | :--- |
| **iOS**（真机 & 模拟器） | **Metal** (`CAMetalLayer` + `CADisplayLink`) | [`native/ios`](./native/ios/VoxletKit.swift) → `VoxletKit.xcframework` | **已实测编出双架构动态库**（`cargo xtask package-ios`，独立 `@rpath` Framework 隔离 Rust unwind 表，零 RN Hermes 冲突） |
| **Android** | **Vulkan** (`TextureView` + `ANativeWindow`) | [`native/android`](./native/android/build.gradle) → `voxlet.aar` | 独立 Gradle Library 工程与 JNI 视图代码已就绪（运行 `cargo xtask package-android` 需本机配置 Android NDK/SDK） |
| **React Native / Expo** | **Metal / Vulkan**（原生独立帧循环） | [`@voxlet/react-native`](./packages/react-native) (`<VoxletView />`) | TS 包与 Expo Fabric 双端原生桥模块均已构建就绪 |
| **Web 浏览器** | **WebGPU** (`wasm32` + `<canvas>`) | [`@voxlet/web`](./packages/web) (`<VoxletStage />`) + [`apps/studio`](./apps/studio) | `voxlet_ffi.wasm`（`1.7 MB`）、`@voxlet/web` 与 `@voxlet/studio` 已编译通过（安装 `wasm-bindgen-cli` 即可生成浏览器 JS 胶水） |
| **macOS / Windows / Linux** | **Metal / DX12 / Vulkan** | [`voxlet-cli`](./crates/voxlet-cli) (`voxlet`) | **已在 macOS Metal 完整实跑**无头出图、资产打包、静态校验与千人级压测 |

---

## 🗂️ 仓库目录结构

```text
voxlet/
├── crates/                         # 纯 Rust 引擎与离线工具链（100% 题材无关、零内置预设）
│   ├── voxlet-format/              #   .vxc（场景包）与 .vxpack（资产包）LZ4 + FNV-1a 64 位二进制协议
│   ├── voxlet-sim/                 #   模块化三维模拟内核：camera / director / skeleton / ik / spline / packet
│   ├── voxlet-gpu/                 #   模块化 wgpu 渲染管线：gbuffer / pipelines / mesher / shaders/*.wgsl
│   ├── voxlet-ffi/                 #   极简运行时导出层：C-ABI (iOS) / JNI (Android) / wasm-bindgen (Web)
│   ├── voxlet-compiler/            #   全参数化 CSG 几何建造、.vox 与 .png 编解码、资产包/场景编译器、校验器
│   └── voxlet-cli/                 #   原生命令行 `voxlet`：pack-build / build / check / render-qa / bench
├── xtask/                          # 跨平台自动化打包器（package-ios / package-android / package-web）
├── native/                         # 纯原生系统 GPU 视图（不依赖 RN 亦可单独嵌入原生 App）
│   ├── ios/                        #   Swift `VoxletAppView` (CAMetalLayer) -> `VoxletKit.xcframework`
│   └── android/                    #   独立 Gradle Library (`VoxletView.kt`) -> `voxlet.aar`
├── packages/                       # TypeScript / React 跨端绑定层
│   ├── protocol/                   #   `@voxlet/protocol` —— Host <-> Rust 引擎指令与事件协议唯一真源
│   ├── web/                        #   `@voxlet/web` —— WASM/WebGPU `<VoxletStage />` 组件
│   └── react-native/               #   `@voxlet/react-native` —— Expo Fabric `<VoxletView />` 原生桥
├── apps/
│   └── studio/                     # `@voxlet/studio` WebGPU 交互式长卷与头像导演工作台
├── docs/
│   ├── BENCHMARK_REPORT.md         # 官方多梯度 Metal GPU 性能与产物体积评估报告 (English)
│   ├── BENCHMARK_REPORT.zh-CN.md   # 官方多梯度 Metal GPU 性能与产物体积评估报告 (简体中文)
│   └── media/                      # 实机无头 GPU 渲染的无损 PNG 与 14 组 24 帧无缝循环 GIF 素材
├── examples/                       # 官方独立资产包与纯数据驱动示例场景
│   ├── packs/
│   │   ├── song-bianjing/          #   北宋汴京营造与市井众生资产包（打包后仅 4.3 KB）
│   │   └── iconic-avatars/         #   多状态破圈角色 3D 头像包：4 角色 × 3 套动作（打包后仅 11.0 KB）
│   └── scenes/
│       ├── qingming-rainbow-bridge/#   官方标杆一：《清明上河图·汴水虹桥过船》（68 角色 + 落桅穿桥协同剧本）
│       ├── waterside-tavern/       #   官方标杆二：《汴水临河酒肆小景》（跨场景复用 song-bianjing）
│       ├── avatar-wukong/          #   多状态 3D 头像：齐天大圣·悟空（搭凉棚 / 360° 耍棍花 / 腾空劈山）
│       ├── avatar-idol-hooper/     #   多状态 3D 头像：练习生（交叉运球 / 铁山靠 / 360° 转身暴扣）
│       ├── avatar-trump/           #   多状态 3D 头像：特朗普（抱臂指人点赞 / 手风琴演说 / YMCA 拉票舞）
│       ├── avatar-jensen/          #   多状态 3D 头像：皮衣老黄（推眼镜审视 / 秀显卡 / 高举显卡欢呼）
│       └── iconic-allstars-stage/  #   破圈名人堂：四角色同台飙戏宽幅剧场
└── skills/
    └── voxlet-craft/               # 配套 AI 创作技能（强制执行 `voxlet check` 与 GPU `render-qa` 视觉验收）
```

---

## ⚡ 快速上手

```bash
# 1. 运行全工作区单元测试与全部官方资产包/场景（含 12 套角色动作）集成校验
cargo test --workspace

# 2. 将源码资产包打包为可独立分发的 .vxpack 二进制包
cargo run --release -p voxlet-cli -- pack-build examples/packs/song-bianjing/pack.json --out target/song-bianjing.vxpack
cargo run --release -p voxlet-cli -- pack-build examples/packs/iconic-avatars/pack.json --out target/iconic-avatars.vxpack

# 3. 编译场景 JSON 为紧凑 .vxc 世界包并执行静态连续性校验
cargo run --release -p voxlet-cli -- build examples/scenes/qingming-rainbow-bridge/scene.json --out target/qingming.vxc
cargo run --release -p voxlet-cli -- check target/qingming.vxc

# 4. 指定任意动作方案（`--clip`）无头 GPU 直出 24 帧无缝循环动态头像 GIF
cargo run --release -p voxlet-cli -- render-qa examples/scenes/avatar-wukong/scene.json --clip think_cloud_lookout --out target/qa-wukong --width 300 --height 300 --upscale 2 --gif-frames 24 --gif-width 200 --gif-height 200 --gif-step-ms 75 --gif-delay-ms 60 --tour

# 5. 运行 1080p 820 名动态角色满卷规模 GPU 性能压测
cargo run --release -p voxlet-cli -- bench target/qingming.vxc --actors 820 --frames 180 --width 1920 --height 1080 --upscale 2

# 6. 构建 TypeScript 跨端包与 Web WASM / iOS XCFramework 二进制产物
pnpm install && pnpm run build:ts
cargo xtask package-web
cargo xtask package-ios
```

---

## 📄 开源协议

本项目采用 [MIT](https://opensource.org/licenses/MIT) 或 [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) 双重许可协议，任选其一即可。
