# DeepSeek "大肥鱼" True-Color Sprite Asset Pack

This directory contains the real community **DeepSeek whale-maid ("大肥鱼")** 4-action animated sprite pack (`64` lossless `140×160` RGBA8 frames across `idle`, `coding`, `eat_rice`, and `pout`), dissected cleanly via `voxlet dissect-sprite` from [`hunmer/aboutme-pets`](https://github.com/hunmer/aboutme-pets) / [`PC2005-cloud/dsh-pet`](https://github.com/PC2005-cloud/dsh-pet).

> **License Note:** Unlike Voxlet's MIT / Apache-2.0 engine code, the artwork in `cards/` is **non-commercial + attribution required (CC BY-NC-SA 4.0 / upstream non-commercial terms)**. See [`NOTICE.md`](./NOTICE.md) for full credits.

## Contents

- `pack.json` — Asset Pack manifest (`id: deepseek_whale`, `true_color: true`)
- `cards/deepseek_whale_f00.png` .. `f63.png` — 64 lossless RGBA8 frames
- `rigs/deepseek_whale_rig.rig.json` — 4 looping `MotionClip3D` tracks (`idle`, `coding`, `eat_rice`, `pout`)
- `fetch-and-build.sh` — Refresh script for rebuilding from upstream `aboutme-pets` or switching to `lokicorvus/crosspet` (10-state portrait mode into gitignored `.fetched/`)

## Quick Commands

```bash
# Validate & build the bundled pack and stage scene
./target/release/voxlet check showcase/packs/deepseek-whale/pack.json
./target/release/voxlet build showcase/scenes/deepseek-whale-stage/scene.json --out target/deepseek-whale-stage.vxc

# Optional: fetch fresh upstream sheets or switch to crosspet multi-state mode (outputs to .fetched/)
./showcase/packs/deepseek-whale/fetch-and-build.sh --source crosspet
```

---

## 说明（中文）

本目录已直接存放经过 `voxlet dissect-sprite` 拆解与 Metal GPU 视觉核验的真实社区「大肥鱼」**64 帧无损 RGBA8 资产包**（`idle` / `coding` / `eat_rice` / `pout`），配套舞台场景位于 [`showcase/scenes/deepseek-whale-stage/scene.json`](../../scenes/deepseek-whale-stage/scene.json)。素材遵循**非商用、须署名上游（CC BY-NC-SA 4.0）**条款，详见 [`NOTICE.md`](./NOTICE.md)。如需重新拉取上游或体验 `crosspet` 10 状态立绘模式，可随时运行 `./fetch-and-build.sh --source crosspet`。
