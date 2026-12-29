# Voxlet project vision

[简体中文](VISION.zh-CN.md) · [Documentation](README.md) · [Architecture](ARCHITECTURE.md)

**Keep visual work editable, reusable and responsive across applications.** An artist or an agent can start with a drawing, add structure when needed and retain the character's identity, actions and timing as the work evolves.

## Why share an engine?

Consider a character that thinks on a web page, follows the cursor on a desktop and appears in a short film. The author wants to correct its foot anchor once. Each host needs to know which action played, when contact occurred and whether an instruction took effect.

Voxlet shares those rules through Rust and `wgpu` across the browser, native devices and offline rendering. Fidelity and throughput depend on the asset, resolution and device. See the [benchmark conditions](BENCHMARK_REPORT.md).

## Four responsibilities

1. **Prepare assets.** Compile pixel grids, images, sprite sheets, cutouts, video and meshes. Apply matting, palette locking, alignment, loop selection and compression according to the input. Preserve original transparent pixels when the author requires fidelity.
2. **Reuse entities.** The editable source owns parts, pivots, joints, colors and actions. Representations can share an `entity_id`, scale, anchors and action names. Check the target's actual bindings before transferring a performance. Keep the source for future edits.
3. **Run and render.** Actors can play different actions and wear different equipment in the same scene. The engine owns simulation, receipts, camera evaluation, particles and rendering. The host owns input, permissions, decisions and trigger times.
4. **Support observation and correction.** Agents inspect a scene, propose a change and read the outcome through CLI, MCP or host interfaces. Check rendered views as well as structural evidence. The original project retains approval authority.

## Choose the simplest useful representation

| Level | Goal | Starting point |
|---|---|---|
| L0 | Small props, icons and retro sprites | A palette and character grid, or voxel primitives |
| L1 | A drawing, sprite sheet or short video | Frame playback with optional anchor alignment and loop selection |
| L2 | Layered characters and equipment | Separate only parts that move or change independently |
| L3 | Free camera movement | Bake a mesh into micro-voxels or oriented surface particles |
| L4 | Interactive scenes and films | Combine verified assets using actions, cameras and timed cues |

L0–L3 describe ways to represent an asset. L4 describes how to combine assets in a scene. A finished sprite can go straight into a scene alongside a baked mesh. Add layers or depth only when the work needs them.

## Product boundaries

**Studio is the interactive engine playground.** People can try an example and change its parameters. Agents can inspect the corresponding source, state, storyboard and evidence. Saved projects and exports preserve reproducible results. An example should show how another application can use the same engine.

Generation and decisions belong to external models. Artists use their preferred illustration and modeling tools. Keep model runtimes and theme-specific content out of the engine. Characters, palettes, outfits and example choreography travel with the work.

## Decision rule

Remove Studio and change the subject. Which behaviors still need identical semantics in other hosts? Keep those rules in the engine. Prefer an existing recipe, storyboard or host call when it already expresses the desired effect.
