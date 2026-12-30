# Voxlet 官网 · 第一颗光

[官网](https://zhangjiadi225.github.io/voxlet/)从标题末尾的一颗光开始。3.25 秒内，夜空逐层显出港湾、列车和窗内的龙女孩。随时向下滚动都可以进入故事。停在港湾时，试着点一下天空里的红帆。

1. 第一次向下滚动，镜头推到窗前。女孩挥手、摊开手，吊灯上的一颗光落进她的掌心。3.45 秒时停在画板。
2. 可以直接使用星星，也可以在 9×9 画板上改色、拖动绘制、撤销或清空。同色再点会擦除。点亮灯笼或继续向下滚动，空画板会使用默认星星。
3. 点亮后连续播放 14.5 秒。她从窗台向左上方跑出画面，港湾从右侧开始解体。黑暗中，画板上的光在中央亮起，照出新世界。她从左侧半空跃入，踏上第一块石板向右奔跑。桥面、灯柱和浮岛随脚步生长。镜头水平跟拍、拉远，露出红帆和海面。灯芯里的光经过桅杆与山顶的窗，成为片尾标题的句点。点句点可再次点亮窗灯。自绘图案可在片尾保存为 9×9 透明 PNG（无损图片）。回退和重播会保留本页绘画，刷新页面后重置。

## 本地运行

安装工作区依赖后，在仓库根目录构建运行时和支持编译的 WASM（浏览器直接运行的引擎模块）。已有同一份源码生成的 Studio 引擎时，可以直接复制到官网目录，持续集成也复用这份构建。

```sh
pnpm run build:ts
mkdir -p apps/website/wasm
cp -R apps/studio/wasm/. apps/website/wasm/
pnpm --filter @voxlet/website dev
```

如果没有同版本的 Studio 引擎，使用 `pnpm --filter @voxlet/website run build:wasm` 独立生成官网引擎，再运行开发服务。引擎变更后重新生成或复制完整目录，包含加载脚本、二进制和类型声明。可用 `VOXLET_WASM_DIR` 为开发、打包和测试指定另一份匹配的完整引擎目录。类型检查读取 `apps/website/wasm/` 的声明。静态资源使用相对路径，可通过 `VITE_BASE_PATH` 指定子目录。

滚轮、滑动和方向键都能前进或回退。播放中继续同向滚动会保持原速度，反向滚动从当前画面回退。点击 `Skip` 可以直接到达画板或片尾。空格暂停或继续，点左上角标志或按 `Home` 重播。音效默认关闭。系统开启减少动态效果时直接到达下一处停留画面。开发时可用 [开场单独预览](http://127.0.0.1:5174/?act=1) 循环观看第一秒。

## 目录与维护边界

以下路径均相对于 `apps/website/`。官网使用工作区的 `@voxlet/web/runtime`（负责页面和引擎之间的指令、画面与导出数据），由 `wasm/` 下的本地引擎负责读取场景、绘制和编译。

| 目录 | 负责的内容 |
| --- | --- |
| `src/main.ts`、`src/story/` | 页面入口、交互、分镜时钟和资源地址。分镜只读取角色的时间定义，不加载角色绘制逻辑 |
| `src/stage/`、`src/dragon/` | 舞台、窗前女孩、出窗上行轨迹和侧视角色的骨骼步态 |
| `src/light/` | 画板、调色、撤销和下载。掌心、灯芯和片尾共用同一份像素和颜色 |
| `src/journey/`、`src/landscape/` | 港湾消散、桥面生长、行进路线、远景实体生长、红帆归航与水面倒影 |
| `src/engine/` | 官网与引擎之间的场景装载、投影、实时光效和兼容播放 |
| `public/art/` | 三个主线场景和两套独立姿势的粒子模型。地址由 `src/story/assets.ts` 管理 |
| `assets/plates/` | 港湾、地平线、浮岛和兼容动作的无损像素卡片。`scripts/plates.mjs` 在开发请求或构建时读取卡片，生成浏览器画布所需的临时资源，并按比例绘制网站图标 |
| `src/director.ts`、`scripts/sync-assets.mjs` | 仅在开发时从源码导出，按一批素材同步到对应目录 |
| `assets/` | 原画记录、独立角色、实体目录和源稿快照。`scripts/scene-sources.mjs` 在开发和构建时从已有归档提取窗口分件，浏览器无需下载整个归档 |

## 按改动找到源头

智能体直接修改官网源码。保存后在开发服务中重新加载页面。网页没有单独的编辑状态，恢复时还原相应源文件和配套导出物。

| 要改什么 | 修改位置 | 联动关系 |
| --- | --- | --- |
| 文案、链接、横竖屏排版 | `index.html`、`src/style.css` | 同步检查 `src/story/shots.ts` 中的读屏描述 |
| 两次滚动、暂停、回退、重播 | `src/story/controls.ts` 接收操作，`transport.ts` 推进时钟 | 托起光点后等待新手势，停留时间不计入后续动作 |
| 节奏、镜头、灯光 | `src/story/direction.json`、`shots.ts` | `walker` 调整跟拍大小，`bridgeY` 调整桥面高度。仅调片尾用 `finalTilt` 和 `finalScale` |
| 出窗、上行与出画 | `src/stage/flight.ts`、`src/journey/dissolve.ts` | 用真实窗台、步幅和离地时刻定位六级踏板。港湾画面按小格取色，遮罩和碎片共用消散时间 |
| 黑场与新世界 | `src/engine/seed.ts`、`src/journey/world.ts`、`src/journey/motion.ts` | 同一颗三维光点展开为自绘图案，光波揭开星空。侧视角色从左侧画外起步，落地与跑步共用同一条动作轨道 |
| 水平跟拍与红帆 | `src/journey/tide.ts`、`src/landscape/layout.ts`、`src/engine/voyage.ts` | 帆船、岛屿和水面倒影共用当帧远景。手提灯、桅杆、窗口和标题句点决定光点路线 |
| 窗前表情和挥手 | `src/stage/greeting/` 中的 `motion.ts` 管动作，`art.ts` 管分件，`smile.ts` 和 `blink.ts` 管表情画格 | `scene.ts` 从同一套动作导出独立角色，`src/stage/home.ts` 把她放回窗前 |
| 单个舞台实例 | `src/stage/placement.json` | 使用实例名。位移相对父级，角度以度计，缩放围绕自身支点 |
| 整套舞台画稿 | 原稿或 `src/stage/edits/<id>.json` | 同名文件优先。保留实体编号、画格数、尺寸和图层名 `art` |
| 落桥、跑步、收步 | `src/dragon/timing.ts` 管时长和脚步时刻，`study/gait.ts`、`study/tracks.ts` 管步态，`src/journey/motion.ts` 管行进 | 人物、脚步光效和导出轨道共用取景比例 |
| 浮岛、建筑、树、瀑布 | `src/landscape/catalog.ts`、`layout.json`、`edits/<id>.json` | 目录定义层级与生长区间，布局控制位置、缩放、延迟和隐藏。造型与改色属于实体 |
| 粒子、抬镜、点亮窗灯 | `src/journey/dissolve.ts`、`islands.ts`、`src/engine/voyage.ts`、`src/engine/light.ts` | 复用灯芯、山顶窗和手中光点的投影。片尾立方体在 `src/engine/source.ts` |

例如，只移动一盏花灯，在 `src/stage/placement.json` 中为 `post_9` 写入 `{"x":8,"y":0,"angle":0,"scale":1,"hidden":false}`。要改变全部 36 盏，修改 `src/journey/street.ts` 的 `post` 原稿或提供 `src/stage/edits/post.json`。播放包中用于排序的前缀不属于实例名。

## 预览和导出

访客直接载入 `public/art` 中的三个场景。[跑步预览](http://127.0.0.1:5174/character.html)复用 `after-rain.vxc` 中的侧视骨架。港湾远景、窗台遮挡和兼容播放还需要在二维画布上合成画格，开发服务器和构建过程会从 `assets/first-light-sources.zip` 按舞台顺序读取 39 个分件，生成仅含分件顺序、尺寸和角色编号的 `art/window.json`。浏览器从同一份 `welcome.vxc` 还原画格和支点，二维画布和三维舞台共用场景文件。修改画稿后需成套同步场景和归档，检查两者是否一致可在官网目录运行 `node --test scripts/scene-sources.test.mjs`。

[源稿预览](http://127.0.0.1:5174/?director)默认从 `welcome.vxc` 读取全部窗口分件与反打镜头，结合归档中的侧视女孩和当前动作代码生成场景。归档中的分层清单只保存角色编号、画格名、裁切范围和动作。若要单独编辑，从仓库根目录执行 `VOXLET_WASM_DIR=apps/website/wasm node scripts/authoring/layer-source.mjs apps/website/assets/greeting.vxc /解压目录/objects/actors/greeting.json target/greeting.json`。需要从本机原画重新切件时，将 `VOXLET_ARTWORK_DIR` 设为保留仓库相对路径的备份根目录，再启动开发服务。服务只读取该目录下 `apps/website/public/art/` 内的 `home.png`、`greeting.png` 和 `courier.png`。启用原画时请使用默认的本机回环地址。原画不会被复制到构建产物。

[独立姿势](http://127.0.0.1:5174/character.html?study&compare)按需载入 `courier-stand.vxc` 或 `courier-stride.vxc`。普通对照视图左侧固定模型正面，右侧可拖动。配置原画目录后打开[原画对照](http://127.0.0.1:5174/character.html?study&director&compare)，左侧显示本机画稿，右侧从原画重新生成。此页可分别调用 `await window.voxlet.file('courier-stand.vxc')` 和 `await window.voxlet.file('courier-stride.vxc')`，将两个结果按原名保存到单独的导出目录。按下面的步骤准备命令行工具后，从仓库根目录执行 `pnpm --filter @voxlet/website sync:assets /绝对路径/导出目录 --poses` 即可只更新两套姿势，主线归档保持不变。

主线完整导出需要 WebGPU（浏览器实时图形接口）。在官网首页的源稿预览等待 `window.voxlet` 就绪，在浏览器上下文中调用以下方法。

```js
const film = window.voxlet
film.chapters                       // 章节及毫秒数
await film.seek(film.chapters.Hello) // 定格到掌心画板，亦可传任意毫秒值
film.entity('post')                  // 读取一份可编辑的实体源稿
film.files                          // 支持的文件名
const data = await film.file('welcome.vxc') // 返回 Blob（浏览器内的文件数据）
```

导出前检查 `#stage` 的 `data-engine`、`data-stage` 和 `data-world`，确认相应场景已加载。智能体可读取 `data.text()` 解析文本，或通过 `URL.createObjectURL(data)` 取回二进制文件，保存后用 `URL.revokeObjectURL` 释放地址。

### 同步一批素材

港湾首屏会预加载由 `harbor.vxc.br` 生成的画面。即使浏览器没有 WebGPU，也能用二维画布显示布景和侧视动作。更换布景时，在仓库外准备原尺寸 1672×941 的标准色彩空间 RGBA8 图像（每个颜色通道和透明度各占 8 位）。例如，在仓库根目录运行 `target/debug/voxlet dissect-sprite /绝对路径/harbor.png --hand-drawn --id harbor --out-vxc target/harbor.vxc`，用 `target/debug/voxlet check target/harbor.vxc` 检查，再运行 `node scripts/authoring/preview-card.mjs target/harbor.vxc apps/website/assets/plates/harbor.vxc.br`。后缀 `.br` 表示离线卡片经过 Brotli 无损压缩。地平线和浮岛分别使用 `horizon` 和 `islands` 作为名称。原稿与临时图像保留在本机。

在仓库根目录运行 `cargo build --locked -p voxlet-cli` 准备工作区命令行工具。同步脚本使用 `target/debug/voxlet`，也可用 `VOXLET_BIN` 指定同一版本的可执行文件。每个场景都会先在临时目录执行 `voxlet build 输入文件 --compact --out 输出文件` 进行无损压缩，再用 `voxlet check` 校验。本批次通过校验后才写入网站目录。

1. 在同一次源稿预览中，按 `film.files` 逐个取回四个场景和五份 JSON（结构化源稿和轨道），用原文件名保存到同一空目录。若 `after-rain.vxc` 改变，同时保存临时的 `stride.png`。脚本按 13×13 的网格逐行导入，每格 384×384，保留全部透明边距。动作未变时可省略图集。
2. 在仓库根目录运行 `pnpm --filter @voxlet/website sync:assets /绝对路径/导出目录`。脚本使用系统的 `zip` 命令，核对当前分镜设置、摆放和远景布局，再同步下表中的文件。它会从这批源稿生成 `assets/catalog.json` 和 `assets/first-light-sources.zip`，后者还包含动作轨道、脚步、`assets/PROMPTS.md` 和仓库许可。
3. 确认差异只涉及预期文件。每个变动的场景交付前用 `voxlet check` 检查，并查看 `voxlet render-qa` 渲染结果。预设依次为 `harbor`、`portrait`、`street` / `ember` 和 `landscape`。用普通访客入口验收播放效果。

| 改动 | 需要同步的播放素材 | 可导出的源稿 |
| --- | --- | --- |
| 舞台画稿、实例定义、港湾初始摆放 | `public/art/welcome.vxc`，72 份画稿、643 个实例 | `welcome.json` |
| 窗前女孩的分件或表演 | `assets/greeting.vxc`，独立复用的 27 个关节和分件。画稿变化时同时更新舞台 | `greeting.json` |
| 侧视女孩、动作、立方体 | `public/art/after-rain.vxc`，38 关节、7 段动作。兼容画格同步到 `assets/plates/stride.vxc.br` | `after-rain.json` |
| 远景实体 | `public/art/landscape.vxc`，59 个有局部坐标和生长遮罩的实体 | `landscape.json` |

只改网页文字或样式，直接保存源码即可。镜头或节奏变化会影响每秒 30 次采样的 `performance.json`。交付时一并同步，避免轨道与播放效果脱节。当前目录共包含 134 个可复用实体。

## 单独调整窗前表演

角色时间从她注意到来访者时开始。`src/stage/greeting/timing.ts` 的 `beats` 定义动作交接点，`motion.ts` 的 `greet` 接收角色支点、动作时间、呼吸时间、视线目标和减少动态效果偏好。先用固定镜头检查 `assets/greeting.vxc` 的 `portrait` 预设。完整表演 `greet` 长 4.4 秒，也可以分段复用。

| 动作 | 角色时间 | 官网时间 |
| --- | --- | --- |
| `notice` 抬眼、眨眼、抬头 | 0–0.8 秒 | 0.42–1.06 秒 |
| `wave` 抬手、翻掌、挥手、收住 | 0.8–2.7 秒 | 1.06–2.57 秒 |
| `offer` 看向掌心、托光 | 2.7–4.4 秒 | 2.57–4.27 秒，3.45 秒停住等绘画 |
| 取灯、跃出、踏上光阶 | 侧视角色接替 | 4.27 秒起身，4.75 秒跃出，5.39 秒踏上第一块光阶 |

改推镜时间用 `src/story/shots.ts` 的 `pushMs`，改她开始回应的时间用 `noticeAt`。`greetingTime` 把官网时间映射到独立角色动作。转身时，窗台同时遮住正面和侧视角色的身体。侧视角色拿到提灯后，由引擎按当前帧灯芯关节的位置投射光点。

## 动作和验收要点

- 主线 17.95 秒，开场和访客停留时间另计。开场时滚动，显影与推镜重叠。挥手和出发时分别连续滚动，确认同向输入保持原速度。检查画板的笔画、反向回看后保留的图案和片尾下载。
- 4.96 秒港湾从右侧开始解体。5.39 秒后每隔 320 毫秒交替落脚，6.99 秒踩上最后一块立方体。检查鞋底与踏板支撑，出画时看围巾和尾巴能否完全离开屏幕。
- 7.75 秒进入黑暗，7.91 秒中央出现第一颗光，8.50 秒展开夜空，8.79 秒从左侧画外进入落桥轨迹。9.85 秒脚掌接触桥面，此时镜头水平速度与跑步速度相等。检查影子、落地缓冲、第一步、头发和提灯。
- 13.69 秒开始减速，14.61 秒收步。此后继续拉远，观察红帆、倒影和手中光点。17.15 秒光点抵达标题，17.95 秒停在片尾。反向滚动和重播都沿用同一个分镜时钟。兼容播放使用同源分件、表面点和预先导出的动作画格。
- [跑姿预览](http://127.0.0.1:5174/character.html?motion)支持慢放和收步。[角色对照](http://127.0.0.1:5174/character.html?study&compare)用于检查造型。步态参考 [Hinoe 的作画示范](https://www.palmie.jp/lessons/166) 和 [Jason Martinsen 的跑步循环教程](https://www.animationmentor.com/blog/animating-dynamic-run-cycles/)。

## GitHub Pages 发布

[官网](https://zhangjiadi225.github.io/voxlet/) 位于项目根路径。[Playground](https://zhangjiadi225.github.io/voxlet/playground/#gallery) 打开精选作品，右上角进入作品库或 [Studio 工作台](https://zhangjiadi225.github.io/voxlet/playground/?studio=style-particle)。开发时单独启动官网也可以通过导航访问线上 Playground。

从仓库根目录按 [Studio 指南](../../docs/studio/README.md) 准备带编译功能的引擎和演示素材。发布脚本会分别构建两套页面，按各自的路径加载静态资源。可选的工厂示例需要提前准备 `showcase/factory/out`。

- `bash apps/studio/scripts/deploy-pages.sh --build-only` 把两个站点放到 `apps/website/dist/`，其中 `playground/` 存放 Studio。预览时将该目录挂载到 `/voxlet/`。
- `pnpm --filter @voxlet/studio run deploy:pages` 构建并发布到 `gh-pages` 分支。仅推送 `main` 不会更新线上站点。
