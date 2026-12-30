# Native preview loops

These **non-commercial** scenes preserve the historical [DeepSeek Whale](../packs/deepseek-whale/NOTICE.md) and [Bianjing](../packs/song-bianjing/NOTICE.md) previews. Their original framing differs from the current interactive [whale stage](https://zhangjiadi225.github.io/voxlet/playground/?studio=deepseek-whale-stage) and [Qingming scroll](https://zhangjiadi225.github.io/voxlet/playground/?show=qingming).

Each `.vxc.br` is a Brotli-compressed Voxlet scene containing a full-colour pixel card and a looping track. Studio reads the card and its key times through the same WebAssembly engine used for playback. The [preview script](../../apps/studio/scripts/previews.mjs) serves lossless animated PNGs on demand and emits them for the static site.

## View the original loops locally

From the repository root, follow [Studio setup](../../docs/studio/README.md#本地运行) through the `wasm-bindgen` command. Then run `pnpm --filter @voxlet/studio dev`. Open one of the following paths on the URL printed by Vite. Viewing the loops needs no source artwork or GPU.

| Local path | Size | Frames | Hold |
| --- | --- | ---: | ---: |
| `/media/deepseek-whale-idle.png` | 720 × 400 | 20 | 120 ms |
| `/media/deepseek-whale-coding.png` | 720 × 400 | 20 | 120 ms |
| `/media/deepseek-whale-eat-rice.png` | 720 × 400 | 20 | 120 ms |
| `/media/deepseek-whale-pout.png` | 720 × 400 | 20 | 120 ms |
| `/media/qingming-living-scroll.png` | 800 × 400 | 24 | 90 ms |
