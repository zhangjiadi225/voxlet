# 云端邮差 · 双人组

两只原创像素猫共用一份 44 × 42 的源稿。左边的 `alba` 和右边的 `pip` 起步相差 350 毫秒，围巾、包裹和徽章都用了 `#FF592D`。用它们可以验证改色是否只影响指定演员、部件和拍点。源稿按仓库的 [MIT 许可](../../../LICENSE)提供。

打开初始作品时两条围巾都是橙红色，分镜还没有附加特效。

## 在工作台复现

1. 打开「创作 → 局部改色 → 云端邮差 · 双人组」。[双人场景](duet.json)引用同一个 `base` 源。工作台编译[实体](entity.json)并从当前会话填写修订号。
2. 选 `alba`，点「编辑颜色」，选「围巾」「待机」「整个动作」，把橙红色改成 `#8E5AFF`。切换「原稿」和「试改」比较，确认右边的围巾、两枚徽章和包裹都没变，再点「生成新造型」。
3. 选 `pip`，把围巾改成 `#29D9A9`。保存工程后重开，确认两条围巾仍能独立改色。
4. 想做短暂的闪色，回到初始作品，选择「当前拍点」和第 4 拍。该拍从 525 毫秒持续到 700 毫秒之前。每秒 20 帧时，只会改变 550、600、650 毫秒这三张图。更多对照见[案例记录](../../../docs/studio/showcases.md)。

「打开源稿」同时选 `entity.json` 和 `checks.json` 会创建单人版本。护目镜锁定颜色。[检查规则](checks.json)覆盖九个部件在两段动作中的最低可见像素数。更改 `express`（极速投递）不会改动 `idle`（待机）。

## 查询源稿的颜色归属

在仓库根目录运行以下命令，假定本机已有开发版 `voxlet`。查询对象是单个演员的源稿。工作台负责为选中的演员保留独立版本。

```bash
V=target/debug/voxlet
D=examples/authoring/airmail
P=target/airmail
"$V" entity build "$D/entity.json" --checks "$D/checks.json" --out "$P"
"$V" entity query "$P" --request '{"op":"pixel_colors","rep":"front","part":"scarf","action":"idle"}'
```

结果在 `evidence.pixel_colors`。`palette` 是源色键到四通道颜色的映射，`beats[].hits` 按色键计数。第 1 拍的 `o` 命中 64 个画布像素。循环末拍为第 1 拍的再采样，统计时只取 `beat == sampled_beat` 的 10 拍，橙红色共命中 611 个像素。应用操作仍由引擎校验锁、遮挡和修订。
