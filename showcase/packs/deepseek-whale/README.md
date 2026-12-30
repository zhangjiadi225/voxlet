# DeepSeek "大肥鱼" True-Color Sprite Asset Pack

This directory contains the community **DeepSeek whale-maid ("大肥鱼")** 4-action animated sprite pack ([128 lossless](pack.vxpack) `140×160` RGBA8 frames across `idle`, `coding`, `eat_rice`, and `pout`), extracted via `voxlet dissect-sprite` from [`hunmer/aboutme-pets`](https://github.com/hunmer/aboutme-pets) / [`PC2005-cloud/dsh-pet`](https://github.com/PC2005-cloud/dsh-pet).

> **License Note:** Voxlet’s [MIT license](../../../LICENSE) covers engine code. The artwork in `pack.vxpack` is **non-commercial + attribution required (CC BY-NC-SA 4.0 / upstream non-commercial terms)**. See [`NOTICE.md`](./NOTICE.md) for full credits.

## Contents

- `pack.json` — Rebuild recipe for the original local frames (`id: deepseek_whale`, `true_color: true`)
- [`pack.vxpack`](pack.vxpack) — 32 frames per action and the complete rig, ready for offline playback
- `rigs/deepseek_whale_rig.rig.json` — 4 looping `MotionClip3D` tracks (`idle`, `coding`, `eat_rice`, `pout`)
- `fetch-and-build.sh` — Refresh script for rebuilding from upstream `aboutme-pets` or switching to `lokicorvus/crosspet` (10-state portrait mode into gitignored `.fetched/`)

A separately generated factory scene can have a different frame count. Inspect the loaded `.vxc` for playback details.

## Quick Commands

```bash
# From the repository root
cargo build --locked -p voxlet-cli
./target/debug/voxlet check showcase/packs/deepseek-whale/pack.vxpack
./target/debug/voxlet build showcase/scenes/deepseek-whale-stage/scene.json --out target/deepseek-whale-stage.vxc

# Optional: fetch fresh upstream sheets or switch to crosspet multi-state mode (outputs to .fetched/)
./showcase/packs/deepseek-whale/fetch-and-build.sh --source crosspet
```

---

## 说明（中文）

本目录的[原生素材包](pack.vxpack)收录社区「大肥鱼」**128 帧无损 RGBA8 图像**，每个动作 32 帧（`idle` / `coding` / `eat_rice` / `pout`），配套舞台场景位于 [`showcase/scenes/deepseek-whale-stage/scene.json`](../../scenes/deepseek-whale-stage/scene.json)。另行生成的场景可能采用不同帧数，播放时以载入的场景为准。引擎代码采用 MIT 许可。素材遵循**非商用、须署名上游（CC BY-NC-SA 4.0）**条款，详见 [`NOTICE.md`](./NOTICE.md)。如需重新拉取上游或体验 `crosspet` 10 状态立绘模式，可随时运行 `./fetch-and-build.sh --source crosspet`。
