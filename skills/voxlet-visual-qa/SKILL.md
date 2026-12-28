---
name: voxlet-visual-qa
description: Review moving Voxlet assets and scenes with engine checks, GPU frames, playback and matched comparisons. Use for grip errors, sliding feet, jitter, loop seams, local repairs, fidelity reports and review before acceptance or delivery.
---

# Review the performance

Record the exact source revision, cast, clip, camera, dimensions, sampling settings and clock. Keep the prior accepted version available. For a guarded project, query its checks first and render the candidate in isolation. Compare equivalent inputs before drawing conclusions.

## Inspect what a still misses

- Run `voxlet check scene.vxc`. Generate `voxlet render-qa scene.vxc --out target/qa` with the intended preset and action. Inspect **every** output. For specific times use `--seek-ms`. See [diagnostic checks](../voxlet-craft/references/visual-qa-checklist.md). Geometry and CPU probes help locate faults. The repository's publication gate requires a successful check and visual inspection of actual GPU frames.
- Watch at normal speed in Studio or use `voxlet render-video --help` to export with an exact clock. Record where attention is lost, the first abrupt change, and whether the motion reads at delivery size. Compare to the user's reference at matching **events** even when the durations differ.
- Step through first visibility, contact, maximum velocity, impact, light changes and release. Check both sides of each. Look for sudden size changes, sliding contact, occlusion errors, accidental holes, clipping and unstable highlights. Move the camera for scenes intended for free inspection. Move foreground parts aside in a trial to check inferred backing art.
- Play through the wrap and compare the final sample, the first sample and the neighbours on both sides. For synchronized motion, jump to a late event, pause, reverse if supported, then resume. Compare background, pose, particle coverage and camera with forward playback at that time. For stateful simulation use a controlled restart.
- If a defect appears, isolate one layer or one track. Change one cause and rerun the affected interval plus the original wide view. Preserve accepted elements.

## Compare a local revision

Use [matched frame comparison](references/matched-frames.md) for measured targets or a protected edit. Compare the approved and candidate frames at a fixed scale with an explicit allowed region. Inspect the difference map alongside both full frames. A lower average error can hide a changed face, sign or attachment.

## Review drawn action

Compare the approved art, the returned drawings and the actual playback at the same events. Find the first stage where they diverge. Arrange the relevant poses side by side at a common scale with times and a ground guide. Inspect enlarged strips of the head, hands with their prop, and feet with the ground. Include a neighbouring pose on each side of a suspected error. Keep full frames alongside crops so recentering cannot hide travel.

| Symptom | Evidence to inspect | Smallest useful response |
|---|---|---|
| Hands swap, double or lose a grip | Follow each sleeve to its shoulder across the overlap. Compare grip order, handle length in like views, negative space and any temporary color left behind. | Revisit ambiguous masks or the pose instruction. [Repair a single drawing](../voxlet-craft/references/drawing-sheets.md#repair-one-occurrence) when its neighbours are sound. |
| Scale flickers or a limb snaps back | Compare a stable landmark and the same point over three poses. Check row scale, pixel spacing, holds and camera movement. A deliberate rebound can reverse just as fast. | Correct a shared layout error once. Redraw only a faulty silhouette. |
| Contact looks late or disappears | Check the last clear gap, first contact and release on the actor clock. Inspect the resolved action, pose and draw order. An anchor can move correctly while the hand is hidden or its drawn fingertip has shifted. | Fix timing, attachment or artwork according to the first mismatch. Review visibility in the actual render. |
| A walk repeats the same leg or pops on turning | Compare same-foot contacts, travel direction and velocity across the wrap. Turn actor and camera separately through each relevant sector edge. Check asymmetric details and [the displayed variant](../../docs/AUTHORING.md#playback-identity-and-sampling). | Recut a half-stride loop or revise just the affected view and contact phase. |
| A local fix changes another pose | Compare source pixels including alpha outside the allowed region, other uses of the drawing, loop endpoints and other actors sharing the asset. Compare the final composite separately under matched settings. | Restore the last good version, check source sharing and make a narrower candidate. |

**Measure support in one coordinate system.** Label the supported foot and interval from the action. Follow the same sole point relative to the ground, including actor and window travel exactly once. Continue across a loop seam when the foot stays planted. For example, 8 pixels of travel and 5 pixels of opposite local foot motion leave 3 pixels of slip. Report peak drift, units, time and any tolerance from the brief. Exclude swing and flight. If the foot is obscured or the ground motion is unknown, mark that interval unresolved. The bottom of a sprite or a card's `--sprite-qa` estimate can belong to a shadow or prop.

For a sheet with confirmed anchors, [measure drift](../../docs/SPRITE_PLAN.md#share-selected-drawings) in a private export candidate. Read the returned `contacts[].drift_px` against the clip starts. An anchor track is public in the exported manifest. Remove private labels from the delivery request.

**Check cues separately.** In the [strike example](../voxlet-motion/references/drawn-actions.md#worked-timing-for-a-single-hammer-strike), inspect 166, 167, 199 and 200 ms for the gap, contact and release. If a host subscribes, advancing from 149 to 201 ms should cross the 167 ms cue once, even if no displayed frame catches it. An [actor seek](../../docs/ANIMATION.md#event-boundaries) is silent. A cue alone cannot prove visual contact.

## Report the result

Distinguish measured failures, suspected visual defects and unobserved intervals. Give the actor, action, part, reproduction time, expected result, actual evidence and smallest next correction for each issue. Report what was actually watched. If a required check is unavailable, leave the candidate unaccepted. Keep review renders outside the source tree unless a published preview was requested.
