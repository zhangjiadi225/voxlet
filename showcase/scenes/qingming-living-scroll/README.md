# 汴河虹桥 · 清明上河图动态习作

取张择端卷中桥市和漕运交汇的一段，观察船工降桅时桥上、桥下和两岸如何同时活动。构图来自前期像素概念图。人物、行旅、船工、道具和水纹交给 Voxlet 运行。场景仅供非商业展示，取材和授权范围见 [NOTICE.md](NOTICE.md)。过程、性能与已知问题见 [评估记录](EVALUATION.md)。

## 三个可独立播放的场景

| 生成文件 | 时长 | 画面构成 |
| --- | --- | --- |
| `bianhe-particles.vxc` | 40 秒 | 主场景。31 个静态分区和两条共用船体的船。人、驮畜、桅杆、索具、水纹使用动画像素卡。 |
| `bianhe-gallery.vxc` | 12 秒 | 纯粒子拆装。每件各取一次，在第 6 秒排成四行，再回到画中。无底图、无像素卡。 |
| `bianhe.vxc` | 40 秒 | 画质和性能对照。保留原色空景、两层遮挡和透明船体，人物与主场景共享运动轨道。 |

主场景中的 103 个人物包括 41 名往返行人、15 名摊贩、21 名顾客、19 名围观者、1 名赶驴人和 6 名船上人物。行人会进出画面。摊贩和围观者在原地招呼、俯身或张望。船工和赶驴人分别随船、驮队整体移动。每个身体有独立的姿态序列，船和驮队共用各自的移动轨道。船头上方的索会随船移动收放，桅杆绕底座转动。人物均按预先编排的路径和节奏表演。

## 直接使用粒子场景

[主场景](bianhe-particles.vxc)已包含画面、动作和镜头。无需原画即可播放或检查。

```sh
target/debug/voxlet check showcase/scenes/qingming-living-scroll/bianhe-particles.vxc
```

## 从本地原稿重新装配

只有重做分区、拆装样片或对照场景才需要原稿。将环境变量 `VOXLET_ARTWORK_DIR` 指向本机原稿根目录，保持相对路径 `showcase/scenes/qingming-living-scroll/art/{bianhe,barge}.png`。

本次使用 Node.js 24、FFmpeg 和本仓库的开发版命令行工具。需要能运行 Voxlet 图形渲染器的环境。制作脚本只调用本地程序。若工具在其他位置，可设置 `VOXLET_BIN`。所有生成物默认写入 `target/hongqiao/scene`。四个脚本接受同一个可选输出目录。

```sh
cargo build --locked -p voxlet-cli
D=showcase/scenes/qingming-living-scroll
O=target/hongqiao/scene
V=target/debug/voxlet
node "$D/make.mjs" "$O"
node "$D/particles.mjs" "$O"
node "$D/assemble.mjs" "$O"
node "$D/proof.mjs" "$O"
```

- [make.mjs](make.mjs) 调用 [stage.mjs](stage.mjs) 管理像素到世界的换算、骨骼、镜头和输出。人物造型在 [people.mjs](people.mjs)，步态、桥市与队列在 [market.mjs](market.mjs)，驮队在 [caravan.mjs](caravan.mjs)，漕运在 [river.mjs](river.mjs)。`craft-pixel` 把逐帧像素网格编成可直接播放的角色图。
- [regions.mjs](regions.mjs) 记录可见轮廓和景深。同一像素只归一个分区。后画的轮廓优先，树枝、杆间和岸边用采样颜色保留水面。[depth.mjs](depth.mjs) 按 `dissect-layers` 支持的深度命令协议输出灰度遮罩。FFmpeg 只解码原色供判别。Voxlet 负责切图、裁剪和导入。
- [particles.mjs](particles.mjs) 生成初始资产库。每件保存一份原色素材和一份可编辑的定向表面点工程。原素材变化后，给四个脚本传入新的目录，以保留已经修改过的工程。
- [assemble.mjs](assemble.mjs) 从对照场景取回镜头与运动，移除整张空景、遮挡卡和船体卡。物件在原图的边界决定放置中心，景深决定与人物、船的前后关系。两条船用同一份表面点绑定各自的船体骨骼。[gallery.mjs](gallery.mjs) 将相同的物件绑定到拆装轨道。
- [proof.mjs](proof.mjs) 逐件检查原色素材、粒子包和单件场景，再逐件离线渲染。合成场景输出检查日志、结构信息和多个时间点的日夜画面到 `$O/proof/`。检查结果需要结合实际画面判读。

### 查看与编辑单件

`library/index.json` 保存初次拆分时的名称、原图包围框、景深、采样间隔、粒子数和相对路径。坐标从左上角开始，右、下边界不含在内。漕船的边界来自透明船体图。其余边界来自 1953 × 805 的空景。下面的命令查看虹桥部件并渲染拆件全景。

```sh
P="$O/library/bridge"
"$V" entity query "$P/editable" --request '{"op":"describe","selector":{"role":"layer"}}'
"$V" render-qa "$O/bianhe-gallery.vxc" --out "$O/table" --width 1952 --height 804 --upscale 1 --seek-ms 6000 --gif-frames 0
```

`bridge.vxasset/` 保存原色图层，`editable/` 保存粒子工程、修订历史和生成的包，`preview.png` 是单件粒子场景的渲染结果。单独的 `.vxc` 只承担播放。继续修改时请保留整份 `editable/`，编辑方式见 [Voxlet 创作指南](../../../docs/AUTHORING.md)。保持部件标识和原点不变的点位或颜色调整完成后，重新运行 `assemble.mjs` 和 `proof.mjs`。装配脚本读取 `editable/entity-build.json` 中当前 `dots` 产物的路径，记录到 `assembled-parts.json`。将物件拆成更多部件、更改标识或移动坐标原点时也需要调整装配关系。

### 导出影片

```sh
"$V" render-video "$O/bianhe-particles.vxc" --preset scroll --width 1952 --height 804 --upscale 1 --clock exact --fps 24 --duration-ms 40000 --out "$O/scroll.mp4"
"$V" render-video "$O/bianhe-particles.vxc" --tour --width 1600 --height 900 --upscale 1 --clock exact --fps 24 --duration-ms 40000 --out "$O/tour.mp4"
"$V" render-video "$O/bianhe-gallery.vxc" --preset scroll --width 1952 --height 804 --upscale 1 --clock exact --fps 24 --duration-ms 12000 --out "$O/gallery.mp4"
```

`scroll` 是全景。两个有人物的场景另有 `bridge`、`market`、`wharf` 三个固定机位。`--tour` 使用原生镜头时间线，从降桅转向船埠、街市和驮队，最后回到虹桥。
