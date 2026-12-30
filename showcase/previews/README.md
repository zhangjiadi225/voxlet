# Native preview loops

These **non-commercial** scenes preserve the historical [DeepSeek Whale](../packs/deepseek-whale/NOTICE.md) and [Bianjing](../packs/song-bianjing/NOTICE.md) previews. Their original framing differs from the current interactive [whale stage](https://zhangjiadi225.github.io/voxlet/playground/?studio=deepseek-whale-stage) and [Qingming scroll](https://zhangjiadi225.github.io/voxlet/playground/?show=qingming).

Each `.vxc.br` is a Brotli-compressed Voxlet scene containing a full-colour pixel card and a looping track. The live site only serves the interactive scenes. These historical loops stay in this archive.

## Inspect a loop locally

From the repository root, extract a scene into the local build directory and open the resulting `.vxc` in Studio on a WebGPU device. For example, to inspect the whale's idle loop, run the following command.

```sh
mkdir -p target
node --input-type=module -e "import { writeFileSync } from 'node:fs'; import { readPreview } from './scripts/authoring/preview-card.mjs'; writeFileSync('target/whale-idle.vxc', readPreview('showcase/previews/deepseek-whale-idle.vxc.br'))"
```

| Archive file | Size | Frames | Hold |
| --- | --- | ---: | ---: |
| `deepseek-whale-idle.vxc.br` | 720 × 400 | 20 | 120 ms |
| `deepseek-whale-coding.vxc.br` | 720 × 400 | 20 | 120 ms |
| `deepseek-whale-eat-rice.vxc.br` | 720 × 400 | 20 | 120 ms |
| `deepseek-whale-pout.vxc.br` | 720 × 400 | 20 | 120 ms |
| `qingming-living-scroll.vxc.br` | 800 × 400 | 24 | 90 ms |
