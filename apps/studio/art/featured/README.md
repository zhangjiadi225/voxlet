# Studio 场景数据

在仓库根目录先运行 `pnpm run build:ts` 准备网页加载器，再运行 `pnpm --filter @voxlet/studio run prepare:assets`。脚本从归档或共享文件还原原生场景，用本机开发版 Voxlet 检查并渲染封面。需要支持 xz 解压的 tar、FFmpeg 和可用的图形设备。播放和导出都不需要原画。

| 数据 | 内容 |
| --- | --- |
| `performances.tar.xz` | 空湖、夜港、画出星夜和流光蝶四个场景。空湖专供生成无角色的封面和导出背景 |
| [shared](./shared/) | 十个神兽单独场景、万灵泽和灵狐换装的十二份清单，以及各清单引用的粒子、形变、动作与场景数据 |
| [星桥信使](../../../desktop-pet/src/art/visitor/starbridge.vxc) | 直接复用桌宠的播放文件 |

## 在本机重做场景

只在改造型或重新采样时才需要本机原稿。将 `VOXLET_ARTWORK_DIR` 指向保留仓库相对路径的备份根目录，原稿位于其下的 `apps/studio/art/featured/` 和 `spirits/`。先准备全部素材，再指定要替换的场景。以下示例只重做流光蝶。

```sh
node --experimental-strip-types apps/studio/scripts/featured/index.mjs --from-art particle
```

省略最后的名称会重做整组场景。脚本用当前开发版的 `voxlet build --compact` 压缩新生成的粒子分层，再检查场景并生成可供目检的渲染图。常规启动沿用现有的压缩结果。预览保存在 `apps/studio/public/playground/`。确认构图、动作和透明边缘后，在仓库根目录生成候选归档。

```sh
out="$PWD/target"
(
  cd apps/studio/public/playground || exit 1
  tar -cJf "$out/performances.tar.xz" featured-lake.vxc \
    featured-isometric.vxc featured-hibit-3d.vxc featured-particle.vxc
)
```

用 `tar -tf` 检查文件名和数量，只替换有变化的归档。再次运行常规素材准备命令会从归档覆盖本机预览。原画和生成的封面都保留在版本控制之外。

## 神兽的共享文件

[制作脚本](../../scripts/featured/library.mjs)按引擎给出的区段切分文件，比较真实内容后再按用途与使用场景分组。十个单独场景共用湖岸和基础动作。九尾和换装共用幼兽的粒子与形变。万灵泽保留较低密度的独立采样，分别复用各神兽的动作。更换动作只会更新涉及的动作、场景索引和清单。每份清单记录完整文件的长度、摘要和拼接顺序。浏览器加载和离线准备共用同一套校验逻辑。

`--from-art` 可以单独预览某一项。准备保存时，先按下文命令一起重做所有共享场景，使脚本能识别全部可复用区段。完成检查后，将 `apps/studio/public/playground/` 下这十二份 `featured-*.vxc.json` 清单及其引用的 `parts/` 文件同步到这里的 `shared/`，移除已经没有清单引用的旧文件。不要把独立副本或封面写进归档。运行 `node --experimental-strip-types --test apps/studio/tests/featured-library.mjs` 可检查拼接、跨场景复用和多余文件。

需要单独的九尾场景时，在仓库根目录执行以下命令，无需原画。当前开发版引擎可直接打开生成的 `.vxc`。如需交给旧播放器，可再用当前工具运行 `target/debug/voxlet build target/fox.vxc --out target/fox-compatible.vxc`。

```sh
node --experimental-strip-types --input-type=module <<'JS'
import { writeFileSync } from 'node:fs';
import { readScene } from './apps/studio/scripts/featured/library.mjs';
const { bytes } = await readScene('apps/studio/art/featured/shared', 'qingqiu');
writeFileSync('target/fox.vxc', bytes);
JS
```

## 九尾的动作

幼兽和成年体各有一套固定的粒子。尾根、中段和尾梢共同控制一整条尾巴，末端定位点供光效跟随。眼睛、胸毛、爪垫和火焰的局部形变在制作时按部件内的粒子名称登记。动作和镜头可以独立跳转。

在九尾单独场景中，`cub` 和 `guardian` 都有 `blink` 和 `breath` 两个控制值，取值从 0 到 1。`setAgentParam` 可单独覆盖某项，`clearAgentParam` 恢复到当前播放时刻。幼兽的 `touch` 由制作工具根据爪尖和火焰的相对位置生成，驱动爪垫、火焰和亮光。修改动作后需要重新制作，让接触时刻随关节变化。成年体继续使用 `unfurl` 控制开尾。

修改共享造型后，同时检查单独场景、万灵泽的低密度采样和服饰挂点。

```sh
node --experimental-strip-types apps/studio/scripts/featured/index.mjs --from-art \
  qingqiu qingqiu-huodou qingqiu-feifei qingqiu-baize qingqiu-yinglong \
  qingqiu-feiyi qingqiu-bifang qingqiu-kun qingqiu-danfeng qingqiu-dijiang \
  qingqiu-lake regalia
```
