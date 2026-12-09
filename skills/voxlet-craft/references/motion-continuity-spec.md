# Voxlet Motion Continuity, Spine Twist & IK Specification (v2)

## 1. Open Motion Clip Schema (`MotionClip` / `*.motion.json`)

```ts
export interface PartKeyframe {
  t: number;            // 0..1 (normalized) or ms when clip.timeUnit === 'ms'
  ease?: EasingSpec;    // linear | easeInOutSine | easeOutCubic | easeInOutCubic | easeOutBack | step | cubic-bezier
  x?: number; y?: number; z?: number;
  yaw?: number;         // radians around world Z
  tilt?: number;        // 2D screen tilt around ground/pivot
  pitch?: number;       // local forward/back rotation (+pitch tips +Z toward +Y front)
  roll?: number;        // local side rotation (+roll tips +Z toward +X right)
  twistYaw?: number;    // progressive Z twist across part height (bottom -> top)
  tx?: number; ty?: number; tz?: number; // IK target deltas (voxels) for part.limb
  scaleX?: number; scaleY?: number; stretchZ?: number;
  opacity?: number;
  frameId?: string;     // flipbook slice swap (e.g. 'f1_blink')
  explode?: number;
}
```

### Canonical Cross-Character Part Names (for Portable `.motion.json` Packs)
- `body` (root/torso), `head`, `hair_back`, `tail`, `arm_l`, `arm_r`, `leg_l`, `leg_r`.
- Portable motions can remap keys on import via `mergeMotionIntoRig(rig, clip, partAlias)`.

---

## 2. Sprite-Stacking Kinematics Best Practices

1. **Feet Grounding**:
   - In standing/idle clips, keep root `dy = 0` and apply breathing through `stretchZ` (`1.00 -> 1.018`), slight volume compensation (`scaleX` / `scaleY`), and head/arm/tail micro-motion.
   - Only lift root `dy < 0` during airborne walk apexes or jumps (`happy-hop`).
2. **Torso Progressive Twist (`twistYaw`)**:
   - During walking or expressive waves, apply `twistYaw` on `body`/`torso` (`±0.10 .. ±0.18` rad) so hips counter-rotate naturally against shoulders rather than turning like a rigid statue.
3. **2-Bone IK Limbs (`part.limb`)**:
   - Drive feet/hands smoothly using local end-effector deltas `(tx, ty, tz)`.
   - The solver computes `mid` (knee/elbow) from `upperLength`, `lowerLength`, and `bendHint` (`+Y` for knees, `-Y` for elbows), then renders flat horizontal cross-section slices along `root -> mid -> end` with zero tilt-smearing.
4. **Natural Chibi Blinking & Micro-Timing**:
   - Trigger `f1_blink` cleanly for ~70–120ms near `t = 0.72..0.80` of an `idle-breath` loop (or mid-stride in longer walk cycles), returning cleanly to `f0` before `t = 1.0`.
   - Note: `evaluatePartTrackAtT` treats exact keyframe timestamps (`localT >= 1 - 1e-6`) inclusively on `frameId`, so `{ t: 0.72, frameId: 'f1_blink' }, { t: 0.79, frameId: 'f0' }` triggers reliably.

---

## 3. Loop Seam & Clip Transition Continuity

- **Loop Mode (`mode: "loop"`)**:
  - Root `keyframes` and all `partTracks` must match identically between `t = 0` and `t = 1` (`|Δdx|,|Δdy| <= 0.15`, `|Δtilt| <= 0.03`, `|Δyaw| <= 0.05 rad`).
  - 360° spins MUST use integer `spinYawTurns` (`1`, `2`, `-1`) with neutral start/end `yaw`.
- **Smooth Clip Switching & Scrubbing**:
  - `VoxletActorController` snapshots both root `Pose` and every part's `worldTransform` + `limbJoints` when switching states/commands, blending across `blendInMs` cleanly without popping limbs.
  - Interactive timeline scrubbers must pass clip-local `overrideElapsedMs` so scrubbing evaluates exact clip progress regardless of page uptime.

---

## 4. Quantitative Validation Gates

1. `validate-voxlet.mjs`: verifies `freeform` structural validity, `PartKeyframe.frameId` existence, `limb.upperLength > 0`, and loop seam closure.
2. `render-qa.py`: renders `turnaround.png`, `<clip>-sheet.png` (8 frames), and `<clip>.gif` deterministically so visual continuity, ground contact, and IK joints are inspected before shipping.
