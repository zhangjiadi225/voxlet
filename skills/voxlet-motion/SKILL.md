---
name: voxlet-motion
description: Design and revise Voxlet motion, from a still or video to character acting, key poses, in-betweens, timed holds, directional walks and loops. Use for contact, follow-through, coordinated actors, camera beats, progressive particle effects or playback that feels abrupt or mistimed.
---

# Direct the action

State the main visual event in a sentence. Use the brief, approved poses and [reference observations](../voxlet-reference/SKILL.md) to decide where attention belongs before, during and after the event. Omit helpers that compete with it. Leave the user's style in control.

## Choose what needs to move

Try the existing drawings, joints and clocks first. A held expression can follow a rotating head. Turning a hand edge-on may require a new drawing. For a late impact, try shortening the preceding hold before changing the art.

For a character performance, [stage the change of intent](references/drawn-actions.md#stage-a-reaction) in the poses or joint tracks. Decide what the audience notices first, what holds their attention and what can stay still. Judge the gesture at playback size before spending drawings on secondary detail.

For drawn action, use [key poses, selective in-betweens and timing](references/drawn-actions.md) to block a move from a still, adapt a performance clip or repair a stride. Pass the ordered poses, holds, support intervals, contact cues and protected details to [drawing production](../voxlet-craft/references/drawing-sheets.md). For an existing rig or effect, continue with its tracks below.

When a transition needs new art, use [a reference strip](../../docs/SPRITE_PLAN.md#guide-and-repair-a-drawing) with the surrounding key cells. For a repeated pose, list its cell again in the delivery clip and give each occurrence its own hold. Carry contact times into the [share manifest](../../docs/SPRITE_PLAN.md#share-selected-drawings).

## Block the event

For a rigid surface pose, use the optional [coordinate and joint helpers](references/pose.md) to place anchors or convert between local and world space. For existing motion, [inspect the saved pose](../voxlet-craft/references/revise.md#inspect-a-surface-rig) and [measure contacts on playback](../voxlet-craft/references/revise.md#check-a-saved-action).

1. Place the key silhouettes and contact poses in the delivery camera first. Mark what holds still, what follows, what obscures the transition and what must be visible again. For an entrance, inspect the first visible edge. A tiny object already on screen can look like a pop when it scales up.
2. Establish the time of contact, peak change and release. Use a parent for rigid attachment and independent keys for lag or overlap. Add anticipation or settling only if it clarifies weight or intent. Compare the raw movement with and without camera motion.
3. Use [incoming easing and paths](../../docs/MOTION.md) for continuous motion. Timing controls *when*. Spatial controls determine *where*. Use tangent orientation for a travelling object with a clear forward direction. If the object's facing must stay stable through a stop or turn, key its rotation directly.
4. Coordinate the cast through named synchronization groups. Use phase to start farther into an action, a held opening pose for a delay and overlapping track windows for follow-through. Confirm the world clock, selected clip and intended actor group before seeking.
5. Use [surface tracks](../../docs/STAGING.md) when geometry should appear in place. Choose path distance for strokes, radial distance for a spreading contact, a mask for authored order, or seeded noise for dispersed change. Convert the moving point into surface-local coordinates. Split intersecting passes where nearest-path order is ambiguous. Keep trail and light keyed to the same event.

When a tool drives another part in the same surface rig, choose a [motion link](../../docs/MOTION_LINKS.md) by intent. Use `follow` for coincident anchors, `contact` for a response that fades on separation, or `trace` for a mark that stays. Align the tip with the target in its own coordinates. Keep the radius smaller than the gap to nearby strokes. Retime the source alone and verify the response before, during and after contact.

For independent actors, use [scene interactions](../../docs/MOTION_LINKS.md). Pick the source and receiving anchors in their own part coordinates. Use a follow constraint for attachment and a contact for an action or parameter that responds to separation. Move one actor during a paused preview and check both sides of the threshold. Keep timing-only coordination in the scene clock.

## Revise with evidence

For a localized timing request, write down the beats that must survive and which track owns the change. In [Flight of light](../../examples/styles/README.md#compare-an-edit), the scalar `pulse` assembles the butterfly. The opposing `west` and `east` angles fold the wings. Lengthen the glide during the assembled interval by changing those angles together. Keep the point addresses, morph deltas, formation curve and wrap. Check the two extremes, the crossing, and the transition back into dispersal.

For secondary motion, mark the parent's change of speed or direction, the tip's path and its last visible response. Keep the root attached. A stiff piece can stop with the parent while a loose end travels past it, reverses and loses amplitude. Reuse a held drawing where the movement falls below the visible scale. Check the face or carried prop from another angle when available. For a fixed action, try a short independent child track before considering a runtime response to arbitrary forces.

Review the whole motion before refining details. If a contact slips, isolate the parent transform, pivot, path, camera and progress in that order. For a loop compare the approach and departure velocities as well as the endpoint pose. For reversible action check both directions and a direct seek. Save the editable source and cast, then run [dynamic visual QA](../voxlet-visual-qa/SKILL.md).
