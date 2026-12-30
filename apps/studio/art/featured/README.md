# Studio 场景数据

在仓库根目录运行 `pnpm --filter @voxlet/studio run prepare:assets`。脚本用 `tar` 解出原生场景，用本机开发版 Voxlet 检查并渲染封面。需要支持 xz 解压的 tar、FFmpeg 和可用的图形设备。播放和导出都不需要原画。

| 数据 | 内容 |
| --- | --- |
| `bestiary.tar.xz` | 十个独立神兽场景和万灵泽群像，文件名以 `featured-qingqiu` 开头 |
| `performances.tar.xz` | 服饰、空湖、夜港、画出星夜和流光蝶五个场景。空湖专供生成无角色的封面和导出背景 |
| [星桥信使](../../../desktop-pet/src/art/visitor/starbridge.vxc) | 直接复用桌宠的播放文件 |

## 在本机重做场景

只在改造型或重新采样时才需要本机原稿。将 `VOXLET_ARTWORK_DIR` 指向保留仓库相对路径的备份根目录，原稿位于其下的 `apps/studio/art/featured/` 和 `spirits/`。先准备全部素材，再指定要替换的场景。以下示例只重做流光蝶。

```sh
node --experimental-strip-types apps/studio/scripts/featured/index.mjs --from-art particle
```

省略最后的名称会重做整组场景。脚本先运行检查并生成可供目检的渲染图，结果保存在 `apps/studio/public/playground/`。确认构图、动作和透明边缘后，在仓库根目录生成候选归档。

```sh
out="$PWD/target"
(
  cd apps/studio/public/playground || exit 1
  tar -cJf "$out/bestiary.tar.xz" featured-qingqiu*.vxc
  tar -cJf "$out/performances.tar.xz" featured-regalia.vxc featured-lake.vxc \
    featured-isometric.vxc featured-hibit-3d.vxc featured-particle.vxc
)
```

用 `tar -tf` 检查文件名和数量，只替换有变化的归档。再次运行常规素材准备命令会从归档覆盖本机预览。原画和生成的封面都保留在版本控制之外。
