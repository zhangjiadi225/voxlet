---
name: voxlet-craft
description: Produce, dissect, bake, choreograph, and GPU-QA high-quality Voxlet Asset Packs (`pack.json` / `.vxpack`) and hybrid pixel/voxel worlds (`scene.json` / `.vxc`) using zero-token-waste Rust CLI tools.
---

# Voxlet Craft — Asset & World Production Guide (生产指南)

Use this skill whenever **creating, importing, dissecting, baking, or choreographing** 2D sprites, 2.5D layered cutouts, 3D sparse micro-voxel outer surfaces, Asset Packs, or living voxel scrolls.

> To **use** the CLI, embed Voxlet in apps, or launch the Playground, see [`skills/voxlet-usage/SKILL.md`](../voxlet-usage/SKILL.md).

## Golden Rules

1. **Zero crude math art**: Never invent realistic characters or organic illustrations with procedural voxel ellipsoid/box loops. Feed real artwork or 3D meshes (`.glb`/`.obj`) through Voxlet's Rust CLI tools.
2. **Engine stays domain-agnostic**: Put palettes, cards, rigs, and scenes in `examples/packs/<name>/` and `examples/scenes/<name>/` — never hardcode theme logic in `crates/*`.
3. **Preserve upstream licenses**: Always include `NOTICE.md` when importing third-party artwork (e.g. CC BY-NC-SA 4.0 / non-commercial attribution terms).
4. **Mandatory Visual QA Gate**: No asset or scene is done until `voxlet check` passes with 0 errors AND you have visually inspected every output image from `voxlet render-qa`.

## Asset Pipeline Decision Matrix

| Need | Pipeline | CLI Command | Output |
| :--- | :--- | :--- | :--- |
| Animated 2D anime / pixel character | **Pipeline A** (2D Sprite) | `voxlet dissect-sprite` (`--action` / `--from-dir` / `--grid`) | Lossless RGBA8 `PixelCardAsset` + multi-clip rig |
| Parallax cutout illustration / diorama | **Pipeline B** (2.5D Layered) | `voxlet dissect-layers` | Depth-ordered RGBA8 cards with `roll` sway |
| High-detail 3D prop / statue / character | **Pipeline C** (3D Surface Shell) | `voxlet bake-mesh` (`.glb`/`.obj`) | `8×8×8` `SparseSurfaceVolume` + octahedral smooth normals |
| Multi-building living world / scroll | **Pipeline D** (Macro World) | Hand-authored `pack.json` + `scene.json` + `voxlet build` | Greedy `32³` chunks + splines + `director_cues` |

## Standard Production Loop

1. **Prepare real source inputs** (transparent WebP/PNG spritesheets + manifests, chroma-key sheets, cutout layers, or textured `.glb`/`.obj`).
2. **Run the zero-token-waste tool** (`dissect-sprite`, `dissect-layers`, or `bake-mesh`). Follow [`references/pipeline-recipes.md`](./references/pipeline-recipes.md).
3. **Validate & compile**:
   ```bash
   ./target/release/voxlet check examples/packs/<pack>/pack.json
   ./target/release/voxlet build examples/scenes/<scene>/scene.json --out target/<scene>.vxc
   ./target/release/voxlet check target/<scene>.vxc
   ```
4. **GPU Visual QA**:
   ```bash
   ./target/release/voxlet render-qa target/<scene>.vxc --out target/qa \
     --width 520 --height 520 --upscale 1 --clip idle
   ```
   Open and inspect `scroll-day.png`, `scroll-night.png`, `choreography-4panel.png`, and `living-scroll.gif` against [`references/visual-qa-checklist.md`](./references/visual-qa-checklist.md).
5. **Benchmark** (optional for heavy scenes): `./target/release/voxlet bench target/<scene>.vxc`.

## Reference Files

- [`references/pipeline-recipes.md`](./references/pipeline-recipes.md) — Exact copy-paste SOPs for Pipelines A, B, C, and D
- [`references/visual-qa-checklist.md`](./references/visual-qa-checklist.md) — Visual defect diagnosis table, alignment/alpha tuning, and license compliance checklist
