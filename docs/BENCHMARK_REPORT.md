# Voxlet offscreen rendering benchmarks

**English** · [简体中文](BENCHMARK_REPORT.zh-CN.md) · [README](../README.md)

`voxlet bench` renders into a texture. It measures offscreen throughput and the time to simulate, submit and wait for a frame. It never presents to a display. The results below provide no phone, browser or sustained thermal measurements.

## Reusable MIT examples

All timings on this page predate the wgpu upgrade. The [recorded run](https://github.com/zhangjiadi225/voxlet/blob/2d3f1f6b3d8666b839f650faad72cb0950bbb6aa/docs/BENCHMARK_REPORT.md#4-collect-new-measurements) used the development build at [`9a7009a`](https://github.com/zhangjiadi225/voxlet/commit/9a7009a849a30e0aae39fede3e66e726cf8e4356) on December 29, 2026, on Apple M4, macOS 26.6.2, Metal. Each scene ran once with one actor, 150 frames per pass and 520×520 internal and output resolution (1×). Times are in milliseconds. The two scenes use different artwork and drawing paths. Compare each scene against itself across revisions.

| Scene | Simulation p50 / p95 | Synchronous frame p50 / p95 |
| --- | ---: | ---: |
| [`voxbot-turntable-stage`](../examples/scenes/voxbot-turntable-stage/scene.json) | 0.045 / 0.071 | 1.614 / 1.866 |
| [`voxbot-3d-stage`](../examples/scenes/voxbot-3d-stage/scene.json) | 0.067 / 0.087 | 1.653 / 1.879 |

From the repository root, with a supported GPU, collect a new sample using only the [MIT examples](../examples/).

```sh
cargo build -p voxlet-cli
for scene in voxbot-turntable-stage voxbot-3d-stage; do
  target/debug/voxlet bench "examples/scenes/$scene/scene.json" \
    --actors 1 --frames 150 --width 520 --height 520 --upscale 1 --json
done
```

Record the commit, build profile, input, camera, actual actor count, system, adapter, backend, both resolutions and raw JSON for each run. Keep failures and retries. Compare development and optimized builds separately. The recorded table has no pipelined measurements.

## What the numbers mean

The [benchmark loop](../crates/voxlet-cli/src/commands/bench.rs) loads and uploads the scene, warms up for eight frames and waits for the GPU. It advances simulation by 16.667 ms per step. Both measured passes use the same running simulation, so the second pass samples later animation times.

| JSON fields | Measurement |
| --- | --- |
| `pipelined_avg_ms`, `pipelined_fps` | The first pass submits all frames and waits once at the end. Elapsed time divided by frame count gives average cost. Its reciprocal gives offscreen throughput. |
| `sim_p50_ms`, `sim_p95_ms` | The second pass times the simulation step on the CPU. |
| `total_p50_ms`, `total_p95_ms` | The same pass times simulation through submission and a GPU wait on every frame (`wgpu::PollType::wait_indefinitely()` in the current code). The totals already include simulation. |
| `fps_p50`, `fps_p95` | Compatibility fields computed as `1000 / max(total_ms, 0.01)` for each latency percentile. A higher p95 latency yields a lower reciprocal. Neither field counts displayed frames. |

For each latency series, p50 and p95 select zero-based indices `floor(N × 0.50)` and `floor(N × 0.95)` after sorting. `--target-fps` warns when the synchronous p95 exceeds the budget. That warning alone leaves the exit status successful.

**Resolution.** `width` and `height` describe the output texture. The [renderer](../crates/voxlet-gpu/src/lib.rs) divides each dimension by the effective pixel scale, rounds down and clamps to at least 16 pixels. At 2×, a 1920×1080 output normally uses a 960×540 scene buffer before compositing. The local CLI reports the last frame's actual buffer as `virtual_width` and `virtual_height`. Older reports only recorded the requested scale. Some work still runs at output resolution.

**Workload.** `--actors` can duplicate eligible non-water spline patrols up to the target. It never trims actors. Check `actors` for the actual count. The draw counters describe the final frame. [Browser telemetry](AGENT_RUNTIME.md#inspect-performance) measures foreground callbacks. [Agent handoff trials](AGENT_BENCHMARK.md) measure creation and editing time separately.

## Historical results

The [original report](https://github.com/zhangjiadi225/voxlet/blob/2d3f1f6b3d8666b839f650faad72cb0950bbb6aa/docs/BENCHMARK_REPORT.md) preserves the compilation, batch and shader comparisons. It includes an older scene format, omits per-row revisions and uses [non-commercial showcase inputs](../showcase/NOTICE.md). The table below retains the Apple M4 Metal release-build timings in milliseconds. Internal sizes are inferred from the original options.

| Input | Actors | Internal → output | Simulation p50 / p95 | Synchronous frame p50 / p95 |
| --- | ---: | --- | ---: | ---: |
| `deepseek-whale-stage.vxc` | 1 | 520×520 → 520×520 (1×) | 0.002 / 0.003 | 1.631 / 1.673 |
| `test_planet.vxc` | 1 | 520×520 → 520×520 (1×) | 0.001 / 0.008 | 3.145 / 4.797 |
| `qingming.vxc` | 68 | 960×540 → 1920×1080 (2×) | 0.173 / 0.240 | 3.423 / 5.098 |
| `qingming.vxc` | 820 | 960×540 → 1920×1080 (2×) | 1.181 / 2.029 | 9.074 / 10.844 |

For the 120-frame sprite comparison at 1280×720 and 1×, dual-frame blending reduced p95 from 10.601 to 3.419 ms while p50 increased from 1.480 to 1.946 ms. The separate 2× run changed the internal resolution. Its improvement cannot be attributed to the shader alone.
