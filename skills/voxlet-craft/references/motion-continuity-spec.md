# Voxlet Motion Consistency & First/Last-Frame Seam Specification

## 1. Universal Clips vs Character-Specific Clips

- **Universal Clips** (`idle`, `thinking`, `working:search`, `working:code`, `streaming`, `awaiting-approval`, `completed-unread`, `failed`, `sleeping`, plus triggers `celebrate`, `wave`, `jump`) belong to the core engine so every sprite inherits cohesive state behavior automatically.
- **Character Overrides (`stateOverrides`) & Signature Commands (`customClips`)** travel inside `CharacterSpec`:
  - Prefix signature clip IDs with `<charId>:` (e.g. `catbot:laser_eyes`, `owl:head_360`, `terminal:bsod_glitch`).
  - Keep `supportsExpression` and ground-pivoted transforms (`dx`, `dy`, `tilt`, `scaleX`, `scaleY`, `stretchZ`, `yaw`) consistent across universal and bespoke actions.

## 2. Loop Seam Closure Rules (`mode: "loop"`)

Looping state clips restart cleanly from `t = 1` back to `t = 0`. A loop is valid ONLY if:

1. **Pose Continuity (`pose(t=0) === pose(t=1)`)**:
   - `|dx(1) - dx(0)| <= 0.15`
   - `|dy(1) - dy(0)| <= 0.15`
   - `|tilt(1) - tilt(0)| <= 0.03`
   - `|scaleX(1) - scaleX(0)| <= 0.03`, `|scaleY(1) - scaleY(0)| <= 0.03`, `|stretchZ(1) - stretchZ(0)| <= 0.03`
   - Shortest-arc `|angleDiff(yaw(0), yaw(1))| <= 0.05 rad`
2. **Integer Spin Turns**:
   - Continuous 360° turntable spins in a loop MUST use `spinYawTurns: 1` (or integer `2`, `-1`, etc.) rather than setting keyframe `yaw` from `0` to `6.28`, ensuring exact modulo `2π` equivalence without wrap-around snaps.
3. **Volume Preservation Rule**:
   - When squashing (`scaleY < 1`), widen `scaleX > 1` proportionally (`scaleY = 0.80` -> `scaleX ~ 1.16`); when stretching upward (`scaleY > 1`), slim `scaleX < 1` so voxel volume reads organic and snappy.

## 3. First/Last Frame Transition Continuity (`state <-> command` & `state <-> state`)

Whenever `VoxletActorController` switches clips (`setState`, `dispatch`, or `runSequence`), the transition follows two invariants:

1. **Live Pose Snapshot Blending**:
   - On clip change, the controller captures the exact current `Pose` (`blendFromPose`) rather than forcing `REST_POSE`, and eases across `blendInMs` (typically `90..220ms`) using `easeOutCubic` + **shortest-arc yaw interpolation** (`lerpAngleShortest`).
2. **One-Shot Rest Envelope (`mode: "once"`)**:
   - One-shot command triggers MUST start near `REST_POSE` (`t = 0`) and settle cleanly back to `REST_POSE` (`t = 1`, `dy` drift `<= 0.6`, `tilt` drift `<= 0.12`) with `blendInMs >= 80` and `blendOutMs >= 100`.
   - When the command completes at `durationMs`, `VoxletActorController` automatically blends back over `blendOutMs` into the active underlying state loop without a single dropped or popping frame.

## 4. Quantitative 60fps Smoothness Thresholds

Simulated at `16.67ms` frame steps across any transition sequence (`validateTransitionSmoothness`):
- `max |Δdy / frame| <= 2.2`
- `max |angleDiff(Δyaw) / frame| <= 0.75 rad`
- `max |ΔscaleY / frame| <= 0.18`
