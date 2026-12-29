# Voxlet 官网 · 第一颗光

[官网](http://127.0.0.1:5174/)的第一次滚动把镜头从港湾推到窗前。龙女孩发现来访者、微笑、挥手。第二次滚动让她托起光点，画面汇聚、熄灭，留黑 600 毫秒。光点落到桥面，她成形、落地、试步、起跑，沿途的路、浮岛和建筑随脚步生长。收步后，山顶的窗光飞回夜空。点击金色立方体会点亮星弧和沿山窗灯。

工作区依赖就绪后，在仓库根目录运行 `pnpm --filter @voxlet/website dev`。滚轮、滑动和方向键可以前进或回退，空格暂停或继续，点击左上角标志可重播。音效默认关闭。系统开启减少动态效果时直接到达下一处停留画面。

## 目录与维护边界

以下路径均相对于 `apps/website/`。官网通过 `@voxlet/web-full` 调用引擎。改动时只需打开相应目录。

| 目录 | 负责的内容 |
| --- | --- |
| `src/main.ts`、`src/story/` | 页面入口、交互、分镜时钟和资源地址。分镜只读取角色的时间定义，不加载角色绘制逻辑 |
| `src/stage/`、`src/dragon/` | 舞台、窗前女孩与片尾背影，以及出门后的侧视角色和步态 |
| `src/journey/`、`src/landscape/` | 光点转场、行进路线和生长过程，以及远景实体的造型和布局 |
| `src/engine/` | 官网与引擎之间的场景装载、投影、实时光效和兼容播放 |
| `public/art/` | 六张原画、三个访客场景和兼容动作图集。原画文件名由 `src/story/assets.ts` 统一管理 |
| `src/director.ts`、`scripts/sync-assets.mjs` | 仅在开发时从源码导出，按一批素材同步到对应目录 |
| `assets/` | 原画记录、独立角色、实体目录和源稿快照。访客页面不读取这里的文件 |

## 按改动找到源头

智能体直接修改官网源码。保存后在开发服务中重新加载页面。网页没有单独的编辑状态，恢复时还原相应源文件和配套导出物。

| 要改什么 | 修改位置 | 联动关系 |
| --- | --- | --- |
| 文案、链接、横竖屏排版 | `index.html`、`src/style.css` | 同步检查 `src/story/shots.ts` 中的读屏描述 |
| 两次滚动、暂停、回退、重播 | `src/story/controls.ts` 接收操作，`transport.ts` 推进时钟 | 挥手后等待新手势，停留时间不计入后续动作 |
| 节奏、镜头、灯光 | `src/story/direction.json`、`shots.ts` | `walker` 调整跟拍大小，`bridgeY` 调整桥面高度。仅调片尾用 `finalTilt` 和 `finalScale` |
| 窗前表情和挥手 | `src/stage/greeting/` 中的 `motion.ts` 管动作，`art.ts` 管分件，`smile.ts` 和 `blink.ts` 管表情画格 | `scene.ts` 从同一套动作导出独立角色，`src/stage/home.ts` 把她放回窗前 |
| 单个舞台实例 | `src/stage/placement.json` | 使用实例名。位移相对父级，角度以度计，缩放围绕自身支点 |
| 整套舞台画稿 | 原稿或 `src/stage/edits/<id>.json` | 同名文件优先。保留实体编号、画格数、尺寸和图层名 `art` |
| 落地、起跑、脚步 | `src/dragon/timing.ts` 管时长和脚步时刻，`study/gait.ts`、`study/tracks.ts` 管步态，`src/journey/motion.ts` 管行进 | 人物、脚步光效和导出轨道共用取景比例 |
| 浮岛、建筑、树、瀑布 | `src/landscape/catalog.ts`、`layout.json`、`edits/<id>.json` | 目录定义层级与生长区间，布局控制位置、缩放、延迟和隐藏。造型与改色属于实体 |
| 粒子、抬镜、点亮窗灯 | `src/journey/dissolve.ts`、`islands.ts`、`src/stage/overlook.ts`、`src/engine/light.ts` | 复用灯芯、山顶窗和手中光点的投影。片尾立方体在 `src/engine/source.ts` |

例如，只移动一盏花灯，在 `src/stage/placement.json` 中为 `post_9` 写入 `{"x":8,"y":0,"angle":0,"scale":1,"hidden":false}`。要改变全部 36 盏，修改 `src/journey/street.ts` 的 `post` 原稿或提供 `src/stage/edits/post.json`。播放包中用于排序的前缀不属于实例名。

## 预览和导出

访客直接载入 `public/art` 中的三个场景。开发服务的[源稿预览](http://127.0.0.1:5174/?director)用当前源码和原画生成场景。完整导出需要 WebGPU（浏览器实时图形接口）。等待 `window.voxlet` 就绪，在浏览器上下文中调用以下方法。

```js
const film = window.voxlet
film.chapters                       // 章节及毫秒数
await film.seek(film.chapters.Hello) // 定格到挥手结束，亦可传任意毫秒值
film.entity('post')                  // 读取一份可编辑的实体源稿
film.files                          // 支持的文件名
const data = await film.file('welcome.vxc') // 返回 Blob（浏览器内的文件数据）
```

导出前检查 `#stage` 的 `data-engine`、`data-stage` 和 `data-world`，确认相应场景已加载。智能体可读取 `data.text()` 解析文本，或通过 `URL.createObjectURL(data)` 取回二进制文件，保存后用 `URL.revokeObjectURL` 释放地址。

### 同步一批素材

1. 在同一次源稿预览中，按 `film.files` 逐个取回四个场景和五份 JSON（结构化源稿和轨道），用原文件名保存到同一空目录。若 `after-rain.vxc` 改变，同时保存 `stride.webp`。其余情况可省略图集以保留原有压缩结果。
2. 在仓库根目录运行 `pnpm --filter @voxlet/website sync:assets /绝对路径/导出目录`。脚本使用系统的 `zip` 命令，核对当前分镜设置、摆放和远景布局，再同步下表中的文件。它会从这批源稿生成 `assets/catalog.json` 和 `assets/first-light-sources.zip`，后者还包含动作轨道、脚步、`assets/PROMPTS.md` 和仓库许可。
3. 确认差异只涉及预期文件。每个变动的场景交付前用 `voxlet check` 检查，并查看 `voxlet render-qa` 渲染结果。预设依次为 `harbor`、`portrait`、`street` / `ember` 和 `landscape`。用普通访客入口验收播放效果。

| 改动 | 需要同步的播放素材 | 可导出的源稿 |
| --- | --- | --- |
| 舞台画稿、实例定义、港湾初始摆放 | `public/art/welcome.vxc`，72 份画稿、643 个实例 | `welcome.json` |
| 窗前女孩的分件或表演 | `assets/greeting.vxc`，独立复用的 27 个关节和分件。画稿变化时同时更新舞台 | `greeting.json` |
| 侧视女孩、动作、立方体 | `public/art/after-rain.vxc`，38 关节、7 段动作。角色或动作变化时也导出 `public/art/stride.webp` | `after-rain.json` |
| 远景实体 | `public/art/landscape.vxc`，59 个有局部坐标和生长遮罩的实体 | `landscape.json` |

只改网页文字或样式，直接保存源码即可。镜头或节奏变化会影响每秒 30 次采样的 `performance.json`。交付时一并同步，避免轨道与播放效果脱节。当前目录共包含 134 个可复用实体。

## 单独调整窗前表演

角色时间从她注意到来访者时开始。`src/stage/greeting/timing.ts` 的 `beats` 定义动作交接点，`motion.ts` 的 `greet` 接收角色支点、动作时间、呼吸时间、视线目标和减少动态效果偏好。先用固定镜头检查 `assets/greeting.vxc` 的 `portrait` 预设。完整表演 `greet` 长 4.4 秒，也可以分段复用。

| 动作 | 角色时间 | 官网时间 |
| --- | --- | --- |
| `notice` 抬眼、眨眼、抬头 | 0–0.8 秒 | 1.3–2.1 秒 |
| `wave` 抬手、翻掌、挥手、收住 | 0.8–2.7 秒 | 2.1–4 秒，停住等新手势 |
| `offer` 看向掌心、托光 | 2.7–4.4 秒 | 4–5.7 秒，随后进入粒子转场 |

改推镜时间用 `src/story/shots.ts` 的 `pushMs`，改她开始回应的时间用 `noticeAt`。窗景提供角色支点，光点离开掌心后由窗景接管。固定镜头预览时光点留在掌心。

## 动作和验收要点

- 默认主线 31.81 秒，另加访客停留时间。推镜 1.9 秒，约 2.6 秒从手背 `chin_hand` 转为掌心 `wave`，两者共用腕部支点。检查转腕前后的轮廓、袖口和停留时的表情。眼睛各有 49 个视线画格，眼睑各有 12 个眨眼和 5 个微笑画格，嘴型有 29 个画格。
- 落地在 11.70 秒，缓冲 230 毫秒，试步 1000 毫秒，起跑 770 毫秒，13.70 秒起稳定跑步。16 次左右脚循环中两次抬头。近景铜柱遮挡时切换背影。远景和侧视角色是有深度的定向表面，挪开遮挡时检查补景边缘。
- 收步后 4.25 秒开始抬镜。注意窗光、立方体和点击后的灯光位置。手势、遮罩、跨场景衔接和临时光效由官网驱动。在不支持 WebGPU 的环境中也要看首幕、远景生成和跑步，兼容播放使用同源分件、表面点和 159 张预先导出的动作画格。
- [跑姿预览](http://127.0.0.1:5174/character.html?motion)支持慢放和收步。[角色对照](http://127.0.0.1:5174/character.html?study&compare)用于检查造型。步态参考 [Hinoe 的作画示范](https://www.palmie.jp/lessons/166) 和 [Jason Martinsen 的跑步循环教程](https://www.animationmentor.com/blog/animating-dynamic-run-cycles/)。

官网使用 `@voxlet/web-full` 1.2.0。`VOXLET_WASM_DIR` 可指向已有的同版本本地引擎文件夹。静态资源使用相对路径，可通过 `VITE_BASE_PATH` 指定子目录。

## GitHub Pages 发布

[官网](https://zhangjiadi225.github.io/voxlet/) 位于项目根路径。[Playground](https://zhangjiadi225.github.io/voxlet/playground/#gallery) 直接打开演示库，关闭后留在 [Studio 工作台](https://zhangjiadi225.github.io/voxlet/playground/)。开发时单独启动官网也可以通过导航访问线上演示库。

从仓库根目录按 [Studio 指南](../../docs/studio/README.md) 准备带编译功能的引擎和演示素材。发布脚本会分别构建两套页面，按各自的路径加载静态资源。可选的工厂示例需要提前准备 `showcase/factory/out`。

- `bash apps/studio/scripts/deploy-pages.sh --build-only` 把两个站点放到 `apps/website/dist/`，其中 `playground/` 存放 Studio。预览时将该目录挂载到 `/voxlet/`。
- `pnpm --filter @voxlet/studio run deploy:pages` 构建并发布到 `gh-pages` 分支。仅推送 `main` 不会更新线上站点。
