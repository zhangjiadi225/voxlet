---
name: voxlet-craft
description: Produce, dissect, bake, batch-manufacture, choreograph, and GPU-QA high-quality Voxlet Asset Packs (`pack.json` / `.vxpack`) and hybrid pixel/voxel worlds (`scene.json` / `.vxc`) using zero-token-waste Rust CLI tools.
---

# Voxlet Craft — Asset & World Production Guide (生产指南)

Use this skill whenever **creating, importing, dissecting, baking, batch-manufacturing, or choreographing** 2D sprites, 2.5D layered cutouts, 3D sparse PBR micro-voxel outer surfaces, Asset Packs, or living voxel scrolls.

> To **use** the CLI, embed Voxlet in apps, or launch/deploy **VOXLET STUDIO**, see [`skills/voxlet-usage/SKILL.md`](../voxlet-usage/SKILL.md).

## Golden Rules

1. **Match tool to complexity (L0 vs L1–L3)**: Never invent complex organic characters or detailed illustrations with procedural voxel ellipsoid loops — feed real artwork or 3D meshes (`.glb`/`.vrm`/`.obj`) through `dissect-sprite`, `dissect-layers`, or `bake-mesh`. For simple 8×8–48×48 retro pixel sprites, Socket accessories, icons, and VFX frames, use zero-image **L0 `voxlet craft-pixel`** (or MCP `voxlet_craft_pixel`).
2. **Engine stays domain-agnostic**: Put palettes, cards, rigs, and scenes in `examples/packs/<name>/` and `examples/scenes/<name>/` — never hardcode theme logic in `crates/*`.
3. **Preserve upstream licenses & non-commercial boundary**: Official packs (`examples/packs/shanhai-dex`, `examples/packs/voxbot-*`) are MIT-licensed; third-party/community demo assets in this repository remain **strictly non-commercial**. Always include `NOTICE.md` when importing third-party artwork.
4. **Mandatory Visual QA Gate**: No asset or scene is done until `voxlet check` passes with 0 errors AND you have visually inspected every output image from `voxlet render-qa` (or `voxlet batch --render-qa`).

## Asset Pipeline Decision Matrix (`PIPELINE_REGISTRY`)

| Need | Pipeline | CLI / Job Kind | Output |
| :--- | :--- | :--- | :--- |
| Zero-image 8–48px retro sprite / Socket prop / icon | **L0 Pixel Grid** | `voxlet craft-pixel` / MCP `voxlet_craft_pixel` (`pixel_grid`) | Pixel-exact `StepHold` Indexed-Delta `.vxpack` / `.vxc` + instant Sprite QA |
| Animated 2D anime / pixel character | **Pipeline A** (2D Sprite) | `voxlet dissect-sprite` (`--palette-ref`, `--indexed-delta`, `.vxasset` bridge) / `voxlet dissect-video --auto-loop` | Crisp `StepHold` RGBA8 / Indexed-Delta `PixelCardAsset` + multi-clip rig |
| Cross-form reusable entity (`L0–L4` + `@rep_key` video) | **Canonical Entity** | `voxlet entity init / build / inspect` (`entity.json`) | Shared `anchor.vxasset`, per-rep `.vxc`, Sprite QA & resolved storyboard MP4 |
| Parallax cutout illustration / diorama | **Pipeline B** (2.5D Layered) | `voxlet dissect-layers` (`layers`) | Depth-ordered RGBA8 cards with `roll` sway |
| High-detail 3D hero / car / character | **Pipeline C** (3D PBR Surface Shell) | `voxlet bake-mesh` (`mesh`, `.glb`/`.vrm`/`.obj`, up to **`384³`**) | `8×8×8` `SparseSurfaceVolume` + octahedral normals + studio PBR + crevice AO + showroom stage |
| Multi-building living world / scroll | **Pipeline D** (Macro World) | Hand-authored `pack.json` + `scene.json` + `voxlet build` | Greedy `32³` chunks + splines + `director_cues` |
| Multi-asset factory batch | **Factory Batch** | `voxlet batch manifest.json --render-qa --bench-frames 60` | `bundles/*.vxc` + contact sheet + JSON/MD report |

## Standard Production Loop

1. **Prepare real source inputs** (transparent WebP/PNG spritesheets + manifests, chroma-key sheets, cutout layers, or textured `.glb`/`.vrm`/`.obj`).
2. **Run the zero-token-waste tool** (`dissect-sprite`, `dissect-layers`, `bake-mesh`, or `batch`). Follow [`references/pipeline-recipes.md`](./references/pipeline-recipes.md).
3. **Validate & compile**:
   ```bash
   ./target/release/voxlet check examples/packs/<pack>/pack.json
   ./target/release/voxlet build examples/scenes/<scene>/scene.json --out target/<scene>.vxc
   ./target/release/voxlet check target/<scene>.vxc
   ```
4. **GPU Visual QA**:
   ```bash
   ./target/release/voxlet render-qa target/<scene>.vxc --out target/qa \
     --width 720 --height 540 --upscale 1
   ```
   Open and inspect `scroll-day.png`, `scroll-night.png`, `choreography-4panel.png`, and `living-scroll.gif` against [`references/visual-qa-checklist.md`](./references/visual-qa-checklist.md).
5. **Benchmark** (optional for heavy scenes): `./target/release/voxlet bench target/<scene>.vxc`.

## Reference Files

- [`references/pipeline-recipes.md`](./references/pipeline-recipes.md) — Exact copy-paste SOPs for Pipelines A, B, C, and D
- [`references/visual-qa-checklist.md`](./references/visual-qa-checklist.md) — Visual defect diagnosis table, alignment/alpha tuning, and license compliance checklist
