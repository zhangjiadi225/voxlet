# Voxlet

A data-driven **2.5D voxel sprite-stacking engine**, Web Canvas 2D renderer, Blender-inspired authoring workbench, and companion Agent Skill (`voxlet-craft`).

## Architecture

- **`packages/core` (`@voxlet/core`)** — Zero-runtime-dependency TypeScript core:
  - `voxlet:` / `pixel:` URI protocol (`protocol.ts`)
  - 4-view orthographic voxel carving & RGBA atlas baking (`voxelCarver.ts`)
  - 3-tier LOD & zero-CLS bleed metrics (`lod.ts`)
  - Keyframe-driven `MotionClip` engine with universal clips, character-specific overrides/signature commands, shortest-arc yaw interpolation, and zero-snap pose-snapshot blending (`motion/`)
  - Dual-theme palettes & built-in sprite packs (`packs/`)
  - Geometry & motion-continuity validator (`validator.ts`)
- **`packages/web` (`@voxlet/web`)** — HTML5 Canvas 2D renderer, unified outer-silhouette compositor, single global `rAF` scheduler, and React `<VoxletCanvas />` component with pointer-drag 360° turntable.
- **`apps/playground` (`@voxlet/playground`)** — Blender-style studio workbench:
  - **Modeler** (Quad/Single 4-view pixel sculptor + X-Mirror + real-time IoU check)
  - **Viewport** (2.5D turntable + slice explode + grid/anchors + simultaneous `24pt/28pt/64pt` light/dark preview strip)
  - **Inspector** (State Machine + Signature Command Triggers + console + runtime overrides + live dual-theme palette editor)
  - **Timeline / Action Editor** (Keyframe authoring + loop-seam closure check)
- **`skills/voxlet-craft`** — Companion skill enforcing 4-view orthographic consistency, loop seam closure (`pose(0) === pose(T)`), and transition smoothness via `validate-voxlet.mjs`.

## Quick Start

```bash
pnpm install
pnpm test
pnpm build
pnpm validate:skill
pnpm dev
```
