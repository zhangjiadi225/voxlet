---
name: voxlet-craft
description: Take a short brief to an editable resident, extend a persistent world or share an animation without a Voxlet player. Use for sprite sheets, drawn animation, local frame repairs, editable layers, particle surfaces, 3D mesh baking, batch production, choreography and GPU review of packs (pack.json or .vxpack) and scenes (scene.json or .vxc).
---

# Voxlet Craft — Asset & World Production Guide (生产指南)

Use this skill for editable pixel and particle entities and whenever **creating, importing, dissecting, baking, batch-manufacturing, or choreographing** 2D sprites, 2.5D layered cutouts, 3D sparse PBR / Surfel shells, Asset Packs, or living voxel scrolls.

> To **use** the CLI, embed Voxlet in apps, configure MCP, or launch/deploy **VOXLET STUDIO**, see [`skills/voxlet-usage/SKILL.md`](../voxlet-usage/SKILL.md).

For a personal agent, a returning resident or an expanding setting, follow [the brief through the next visit](references/agent-worlds.md). Start with one finished moment. Keep entity identities, uses and the current publication available for the next request. For a share-only request, use [selected drawings and offline playback](../../docs/SPRITE_PLAN.md#share-selected-drawings) when the source already contains the intended frames.

## Returning to an existing project

Start with the [short editing path](references/revise.md). Run `node scripts/revise.mjs inspect PROJECT` from this skill for the active source, locks, checks and palette sharing. Use `recolor` for whole layers. For a placed rig, request [selected joints and world positions](references/revise.md#inspect-a-surface-rig). Once the candidate plays, use `handoff` for the factual note and [optional motion checks](references/revise.md#check-a-saved-action). Preserve the brief, original cameras and clocks. Record your visual judgments separately.

For a continuous 2D particle rig (`.vxrig`), follow the [particle rig guide](../../docs/PARTICLE_RIG.md) and run the repository tool `scripts/authoring/rig` from a matching-version Voxlet source directory. Save new recipe or annotation versions without overwriting originals, and compile to a new path like `candidate.vxrig`. Run `inspect_parts.py` and `inspect_quality.py`, adding `--profile portrait-v1` only when a humanoid portrait needs that contract. Verify native `voxlet render-qa` and `rig-live` frames against unchanged targets. Keep the applicable source image, recipe or layer files, optional independently verified landmarks, control clips and paired `.vxrig` and `.vxedit` files.

When rebuilding the same artwork, [migrate existing edits](../../docs/PARTICLE_RIG.md#migrate-edits-after-rebuilding) with `rig-edit --migrate` and reopen the new project. If ownership changed, report the conflicting pixel and parts and keep the original pair intact.

## Creative decisions

- Start from the user's intent, references and the work already in the project. Infer proportions, shape language, palette, lighting and detail density from those sources. Treat missing direction as room for judgment. Let deliberate departures serve the intended effect.
- Choose the framing and spatial hierarchy around what the viewer should notice. Check readability, contact and occlusion at the intended display size and during motion. Preserve the established perspective when extending an existing view.
- Preserve supplied artwork where it carries important visual detail. Separate the parts that need independent control. Generate or draw missing material only where the brief calls for it, and keep inferred areas distinguishable from observed ones.
- Keep identities and relationships stable across edits. Read the current revision, locks and checks. Trial the smallest meaningful change, compare it with the original under the same conditions, and inspect neighboring and hidden areas before accepting.

Use [reference analysis](../voxlet-reference/SKILL.md) when the user supplies a target, [motion design](../voxlet-motion/SKILL.md) for timed action and [dynamic visual QA](../voxlet-visual-qa/SKILL.md) before accepting an animated result. These workflows apply across styles. A reference or an established direction takes precedence over presets.

For a new action from a still or video, a set of views, or a correction to one drawing, use [drawing production and repair](references/drawing-sheets.md). For a character performance, [choose the art the action needs](references/drawing-sheets.md#prepare-art-for-a-performance) at the intended size. Start at the first missing step. Keep the accepted art untouched and draw only what existing poses, transforms or timing cannot convey.

For [image layers and inpainting](../../docs/MODEL_PLANES.md), reuse the user's masks or layers when available. Mark each part's missing area in `targets`. Check the requested, applied and discarded pixel counts. Move the occluder in a trial and inspect the exposed area. Keep inferred backing separate from observed pixels. With only a flattened image, review the segmenter's boundaries before relying on the result.

For file formats, coordinate conventions, editing commands and preview limits, see [particle world authoring](../../docs/PARTICLE_WORLDS.md).

## 1-Page Quick Router (For First-Time Agents)

Use `voxlet <command> --help` for output flags and `voxlet schema <kind> --example` for JSON templates.

| User Input / Goal | Single Command (or MCP Tool) | Verify |
| :--- | :--- | :--- |
| **Reusable, editable parts and motion** | `voxlet entity build entity.json --out library/asset --checks checks.json` | `voxlet entity query library/asset --request '{"op":"checks"}'` and inspect the actual frames |
| **No image** (8–48px retro pet, icon, Socket prop) | `voxlet schema pixel-grid --example > pet.json && voxlet craft-pixel pet.json --out-vxc pet.vxc --json` *(MCP: `voxlet_craft_pixel`)* | `voxlet render-qa pet.vxc --out qa --sprite-qa` *(MCP: `voxlet_sprite_qa`)* |
| **Unlabelled PNG or sheet → editable parts** | `voxlet entity query sheet.png --request '{"op":"regions","options":{"grid":[4,2],"group":"rgba"},"map":{"frame":0}}'` | Inspect the numbered runs, [confirm ownership](../../docs/AUTHORING.md#turning-a-drawing-into-editable-parts) with the returned `source_id`, and leave hidden colors and ambiguous sides unknown |
| **Convert layers to editable particles** | `voxlet entity edit project --request '{"mode":"split","entity_id":"sample","input":{"kind":"layers","layers":["rear.png","front.png"]}}'` | Use a fresh project. Supply aligned back-to-front planes from external tools. For one still, a [mask or seed](../../docs/AUTHORING.md#split-one-editable-target) selects particles during import. Check `source_point_counts` and `partial_alpha`. |
| **Continuous 2D particle portrait from `source.png`** | Follow the [rig guide](../../docs/PARTICLE_RIG.md) and [recipe reference](../../docs/PARTICLE_RIG_RECIPES.md). Annotate parts, controls and motion in JSON, then run `python3 scripts/authoring/rig assets --recipe recipe.json --out actor.vxrig --voxlet voxlet` | `voxlet check actor.vxrig --json`, `voxlet render-qa`, `voxlet rig-live`, and [rig quality checks](../../docs/PARTICLE_RIG_QUALITY.md) |
| **Extend a saved world** | [Find and reserve a site](../../docs/PARTICLE_WORLDS.md#find-and-reserve-a-site) with `world_sites` or `voxlet_observe_sites`, then `world_trial` | Review the candidate and compare `world_changes` after acceptance |
| **Reference strip, masked drawing fix or standalone clip** | [Drawing requests](../../docs/SPRITE_PLAN.md#guide-and-repair-a-drawing) with `voxlet entity edit` or `voxlet_entity_edit` | Check the sheet ID, protected pixels, selected content and exact holds |
| **Editable sheet with uneven holds** | [Plan and confirm the sheet](references/drawing-sheets.md#keep-uneven-holds) with `sprite_plan` and `regions` | Compare source cells, `beats_ms` and the drawing on each side of contact |
| **Fixed-canvas hand drawing** | `voxlet dissect-sprite art.png --hand-drawn --out-vxc art.vxc` | [Proof a single unquantized frame](../../docs/AUTHORING.md#proofing-a-hand-drawn-sprite) over different backgrounds |
| **Uniform-rate 2D spritesheet / PNG folder** | `voxlet dissect-sprite sheet.png --grid 4x2 --out-vxc hero.vxc --json` *(or `--action idle:a.webp:a.json`)* | `voxlet check hero.vxc --json` + `--sprite-qa` |
| **Short video / GIF → pixel sprite** | `voxlet dissect-video walk.mp4 --fps 16 --auto-loop --out-vxc walker.vxc --json` *(NOT `voxlet video`)* | `voxlet check walker.vxc --json` + `--sprite-qa` |
| **2.5D layered cutouts** | `voxlet dissect-layers --from-image art.png --auto-layers 3 --out-vxc diorama.vxc --json` | `voxlet render-qa diorama.vxc --out qa` |
| **3D `.glb` / `.vrm` / `.obj` model** | `voxlet bake-mesh hero.glb --representation surfel --retarget-presets --out-vxc hero.vxc --json` *(MCP: `voxlet_convert_asset`)* | `voxlet inspect hero.vxc --summary --json` + `render-qa` |
| **Need exact `actor_id` / `clip_id` for React/RN** | `voxlet inspect hero.vxc --summary --json` *(MCP resource: `voxlet://scene/summary`)* | Paste `quick_embed.web_tsx` |

## Who chooses the look?

- Follow the user's brief, supplied references and the established work. Preserve intentional departures and any constraints on a particular layer or object. An incomplete brief can still have a clear direction. Fill gaps in that direction without importing a preset.
- For an edit, inspect the accepted work first. Keep the visual identity of unaffected parts. Once a look has been accepted, continue from that result on later turns.
- Use the [optional directions](references/styles.md) to look up an explicit choice or help decide an open look. If the user wants choices, offer a short comparison for their subject and wait. If they delegate the choice, choose and briefly explain it. If their intent is unclear and the choice matters, ask a visual question. A subject alone does not authorize a preset.
- Apply a selected direction only within the requested scope. For a variant, open its parent guide and the chosen note. A parent selection alone leaves its variants unused. Respect explicit combinations and later changes of direction. Keep the editable artwork authoritative.

## Editable entities

For a measured character, building, plant or articulated object, use [construction and handoff](references/measured-assets.md). It covers source ownership, editable mesh import, stable point sampling and the next local edit. Use it selectively. A palette correction on an existing sprite needs only the original layer and its keys.

For a new entity, check `voxlet schema --list` first. Start with `voxlet schema entity-source --example` (`voxlet schema entity-v5 --example` on the 1.2.0 CLI) or [the complete project](../../docs/AUTHORING.md). Define stable part IDs, actor-relative side, parent links, locks and local anchors. Build `pixels` from ordered layers, `surface` from oriented patch samples. Use the compiler output for clip availability and pixel/particle provenance. Keep the directory for later edits.

For continuous control, first read project `history` and `describe`. Match the installed capabilities to the source version, existing drivers, part locks and axis. Follow [one guarded surface edit](./references/driver-edits.md) to reuse a parameter or trial a new one, then compare the same pose at half, full, zero and after clearing the override.

For a request like “move just the needle”, follow the [particle editing walkthrough](./references/particle-editing.md). Identify what must move and what must stay fixed. Choose membership, pivot, corrections, timing and checks from the artwork and user intent. Voxlet applies the edits and plays the resulting tracks. Inspect both moving and fixed samples before accepting.

Read exact layers or named patches with `source`. For raw particle surfaces, run `pick` and preview `neighborhood` before `sculpt` or a multi-point `draw`. Preserve the source point ID across insertions. Protect important openings and colors with sampled `ray` checks.

If the user points to a moving region, [probe it at the preview time and camera](../../docs/AUTHORING.md#selecting-particles-during-playback). Check ambiguous pixels and copy one confirmed group’s `selection` into `draw` or `split`. Use [`set_joint`](../../docs/AUTHORING.md#adjusting-a-rigid-joint) to fix a rigid pivot or parent. Recheck the listed actions and descendants.

For imported `dots` and native particles, trial `split` on one surface representation with an unlocked rigid part and a named point patch. Pass the picked `part`, `patch` and point ID as `seed`, optionally bounded by `radius`, or give exact `ids`. Edit the child in the same trial. Set a fresh `new_part` for another split. Use `describe` to check counts, move the child aside and show the exposed area to a human reviewer. Inferred points stay in a separate patch on the parent.

Use `describe`, `action` and `trace` before editing. Check the actual pose at several beats and camera angles. Apply a local `trial` or a bounded `repair` with a fixed policy. Inspect `--draft <id>` using `render` and read `trial` before accepting. Preserve `unknown` when the evidence cannot settle a question. Verify both packs and scenes with `check` and visually review `render-qa` images. A passing script alone does not perform that review.

When one actor shares its source with other actors, [preview the draft in the saved cast](../../docs/AUTHORING.md#preview-a-change-on-one-actor). Keep the original actor ID across cameras. Compare both actors, protected representations and motion peaks. Read the attached tile list and retrieve omitted or ambiguous frames by zero-based `image_index`. Describe any evidence gaps before seeking approval.

For [a later editing session](../../docs/AUTHORING.md#hand-off-editable-work), keep the original inputs, project history, exact candidate and visual evidence. For a pixel grid, keep the JSON recipe. With MCP add `out_recipe_path` to `voxlet_craft_pixel`, then use `read_recipe_path` alone to reopen it. Use fresh paths for changed versions.

For unknown sprite sheets run the read-only [sprite planner](../../docs/SPRITE_PLAN.md) first. Review grid confidence, empty cells, support points, suggested action ranges and track ambiguity before passing confirmed regions to the editable entity pipeline. A support point is a geometric estimate. Author the semantic socket or hit location separately.

## Golden Rules

1. **Match tool to complexity (L0 vs L1–L3)**: Never invent complex organic characters or detailed illustrations with procedural voxel ellipsoid loops — feed real artwork or 3D meshes (`.glb`/`.vrm`/`.obj`) through `dissect-sprite`, `dissect-layers`, or `bake-mesh`. For simple 8×8–48×48 retro pixel sprites, Socket accessories, icons, and VFX frames, use zero-image **L0 `voxlet craft-pixel`** (or MCP `voxlet_craft_pixel`).
2. **Engine stays domain-agnostic**: Put palettes, cards, rigs, and scenes in `examples/packs/<name>/` and `examples/scenes/<name>/` — never hardcode theme logic in `crates/*`.
3. **Preserve upstream licenses & non-commercial boundary**: Official packs (`examples/packs/shanhai-dex`) are MIT-licensed; third-party/community demo assets in this repository remain **strictly non-commercial**. Always include `NOTICE.md` when importing third-party artwork.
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

1. **Discover exact flags & JSON templates** (never guess): run `voxlet <cmd> --help` or `voxlet schema <pixel-grid|scene|pack|entity|entity-source|storyboard|host-packet> --example`.
2. **Build from the chosen source.** For an editable entity use `voxlet entity build` and take the representation's `.vxc` path from `entity-build.json`. For direct asset conversion follow the [pipeline recipes](./references/pipeline-recipes.md) with `--out-vxc target/<name>.vxc --json` or `--out-pack` + `--out-scene` for reusable packs.
3. **Validate & inspect IDs**:
   ```bash
   ./target/release/voxlet check target/<name>.vxc --json
   ./target/release/voxlet inspect target/<name>.vxc --summary --json
   ```
4. **GPU Visual QA**:
   ```bash
   ./target/release/voxlet render-qa target/<name>.vxc --out target/qa --sprite-qa --width 720 --height 540 --upscale 1
   ```
   Or in MCP: call `voxlet_sprite_qa` (returns QA metrics + multi-frame filmstrip PNG) and `voxlet_render_view` (supports `timestamps_ms: [0, 300, 600]` contact strips and `diag_views: true`). Inspect outputs against [`references/visual-qa-checklist.md`](./references/visual-qa-checklist.md).
5. **Export video / benchmark** (optional): `voxlet render-video target/<name>.vxc --out target/demo.mp4 --json` or `voxlet bench target/<name>.vxc --json`.

## Reference Files

- [`references/driver-edits.md`](./references/driver-edits.md) — Continuous surface parameter/driver, morph, and discrete appearance edits
- [`references/particle-editing.md`](./references/particle-editing.md) — Particle part splitting, painting, animation, and draft review walkthrough
- [`references/pipeline-recipes.md`](./references/pipeline-recipes.md) — Exact copy-paste SOPs for Pipelines L0, A, B, C, D, and E
- [`references/visual-qa-checklist.md`](./references/visual-qa-checklist.md) — Visual defect diagnosis table, alignment/alpha tuning, and license compliance checklist
