---
name: voxlet-craft
description: Design, author, and validate Voxlet 2.5D stacked-voxel sprites, dual-theme palettes, state machines, and character-specific motion clips with strict orthographic carving consistency and first/last-frame transition continuity. Use when adding or modifying Voxlet characters, StylePacks, custom animations, or command triggers.
---

# Voxlet Craft — Sprite-Stacking & Motion Continuity Skill

Follow this mandatory workflow whenever designing new Voxlet characters (`VoxelViews`), `StylePack` JSON bundles, or custom `MotionClip` animations (universal states or character-specific signature commands).

## Mandatory Workflow

1. **Read Geometry & Anchor Rules First**: Read [`references/voxel-stacking-spec.md`](references/voxel-stacking-spec.md) before authoring any 4-view (`front / back / side / top`) `16×16` grid.
2. **Anchor to Golden Coordinates**:
   - Feet / base contact at rows `13–14` (carved bottom slice `z <= 2`), leaving row `15` clean for outline clearance.
   - If `supportsExpression: true`, keep solid head voxels at rows `5–8` (`x = 5..10`) so L2 eyes never float in empty space.
   - Only use `.` and the 6 semantic slots (`o`, `b`, `s`, `h`, `a`, `e`); never hardcode raw hex colors inside `views`.
3. **Follow Motion Continuity & Seam Rules**: Read [`references/motion-continuity-spec.md`](references/motion-continuity-spec.md) before authoring any `MotionClip` (`state` loop or `command` one-shot).
   - **Loop Seam Invariance**: For `mode: "loop"`, `t=0` and `t=1` keyframes must share identical `dx, dy, tilt, scaleX, scaleY, stretchZ` and `yaw (mod 2π)`, and `spinYawTurns` must be an integer.
   - **First/Last Frame Transition Continuity**: For `mode: "once"`, start/end near `REST_POSE` with `blendInMs >= 90` and `blendOutMs >= 140`, so switching from *any* live state into a signature command and back never snaps.
4. **Run Deterministic Gate Before Hand-Off**:
   ```bash
   pnpm --filter @voxlet/core build
   node skills/voxlet-craft/scripts/validate-voxlet.mjs --builtin
   # or validate a custom JSON asset file:
   node skills/voxlet-craft/scripts/validate-voxlet.mjs path/to/character-or-pack.json
   ```
   Never ship assets that fail mean back-projection IoU (`>= 0.85`, target `>= 0.90`), `strayVoxelCount === 0`, loop seam checks, or 60fps transition smoothness checks.
