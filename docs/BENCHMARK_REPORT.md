# Voxlet offscreen rendering benchmarks

**English** · [简体中文](BENCHMARK_REPORT.zh-CN.md) · [README](../README.md)

`voxlet bench` renders into a texture. It measures offscreen throughput and the time to simulate, submit and wait for a frame. It never presents to a display. The results below provide no phone, browser or sustained thermal measurements.

## Voxlet 1.3.0

Measured on December 30, 2026 using a local release build of [`205d230`](https://github.com/zhangjiadi225/voxlet/commit/205d230) on macOS 26.6.2, Apple M4, Metal. We used the deployed scenes with their default cameras at 1280×720 internally and at output. The Playground camera scripts and additional effects did not run.

| Scene | File bytes | Actors | Active surface points on last frame | Sync p50 by run (ms) | Sync p95 by run (ms) |
| --- | ---: | ---: | ---: | --- | --- |
| `featured-particle.vxc` | 1,298,689 | 1 | 49,838 | 1.472 / 1.476 / 1.482 | 1.854 / 1.834 / 1.649 |
| `featured-isometric.vxc` | 6,281,223 | 7 | 650,000 | 7.419 / 7.445 / 7.465 | 8.347 / 8.326 / 8.165 |

Each series lists three runs in order. The README takes the median of each series. Each run warms up for 8 frames, pipelines 150 frames, then waits on each of 150 frames. Timings come from the final pass. All six runs succeeded, alternating between the butterfly and the city. The city passed validation with warnings about overlapping actor bounds. We kept the original layout.

Run with `voxlet` 1.3.0 on your path. The commands pin both scene files to the measured deployment.

```sh
base=https://raw.githubusercontent.com/zhangjiadi225/voxlet/d66c0fc1a7669dd0cf899756340af45c1e4f1621/playground/playground
mkdir -p target
for name in particle isometric; do
  curl -fsSL "$base/featured-$name.vxc" -o "target/featured-$name.vxc" || exit 1
done
for run in 1 2 3; do
  for name in particle isometric; do
    voxlet bench "target/featured-$name.vxc" --actors 1 --frames 150 \
      --width 1280 --height 720 --upscale 1 --json
  done
done
```

### Shared scene storage

The [Studio library at `b7727b0`](https://github.com/zhangjiadi225/voxlet/tree/b7727b0f755aec837631cac921f3d665a6c58dec/apps/studio/art/featured/shared) contains ten solo creatures, Starfall Lake and the fox wardrobe. All 12 scenes were reconstructed and passed their checksum checks. Each comparison uses those same scene bytes.

| Storage layout | Bytes | MiB |
| --- | ---: | ---: |
| 12 standalone `.vxc` files | 48,851,789 | 46.59 |
| 52 distinct data files and 12 manifests | 39,125,314 | 37.31 |

To reproduce, sum the `size` fields in the 12 `.vxc.json` manifests for the standalone total. For the shared total, count each file under `parts/` once (39,096,548 bytes) and add the manifests (28,766 bytes). The [loader](../packages/web/src/bundle.ts) restores the original scene bytes before playback. The **19.9%** saving measures stored files only. Runtime memory and network traffic depend on the player and cache.

## Reusable MIT examples

Measure a sprite and a particle surface using [Jiuwei](../examples/packs/shanhai-dex/creatures/jiuwei/scene.json) and [Juniper](../apps/studio/public/samples/juniper.glb). Run the commands below from the repository root with a supported GPU. Historical timings used different scenes before the wgpu upgrade. Compare each input only against the same input and settings.

```sh
cargo build -p voxlet-cli
target/debug/voxlet build examples/packs/shanhai-dex/creatures/jiuwei/scene.json --out target/jiuwei.vxc
target/debug/voxlet bake-mesh apps/studio/public/samples/juniper.glb --id juniper \
  --representation surfel --resolution 96 --out-vxc target/juniper.vxc
for scene in target/jiuwei.vxc target/juniper.vxc; do
  target/debug/voxlet bench "$scene" \
    --actors 1 --frames 150 --width 520 --height 520 --upscale 1 --json
done
```

Record the commit, build profile, input, camera, actual actor count, system, adapter, backend, both resolutions and raw JSON for each run. Keep failures and retries. Compare development and optimized builds separately.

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
