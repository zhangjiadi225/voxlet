---
name: voxlet-craft
description: Design, author, and visually QA Voxlet 2.5D stacked-voxel sprites, modular IK characters, multi-frame flipbooks, portable `.voxlet.json` / `.motion.json` bundles, and continuous motion clips. Use when building Voxlet assets, parts rigs, IK limbs, animations, or exporting deterministic QA sheets & GIFs.
---

# Voxlet Craft v2 — Open 2.5D Sprite-Stacking & Modular Motion Skill

Voxlet is a **single-asset open 2.5D voxel sprite-stacking engine** (`@voxlet/core` + `@voxlet/web`). You are **not** restricted to `16×16` or 6 colors: author arbitrary `W×D×H` true-color (`rgba-slices`) or indexed stacks, multi-part rigs, frame-by-frame expression/pose swaps (`frames`), spine twist (`twistYaw`), and analytic 2-bone IK limbs (`limb`).

**Golden Rule**: Never consider a stack finished until you have rendered its turnaround strip, contact sheet, and animated GIF with `scripts/render-qa.py` and visually inspected the generated PNGs.

---

## 0. Pick the Right Modeling Path

```text
What kind of character / asset are you making?
├── Path 1: Chunky pet, animal, mascot, vehicle, prop (奶龙, 耄耋, cat, car, diorama)
│     -> 4-View Orthographic Carving (`TOP / SIDE / FRONT / BACK`) at 20–48³ voxels
│     -> Put organic motion (ears flapping, tail whipping, blink, chomp, paw step)
│        into discrete flipbook frames (`f0..fN`) + root squash/bounce/yaw!
│
├── Path 2: Articulated chibi humanoid / mascot with bending knees or swinging arms
│     -> Author INDEPENDENT modular parts (`head`, `torso`, `boot_l/r`, `arm_l/r`, `leg_l/r`)
│     -> NEVER carve a static statue and chop overlapping hair/sleeves/skirts!
│     -> Use `limb` (analytic 2-bone IK) for legs/arms so slices stay flat horizontal (zero shearing),
│        `twistYaw` on torso (hips -> shoulders counter-twist), and `frames` on head for blinking/expressions!
│
└── Path 3: Standalone reusable motion pack (`*.motion.json`)
      -> Authored around canonical part IDs (`body`, `head`, `arm_l`, `arm_r`, `leg_l`, `leg_r`, `tail`, `hair_back`)
```

---

## 1. Mandatory Asset & Geometry Workflow

1. **Read [`references/voxel-stacking-spec.md`](references/voxel-stacking-spec.md)** before writing slices or carving scripts.
2. **Choose Voxel Scale from Shot Size**:
   - **Chunky pixel / tiny companion**: `16³–28³` voxels. Keep every structural feature (`ears`, `limbs`, `antennas`) `>= 2` voxels thick so pixels don't flicker at 45° yaw.
   - **Showcase / Hero chibi**: `32³–56³` voxels (`48×38×64` max sweet spot for fast Canvas rendering).
3. **Never Rotate Static Flat Slices Past ~30° Without Either Modular IK or Flipbook Frames**:
   - Horizontal 2.5D slices excel at `yaw` (360° spin), vertical bounce (`dy`), squash & stretch (`scaleX/Y`, `stretchZ`), and progressive `twistYaw`.
   - For **walk/run/wave** on a humanoid: either sample discs along a 2-bone IK chain (`RigLimbSpec`) OR provide explicit voxel action frames (`frames: { f0, f1_step_l, f2_step_r }`).
   - Always include **at least `f0` + `f1_blink`** (and `f2_happy` when expressive) on any living character head so it feels alive while idling!
4. **Zero-Seam Joint Pivots**:
   - Every articulated part MUST declare its normalized anatomical joint `model.pivot` (`0..1`), with child `offset` computed relative to its parent's world pivot so rest-pose seam error is `0.000`.

