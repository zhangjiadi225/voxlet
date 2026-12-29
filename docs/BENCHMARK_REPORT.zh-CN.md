# Voxlet 离屏渲染基准

[English](BENCHMARK_REPORT.md) · **简体中文** · [返回首页](../README.zh-CN.md)

`voxlet bench` 把画面画进纹理，测量离屏吞吐量，以及从模拟开始到等待绘制完成的单帧耗时。整个过程没有把画面提交给显示器。下列数据无法说明手机或浏览器的实际显示帧率，也未覆盖持续运行时的温度和降频。

## 可复用的 MIT 示例

本页的计时数据均采集于 wgpu 升级前。[原始记录](https://github.com/zhangjiadi225/voxlet/blob/2d3f1f6b3d8666b839f650faad72cb0950bbb6aa/docs/BENCHMARK_REPORT.zh-CN.md#4-用当前代码采集一组新数据)来自 2026 年 12 月 29 日的 [`9a7009a`](https://github.com/zhangjiadi225/voxlet/commit/9a7009a849a30e0aae39fede3e66e726cf8e4356) 开发版。设备为 Apple M4，系统为 macOS 26.6.2，图形后端为 Metal。两个场景各跑一次，各有一个角色，每轮 150 帧，内部绘制和输出均为 520×520（1×）。表中单位为毫秒。两个场景的素材和绘制路径不同，适合各自跨版本对比。

| 场景 | 模拟 p50 / p95 | 同步单帧总耗时 p50 / p95 |
| --- | ---: | ---: |
| [`voxbot-turntable-stage`](../examples/scenes/voxbot-turntable-stage/scene.json) | 0.045 / 0.071 | 1.614 / 1.866 |
| [`voxbot-3d-stage`](../examples/scenes/voxbot-3d-stage/scene.json) | 0.067 / 0.087 | 1.653 / 1.879 |

在有可用图形设备的机器上，从仓库根目录执行以下命令。只需仓库内的 [MIT 示例](../examples/)。

```sh
cargo build -p voxlet-cli
for scene in voxbot-turntable-stage voxbot-3d-stage; do
  target/debug/voxlet bench "examples/scenes/$scene/scene.json" \
    --actors 1 --frames 150 --width 520 --height 520 --upscale 1 --json
done
```

每次记录提交、构建类型、输入、镜头、实际角色数、系统、显卡、图形后端、内部和输出尺寸，保留原始 JSON（结构化结果）、失败和重试记录。开发版和优化版分开比较。上表没有记录流水线吞吐量。

## 计时范围

[计时代码](../crates/voxlet-cli/src/commands/bench.rs)先加载并上传场景，预热 8 帧，等待 GPU（图形处理器）完成绘制。每步模拟推进 16.667 毫秒。两轮测量共用同一个持续推进的场景，第二轮采到的动画时刻更晚。

| 输出字段 | 测量方法 |
| --- | --- |
| `pipelined_avg_ms`、`pipelined_fps` | 第一轮连续提交，最后统一等待。总耗时除以帧数得到平均每帧耗时，再折算成每秒处理的离屏帧数 |
| `sim_p50_ms`、`sim_p95_ms` | 第二轮记录 CPU（中央处理器）执行单步模拟的耗时 |
| `total_p50_ms`、`total_p95_ms` | 同一轮从模拟开始计时，每帧提交后等待绘制完成，当前代码使用 `wgpu::PollType::wait_indefinitely()`。总耗时已包含模拟 |
| `fps_p50`、`fps_p95` | 为兼容已有脚本保留。分别用对应的单帧总耗时计算 `1000 / max(total_ms, 0.01)`。p95 耗时越长，折算值越低。这两个字段都没有统计上屏帧数 |

每组耗时由小到大排序，从 0 开始编号。p50（中位数）和 p95（第 95 百分位）分别取 `帧数 × 0.50` 和 `帧数 × 0.95` 向下取整后的下标。同步总耗时的 p95 超过 `--target-fps` 指定的预算时，工具会告警，仅此告警不会让命令失败。

**分辨率。** `width` 和 `height` 表示输出纹理的宽和高。[渲染器](../crates/voxlet-gpu/src/lib.rs)将每个维度除以实际放大倍数，向下取整，最小为 16 像素。1920×1080 输出在 2× 下通常先按 960×540 绘制场景，再合成到输出尺寸。当前源码的命令行工具用 `virtual_width`、`virtual_height` 返回最后一帧的实际内部尺寸。旧报告只记录了请求的放大倍数。部分绘制工作仍按输出尺寸执行。

**实际负载。** `--actors` 只会复制符合条件的非水面巡逻角色，直至达到目标数量。已有角色不会被裁减。请核对结果中的 `actors`。绘制计数取自最后一帧。[网页性能读数](AGENT_RUNTIME.md#inspect-performance)统计前台绘制回调间隔，制作和修改耗时另见[创作交接试验](AGENT_BENCHMARK.md)。

## 历史数据

[原报告](https://github.com/zhangjiadi225/voxlet/blob/2d3f1f6b3d8666b839f650faad72cb0950bbb6aa/docs/BENCHMARK_REPORT.zh-CN.md)保留了编译、批处理和着色器对照数据。其中有旧格式场景和[限非商用的展示素材](../showcase/NOTICE.md)，未逐行记录提交。下表保留当时 Apple M4、Metal、优化构建的计时，单位为毫秒。内部尺寸根据原命令参数推算。

| 输入 | 角色数 | 内部绘制 → 输出 | 模拟 p50 / p95 | 同步单帧总耗时 p50 / p95 |
| --- | ---: | --- | ---: | ---: |
| `deepseek-whale-stage.vxc` | 1 | 520×520 → 520×520 (1×) | 0.002 / 0.003 | 1.631 / 1.673 |
| `test_planet.vxc` | 1 | 520×520 → 520×520 (1×) | 0.001 / 0.008 | 3.145 / 4.797 |
| `qingming.vxc` | 68 | 960×540 → 1920×1080 (2×) | 0.173 / 0.240 | 3.423 / 5.098 |
| `qingming.vxc` | 820 | 960×540 → 1920×1080 (2×) | 1.181 / 2.029 | 9.074 / 10.844 |

同一精灵在 1280×720、1×、120 帧的对照中，双帧混合让 p95 从 10.601 降到 3.419 毫秒，同时 p50 从 1.480 升到 1.946 毫秒。另一次 2× 测量还改变了内部尺寸，不能把全部差异归因于着色器。
