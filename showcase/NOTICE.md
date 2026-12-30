# Non-Commercial Showcase Assets (`showcase/`)

> **STRICTLY NON-COMMERCIAL**: Everything under `showcase/` consists of demonstration scenes, community spritesheets, benchmark fixtures, and third-party 3D models that are **NOT covered by the Voxlet engine's [MIT License](../LICENSE)**.

## Boundary

- **MIT-licensed core & examples**: `crates/`, `packages/`, `native/`, `xtask/`, `apps/`, and `examples/` (`shanhai-dex`, `authoring/{inspector,flex,vessel,shanhai}`).
- **Non-commercial showcase (this directory)**:
  - [`showcase/previews/`](./previews/README.md) — Native pixel-card loops subject to the same terms as the whale and Song packs below.
  - [`showcase/scenes/qingming-living-scroll/`](./scenes/qingming-living-scroll/) — Bian River animation and editable particle studies. See the [source and reuse notice](./scenes/qingming-living-scroll/NOTICE.md).
  - `showcase/packs/song-bianjing/` & `showcase/scenes/qingming-rainbow-bridge/` — **CC BY-NC-SA 4.0** (see [`packs/song-bianjing/NOTICE.md`](./packs/song-bianjing/NOTICE.md)).
  - `showcase/packs/deepseek-whale/`, `showcase/scenes/deepseek-whale-stage/`, & `showcase/authoring/deepseek-whale/` — **CC BY-NC-SA 4.0** community spritesheets (`hunmer/aboutme-pets` / `PC2005-cloud/dsh-pet`, see [`packs/deepseek-whale/NOTICE.md`](./packs/deepseek-whale/NOTICE.md)).
  - `showcase/factory/` — Multi-asset factory benchmark and third-party demo models (`CarConcept.glb` CC-BY 4.0, `nailong.fbx` fan-art demo, `aboutme-pets` CC BY-NC-SA 4.0, see [`factory/NOTICE.md`](./factory/NOTICE.md)).

Removing this directory does not affect core engine compilation, SDK packaging, or MIT example usage.

## Rebuilding local card packs

The whale and Song scenes load `pack.vxpack` directly. To rebuild a pack from a private artwork backup, copy its `pack.json`, `rigs/` and any `bricks/` into a scratch directory under `target/`. Restore the matching `cards/` directory from `$VOXLET_ARTWORK_DIR/showcase/packs/<name>/` next to the recipe. Run `voxlet pack-build <scratch> --out target/<name>.vxpack`, then check the pack and visually inspect a rendered scene before replacing the playback data. Keep the frame files local.