---

## 2. Mandatory Motion Workflow

1. **Read [`references/motion-continuity-spec.md`](references/motion-continuity-spec.md)** before writing clips.
2. **Core Animation Invariants**:
   - **Grounded `idle-breath`**: Keep `dy = 0` so feet stay firmly planted on the ground shadow (never float while breathing!). Use `stretchZ` + subtle `scaleX/Y` volume preservation + blinking `frameId` + gentle tail/head sway.
   - **Walk cycle (`walk-bounce`)**: Combine `dy` double-beat bounce with torso `twistYaw` (hips turn with leading leg, shoulders counter-twist) and either IK foot targets (`tx/ty/tz`) or hip-pivoted limb swings.
   - **Loop seam closure**: `t = 0` and `t = 1` must match identically on both root `keyframes` and every `partTracks` track; continuous spins MUST use integer `spinYawTurns` (`1`, `2`, `-1`).
   - **Blender/Cutout check**: Never put `explode > 0` inside normal locomotion or celebratory jump clips unless building a deliberate hologram/explosion effect.

---

## 3. Mandatory Verification & Visual QA Gate

Run all three gates before delivering any asset or motion clip:

```bash
# 1. Core build + structural & continuity validator
pnpm --filter @voxlet/core build
node skills/voxlet-craft/scripts/validate-voxlet.mjs path/to/asset.voxlet.json

# 2. Deterministic multi-angle turnaround, contact sheets, and animated GIFs
python3 skills/voxlet-craft/scripts/render-qa.py path/to/asset.voxlet.json \
  --out /tmp/voxlet-qa --size 180 --skeleton

# 3. Visually inspect turnaround.png and every <clip>-sheet.png with an image reader!
```

Wait to check:
- Does `turnaround.png` hold solid silhouettes from Front `0°`, `3/4 45°`, Side `90°`, and Back `180°` without blinking 1px gaps or hollow faces?
- Do feet touch the ground shadow cleanly in `idle` and `walk` contact frames, with visible `f1_blink` / `f2_happy` facial life?
- With `--skeleton`, do the cyan IK bones and amber joint dots sit centered inside limbs and hips/shoulders?

---

## 4. Lessons & Pitfalls (Learned from Sprite-Stacking Production)

| Symptom | Root Cause | Hard Rule |
| :--- | :--- | :--- |
| Limbs smear like Venetian blinds when lifted high | Big `tilt`/`roll` on static horizontal slices or `pitch` > 35° | Use `limb` 2-bone IK (flat horizontal samples) or `frames` flipbook poses for wide limb motion |
| Eyes/features look dead & figurine-like | Single static face texture (`f0` only) | Always author `f1_blink` (2–3px eyelid close) + expression swap triggered in idle/action tracks |
| Character zooms in/out while turning 360° | Renderer bounds recomputed from dynamic rotated bbox | Compute `voxelUnit` from static rest-pose extents only |
| Torso turns like a rigid brick during walk | Rotating `body` uniformly around `yaw` | Use `twistYaw` on torso/body so waist turns with hips and chest turns with shoulders |
| Hair/skirt/sleeves tear holes when limb swings | Sculpted as one solid statue and sliced by planes | Model each movable part cleanly with overlapping/capsule joints; leave sleeves independent of torso |
| Feet float above shadow or clip below it | Breathing animation uses negative `dy`, or missing `pivot` | Keep `dy = 0` when standing; place `body`/`leg` ground pivots cleanly at sole `z = 0` |
| 1px ears/ribbons vanish at 45° camera yaw | Thin 1-voxel features lost under nearest-neighbor rotation | Author protruding thin ears/fins/antennas `>= 2` voxels thick |
| Scrubbing timeline ignores time or snaps parts | `scrubTimeMs` compared to `stateEnterMs` | Always pass clip-local `overrideElapsedMs` when scrubbing; blend part transforms on switch |
