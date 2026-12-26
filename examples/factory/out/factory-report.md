# Voxlet Asset Factory Report

## Current Studio catalog

[The catalog](./factory-report.json) lists ten bundles totaling 45,333,350 bytes. Eight sprites account for 3,840 frames. The two 3D models contain 211,457 surface particles in total. Studio serves `deepseek_whale` at `deepseek-whale-stage.vxc` and loads the other nine entries from the factory directory. See [asset notices](../NOTICE.md) for attribution and usage terms.

## Archived nine-asset benchmark

The following measurements belong to an earlier set of six 128-frame sprites and three voxel models. The current catalog has no recorded aggregate timing or compression ratio. The benchmark script writes new measurements to `../out-1t/` and `../out-par/`.

- **Jobs**: 9 / 9 passed
- **CPU Stage**: `5348.7 ms` across **9** thread(s) (**1.68 assets/s**)
- **GPU QA Wall**: `695.6 ms` | **GPU Bench Wall**: `1825.6 ms`
- **Totals**: `768` RGBA8 frames · `971432` sparse 3D voxels · `106211.2 KB` raw → `38840.6 KB` `.vxc` (`0.37×`)

| Asset | Kind | Resolution | Content | Dissect | Compile | Raw KB | `.vxc` KB | GPU p50 / p95 | FPS p50 | Status |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `deepseek_whale` | `sprite_actions` | `140x160` | 128f | 4141.6 ms | 87.6 ms | 3893.2 | 5226.3 | 1.60 / 3.32 ms | 624 | PASS |
| `claude_pet` | `sprite_actions` | `180x160` | 128f | 5211.9 ms | 31.1 ms | 7688.5 | 6000.2 | 1.74 / 5.53 ms | 575 | PASS |
| `gemini_pet` | `sprite_actions` | `129x160` | 128f | 5294.8 ms | 23.6 ms | 7751.8 | 4966.2 | 1.75 / 5.57 ms | 572 | PASS |
| `qwen_pet` | `sprite_actions` | `129x160` | 128f | 5260.9 ms | 28.4 ms | 8065.8 | 5107.2 | 1.73 / 1.98 ms | 577 | PASS |
| `gpt_pet` | `sprite_actions` | `177x160` | 128f | 4777.9 ms | 170.8 ms | 5796.8 | 5490.6 | 1.72 / 2.90 ms | 580 | PASS |
| `kimi_pet` | `sprite_actions` | `159x160` | 128f | 5210.4 ms | 30.9 ms | 8159.5 | 5017.4 | 1.73 / 5.34 ms | 580 | PASS |
| `car_concept_3d` | `mesh` | `188x320x86` | 480313 vox (48.7%) | 2589.0 ms | 83.2 ms | 11502.6 | 2807.9 | 1.72 / 3.13 ms | 581 | PASS |
| `nailong_3d` | `mesh` | `281x139x320` | 173039 vox (10.8%) | 1672.5 ms | 37.6 ms | 20524.2 | 1466.6 | 1.93 / 3.20 ms | 517 | PASS |
| `deepseek_whale_3d` | `mesh` | `280x219x320` | 318080 vox (11.3%) | 3064.4 ms | 67.7 ms | 32828.7 | 2758.2 | 3.02 / 4.27 ms | 331 | PASS |
