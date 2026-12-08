# Voxlet

A data-driven **single-asset 2.5D voxel sprite-stacking engine**, Web Canvas 2D renderer, Blender-inspired authoring workbench, and companion Agent Skill (`voxlet-craft`).

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full single-asset open engine architecture.

## Architecture

- **`packages/core` (`@voxlet/core`)** — Zero-runtime-dependency, zero-preset TypeScript engine kernel:
  - `voxlet:` / `pixel:` URI protocol (`protocol.ts`)
  - Generalized `W×D×H` voxel compiler (`voxelCompiler.ts`) supporting `ortho-views`, `indexed-slices`, `rgba-slices`, and PNG sprite-stack strip parsing (`parseSpriteStackStrip`), plus 4-view orthographic carver (`voxelCarver.ts`)
  - 3-tier LOD & zero-CLS bleed metrics (`lod.ts`)
  - Keyframe-driven `MotionClip` / `OpenMotionClip` engine with multi-part rigging (`ActorRigSpec`), slice `frameId` swapping, `explode` animation, `hold` playback mode, millisecond or normalized timing, custom easings/events, shortest-arc yaw interpolation, and zero-snap pose-snapshot blending (`motion/`)
  - Runtime asset & easing registry (`packs/registry.ts`)
  - Geometry & motion-continuity validator with `'avatar-strict'` and `'freeform'` profiles (`validator.ts`)
- **`packages/web` (`@voxlet/web`)** — HTML5 Canvas 2D renderer with direct `drawVoxlet(ctx, ...)` bring-your-own-context rendering, `ViewCamera` (`pitchScale`, `zoom`, `yaw`, `roll`), `RenderStyleOptions`, extensible `WebRenderRegistry` (`EffectRenderer` / `RenderPlugin`), sprite-strip importer, single global `rAF` scheduler, and React `<VoxletCanvas />` component with pointer-drag 360° turntable.
- **`apps/playground` (`@voxlet/playground`)** — Blank-canvas open single-asset workbench:
  - **Slice Modeler** (Arbitrary `W×D×H` Z-layer pixel sculptor, onion skin, X/Y mirror, unlimited custom palette + emissive colors, multi-part & multi-frame outliner, PNG sprite-stack strip importer)
  - **Viewport** (2.5D turntable + slice explode + guides + free camera controls)
  - **Inspector** (Part hierarchy & offsets, dimensions resize, live `ViewCamera` & `RenderStyleOptions` tuning, `freeform` validator)
  - **Timeline** (Root & per-part keyframe tracks, `frameId` swap, `explode`, `opacity`, `hold` mode, custom easings)
- **`skills/voxlet-craft`** — Companion skill enforcing 4-view orthographic consistency, loop seam closure (`pose(0) === pose(T)`), and transition smoothness via `validate-voxlet.mjs`.

## Quick Start

```bash
pnpm install
pnpm test
pnpm build
pnpm validate:skill
pnpm dev
```
