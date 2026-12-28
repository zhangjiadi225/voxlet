---
name: voxlet-motion
description: Design and revise Voxlet motion, including entrances, contact, follow-through, coordinated actors, camera beats and progressive particle effects. Use when poses read well but playback feels abrupt, disconnected, mistimed or hard to follow.
---

# Direct the action

State the main visual event in a sentence. Use the brief, approved poses and [reference observations](../voxlet-reference/SKILL.md) to decide where attention belongs before, during and after the event. Omit helpers that compete with it. Leave the user's style in control.

## Block the event

1. Place the key silhouettes and contact poses in the delivery camera first. Mark what holds still, what follows, what obscures the transition and what must be visible again. For an entrance, inspect the first visible edge. A tiny object already on screen can look like a pop when it scales up.
2. Establish the time of contact, peak change and release. Use a parent for rigid attachment and independent keys for lag or overlap. Add anticipation or settling only if it clarifies weight or intent. Compare the raw movement with and without camera motion.
3. Use [incoming easing and paths](../../docs/MOTION.md) for continuous motion. Timing controls *when*. Spatial controls determine *where*. Use tangent orientation for a travelling object with a clear forward direction. If the object's facing must stay stable through a stop or turn, key its rotation directly.
4. Coordinate the cast through named synchronization groups. Use phase to start farther into an action, a held opening pose for a delay and overlapping track windows for follow-through. Confirm the world clock, selected clip and intended actor group before seeking.
5. Use [surface tracks](../../docs/STAGING.md) when geometry should appear in place. Choose path distance for strokes, radial distance for a spreading contact, a mask for authored order, or seeded noise for dispersed change. Convert the moving point into surface-local coordinates. Split intersecting passes where nearest-path order is ambiguous. Keep trail and light keyed to the same event.

When a tool drives another part in the same surface rig, choose a [motion link](../../docs/MOTION_LINKS.md) by intent. Use `follow` for coincident anchors, `contact` for a response that fades on separation, or `trace` for a mark that stays. Align the tip with the target in its own coordinates. Keep the radius smaller than the gap to nearby strokes. Retime the source alone and verify the response before, during and after contact.

For independent actors, use [scene interactions](../../docs/MOTION_LINKS.md). Pick the source and receiving anchors in their own part coordinates. Use a follow constraint for attachment and a contact for an action or parameter that responds to separation. Move one actor during a paused preview and check both sides of the threshold. Keep timing-only coordination in the scene clock.

## Revise with evidence

Review the whole motion before refining details. If a contact slips, isolate the parent transform, pivot, path, camera and progress in that order. For a loop compare the approach and departure velocities as well as the endpoint pose. For reversible action check both directions and a direct seek. Save the editable source and cast, then run [dynamic visual QA](../voxlet-visual-qa/SKILL.md).
