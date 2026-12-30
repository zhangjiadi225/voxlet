# 星桥信使 · 桌面访客与动作预览

桌面应用和八幕预览共用原画、三维网格、骨架和动作解算。桌面加载编译好的 `src/art/visitor/starbridge.vxc`，角色移动由本机工作区和日常系统决定。[双姿态像素稿](../../src/art/visitor/poses.pixel.json)提供启动时的待机首帧和播放失败时的互动坐姿。已经保存的自定义居民沿用原来的显示逻辑。

运行桌面应用无需原画。仅重新制作素材时，才需将 `VOXLET_ARTWORK_DIR` 指向包含 `apps/desktop-pet/` 的本地原画备份根目录。下文的 `art/` 对应备份中的 `apps/desktop-pet/artwork/star-courier/art/`。

## 造型

- `art/courier.png` 原样取自官网 D 版 `public/art/courier.png`。SHA-256 为 `519fb8e83d5d7428b669b39c257abd21ed8a443ad620dff76c8d286713d684b7`。辫子、袖章、灯、挎包、围巾、龙尾、靴侧和跑步笑口使用这张原图的纹理。已与官网合入主分支的版本比对。
- `art/turn.png` 和 `art/flight.png` 是根据原画补绘的表面纹理。正背面、眼睑、翼膜和遮挡下的轮廓属于本次推定。角色使用一张带骨骼权重的三角网格。头发、耳鳍、尾鳍、衣物和道具都有独立几何。眼皮和笑口使用贴合脸型的局部曲面。
- `geometry.mjs` 约定 Y 向上、Z 朝前，560 个制图单位为一米。立体轮廓由 `portrait.mjs`、`uniform.mjs`、`dragon.mjs` 定义。`glb.mjs` 输出 GLB（三维模型、纹理和骨骼动作打在一起的文件）。袖子、翼和手在采样姿势中拉开。长链在导出时转成相对各自根部的变换，减少逐节旋转压缩造成的末端偏移。

## 表演

`beats.mjs` 管时间、行进和镜头，`stride.mjs` 根据踝部目标解算膝盖，`performance.mjs` 在同一时钟上完成身体、视线、随动和道具动作。沿用官网每 640 毫秒一轮的步频，按新模型的腿长调整了步幅。

| 起始秒 | 动作 |
| --- | --- |
| 0 | 换重心、抬头、微笑 |
| 3.2 | 连续转身 |
| 8.4 | 蓄力起跑、制动 |
| 12.8 | 跑动回望 |
| 16.6 | 展翼、起飞、悬停、降落 |
| 22.8 | 跑出边界、探头、返回 |
| 28.6 | 模拟提起、晃动和放下 |
| 33.4 | 坐下、蜷睡 |

单独播放模型中的动作时角色原地迈步。横向行进、裁切、鼠标轨迹和星灯光晕由预览页控制。审阅稿中第七幕的鼠标是预设表演。桌面接管这一段，由真实按下、拖动、松开和取消事件决定时长和位置。

## 桌面版

`live.mjs` 采样左右跑、回望、转身、展翼、探头、提起、落地、入睡和醒来等独立片段。引擎按关节混合前后姿势。桌面和模型共用 `pace.ts` 的步相和加减速曲线。头部跟随鼠标时只覆盖头和子骨骼。可点区域和灯光依据实际提交的关节位置投影。日常系统只在最后一段动作结束时记录完成，拖动会取消尚未完成的打算。

在本目录使用 Node 24 和工作区的 Voxlet 命令行生成资源。先烘焙网格，再用 `build --compact` 无损压缩表面粒子和动作数据。只更新压缩方式时，可以将现有的 `../../src/art/visitor/starbridge.vxc` 直接作为 `build` 输入，跳过原画和网格生成。桌面端的原生读取器与网页播放器都需支持该压缩方式。

```sh
out=$(mktemp -d)
node --experimental-strip-types live.mjs "$out"
voxlet bake-mesh "$out/desktop.glb" --out-vxc "$out/starbridge.baked.vxc" --resolution 384 --representation surfel --max-surfels 595000 --id starbridge --json
voxlet build "$out/starbridge.baked.vxc" --compact --out "$out/starbridge.vxc" --json
voxlet check "$out/starbridge.vxc"
voxlet render-qa "$out/starbridge.vxc" --out "$out/qa" --clip idle --transparent --width 400 --height 400 --upscale 1 --seek-ms 1800 --gif-frames 0
```

逐段检查采样报告、日景、夜景和四格输出后再替换桌面资源。Mac 上还要在隔离的原生窗口检查待机和飞行时的遮挡。部分系统的内嵌浏览器在只读深度附件上会把后脑和尾巴混到正面。`webkit.ts` 只在桌面访客同步绘制时显式加载并保留上一轮的深度，绘制管线仍然禁止深度写入。原生默认路径验证恢复后可以移除此兼容处理。

## 更新启动与离线姿态

更新正式模型后，在本目录用 Node 24、FFmpeg（图像采样工具）和 Voxlet 命令行重建。脚本用桌面同款镜头渲染待机第零毫秒，再将这一帧和备份中的 `apps/desktop-pet/src/art/visitor/lamplighter.png` 坐姿制作成两帧 256 × 256 的可编辑像素稿。坐姿保留分层轮廓，以支持眨眼、视线和点灯回应。

```sh
out=$(mktemp -d)
node --experimental-strip-types ../visitor.mjs "$out/render"
voxlet craft-pixel ../../src/art/visitor/poses.pixel.json --out-vxc "$out/poses.vxc"
voxlet check "$out/poses.vxc"
for clip in arrival seated; do
  voxlet render-qa "$out/poses.vxc" --out "$out/$clip" --clip "$clip" --transparent --width 360 --height 360 --upscale 1 --gif-frames 0
done
```

## 导出审阅稿

在本目录运行。使用现有 Node、Voxlet 命令行和独立临时目录。可将 `three` 0.187.0 的发行包解开到临时目录用于离线审阅页，保留其许可证。该工具只用于预览。

```sh
out=$(mktemp -d)
node courier.mjs "$out"
voxlet bake-mesh "$out/courier.glb" --out-vxc "$out/study.baked.vxc" --resolution 384 --representation surfel --max-surfels 595000 --id starbridge --json
voxlet build "$out/study.baked.vxc" --compact --out "$out/study.vxc" --json
voxlet check "$out/study.vxc"
node review.mjs "$out" "$THREE_PACKAGE_DIR"
```

`Starbridge.html` 可独立打开。数字 1–8 选幕，空格暂停，方向键逐帧，拖动转动视角。用同版本桌面渲染器录制时，将 `engine.mjs`、`../../wasm/voxlet_ffi.js`、`../../wasm/voxlet_ffi_bg.wasm` 复制到输出目录，通过本机服务打开 `Starbridge.html?voxlet`。这一路使用 Voxlet 的实际角色画面，原网格仅供提灯和指针锚点投影。两路可用同一个 `window.capture(i/30)` 取第 i 帧，共 1200 帧。画面为 1440 × 810。

逐幕运行 `voxlet render-qa` 并检查日景、夜景和四格图。片段编号为 01–08，建议检查片内 1820、2500、1420、1890、3240、2780、1930、5480 毫秒。默认展示镜头会裁掉高处翼尖，完整飞行构图以预览页的动态镜头为准。
