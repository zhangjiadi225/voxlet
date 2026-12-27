# Studio 使用指南

[文档导航](../README.md) · [案例](showcases.md) · [工程与输出](export.md)

Studio 是 Voxlet 的引擎演示和试用入口。用户可以替换角色、试动作、观察效果和导出结果。智能体可以读取相同的源稿、分镜和引擎检查结果，在其他宿主中复现。

## 从顶栏打开「演示库」

英文界面的入口叫 **Playground**。可以按分类浏览，也可以用中英文名称和关键词一起搜索。打开素材会切换到工作台，分镜案例可以先在库里试播。自己的导入文件和工程副本保留在素材库中。

| 分类 | 可以试什么 |
| --- | --- |
| 场景 | [汴河行旅](../../showcase/scenes/qingming-living-scroll/README.md)中有 103 个活动人物。切换到 12 秒拆件与合卷、原色对照或早期体素虹桥，观察同一题材的不同做法 |
| 汴河拆件 | 单独打开 32 件粒子资产中的任意一件，检查桥拱、漕船、摊棚和树木等局部 |
| 风格画廊 | [十种原创风格](../../examples/styles/README.md)可按角色、场景、物件和动效筛选。点击卡片试播，选「打开案例副本」单独编辑。六个平面样例支持局部改色，四个立体和粒子样例的几何源稿见示例目录 |
| 分镜案例 | [试播六个案例](showcases.md)，套用到当前素材、接在已有分镜末尾或打开副本 |
| 互动演示 | 动作连播、跨形态变形、智能体交互、夜景，以及带内置样本的图片和三维模型转换 |
| 角色与模型 | 山海经、两版 VoxBot 和鲸鱼。已有素材工厂产物时，也会列出其中可用的角色和模型 |
| 渲染习作 | 查看巡检机器人和悬浮机器人的平面与三维版本，试用关节形变、多视角、粒子陶壶和两份分层角色 |
| 可编辑源稿 | 打开云端邮差或十份山海经源稿做局部改色。同名播放包与编辑源稿各自使用自己的画面和动作 |
| 视频对比 | 对照原片和粒子重建。缺少本地示例时，可以在对比工具里载入视频 |

分镜、互动演示和素材沿用工作台的注册信息。[场景与习作清单](../../apps/studio/src/registries/playgroundSources.json)列出额外的制作输入，拆件名称和粒子数取自实际生成结果。演示库按当前可用内容计数。非商业场景与素材遵循 [Showcase 使用说明](../../showcase/NOTICE.md)，只允许本地保存的限制仍然生效。

## 先试一次

1. 选择三维 VoxBot，在「动作」中试用维修师或王城卫士。卸下某件装备会留下空挂点，恢复默认会重新采用素材自己的选择。
2. 在「演示库 → 分镜案例」点击「九尾 · 双星加冕」试播。选择「套用到当前素材」保留机器人和它的装备。选「打开案例副本」则保留案例原有角色。
3. 在分镜中修改一次粒子的颜色，重播后观察。用「另存副本」留在本机，用「下载工程」交给另一台设备。只需粒子时可[提取独立效果](export.md)。
4. 要改一件衣服，打开「创作 → 局部改色 → 云端邮差 · 双人组」，按照[源稿示例](../../examples/authoring/airmail/README.md)只修改左侧围巾。单独的播放包通常无法提供这类部件归属。

## 让助手看到相同的内容

- 顶栏的 MCP（供智能体调用工具的协议）面板展示当前场景信息和连接配置。原生命令 `voxlet mcp` 拥有独立会话。需要让助手复查同一场景时，提供相应的素材及分镜，或使用[网页宿主的实时控制接口](../AGENT_RUNTIME.md)。
- 复现一次观察时记录素材、演员、动作、毫秒位置及镜头。先读取实际播放包的 `voxlet inspect --summary --json` 结果。检查画面使用 `voxlet render-qa`，检查动作和特效触发时间使用[精确时钟](../ANIMATION.md#export-at-exact-event-times)。
- 含源稿的工程保留部件归属和保护规则。需要审批的修改仍交回原工程确认。只允许本机查看的素材可以保存在本地副本中。

## 本地运行

在仓库根目录执行以下开发流程。需要 Node.js 22 的近期版本、pnpm、Rust、`wasm32-unknown-unknown` 目标，以及与 `Cargo.lock` 对应的 `wasm-bindgen`。

```sh
pnpm install --frozen-lockfile
pnpm run build:ts
cargo build --locked -p voxlet-ffi --target wasm32-unknown-unknown --features web-compiler
wasm-bindgen --target web --out-dir apps/studio/wasm target/wasm32-unknown-unknown/debug/voxlet_ffi.wasm
pnpm --filter @voxlet/studio run playground
```

最后一条命令会准备示例并启动本地服务。需要 FFmpeg 和可运行 `voxlet render-qa` 的图形环境。默认使用仓库的开发版命令行工具，也可用 `VOXLET_BIN` 指定可执行文件的绝对路径。首次准备需要拆分长卷、检查播放包并渲染封面。脚本会复用输入未变化的长卷，读取可选的 `showcase/factory/out` 产物，并在本地缺少视频时尝试下载示例。

只准备文件可用 `pnpm --filter @voxlet/studio run prepare:assets`。生成的播放包和预览图保存在本地，重新克隆后需要再次准备。后续可用 `pnpm --filter @voxlet/studio dev` 直接启动。开发页面需要 WebGPU（浏览器图形接口）进行实时绘制。静态预览只能用于看参考画面。需要检查源稿编辑时，请加载带 `web-compiler` 的版本。
