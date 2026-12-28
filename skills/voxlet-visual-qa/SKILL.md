---
name: voxlet-visual-qa
description: Verify moving Voxlet assets and scenes with engine checks, GPU frames, playback and matched comparisons. Use before accepting a trial, shipping a scene, reporting fidelity, or diagnosing a difference between a still and playback.
---

# Review the performance

Record the exact source revision, cast, clip, camera, dimensions, sampling settings and clock. Keep the prior accepted version available. For a guarded project, query its checks first and render the candidate in isolation. Compare equivalent inputs before drawing conclusions.

## Inspect what a still misses

- Run `voxlet check scene.vxc`. Generate `voxlet render-qa scene.vxc --out target/qa` with the intended preset and action. Inspect **every** output. For specific times use `--seek-ms`. See [diagnostic checks](../voxlet-craft/references/visual-qa-checklist.md). Geometry and CPU probes help locate faults. The repository's publication gate requires a successful check and visual inspection of actual GPU frames.
- Watch at normal speed in Studio or use `voxlet render-video --help` to export with an exact clock. Record where attention is lost, the first abrupt change, and whether the motion reads at delivery size. Compare to the user's reference at matching **events** even when the durations differ.
- Step through first visibility, contact, maximum velocity, impact, light changes and release. Check both sides of each. Look for sudden size changes, sliding contact, occlusion errors, accidental holes, clipping and unstable highlights. Move the camera for scenes intended for free inspection. Move foreground parts aside in a trial to check inferred backing art.
- Play through the wrap and compare the final sample, the first sample and the neighbours on both sides. For synchronized motion, jump to a late event, pause, reverse if supported, then resume. Compare background, pose, particle coverage and camera with forward playback at that time. For stateful simulation use a controlled restart.
- If a defect appears, isolate one layer or one track. Change one cause and rerun the affected interval plus the original wide view. Preserve accepted elements.

Report the exact evidence, reproduction time, remaining limitations and what was actually watched. If a required check is unavailable, leave the candidate unaccepted. Keep review renders outside the source tree unless a published preview was requested.
