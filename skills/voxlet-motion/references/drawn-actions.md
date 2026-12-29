# Direct a drawn action

Start with the approved pose and the event the audience must see. For a revision, keep the good drawings and work from the failed interval. A pose list can live in the current work notes. The editable entity owns the actual keys.

## Block before adding drawings

1. **Start with the extremes.** Place the clearest silhouette, the pose that leads into it and the pose that resolves it on one ground line. Play those poses with rough holds at delivery size. If the action is unclear, change the staging or the extremes before filling gaps.
2. **Write a visible instruction for each needed drawing.** Give the facing, loaded leg, hips, leading limb, free hand, gaze, prop and overlaps that matter. Make each instruction usable when the sheet is rearranged. For example, “Facing right, weight over the back boot, near hand at the butt of the handle, far elbow behind the helmet, hammer head just above the left shoulder.” Keep the character's own sides explicit when the view changes.
3. **Separate travel from pose.** Choose where forward travel lives, such as the actor path or the drawings. Keep a shared canvas root. A planted foot moves back relative to a travelling body. A jump needs visible space under both feet. Pinning every picture to its lowest pixel erases this information.
4. **Find the rhythm.** Try a longer preparation, a short committed move and a readable contact. Let the body settle before loose material finishes moving if it helps show weight. Hold the actual accepted drawing when possible, especially at entry and return. If the motion reads with the current poses, stop adding frames.

For a video reference, isolate one useful take. Keep source timestamps on the chosen extremes and on either side of fast contact. Remove camera travel from the pose study. Draw over those roughs in the approved character's proportions. Retain intentional differences in stride, weight and silhouette. A source frame number alone cannot specify a hold after retiming.

## Stage a reaction

Find the pose where the viewer can tell that something has changed. Try it beside the preceding pose with the effects and camera motion set aside. Decide how much of the change belongs to timing, how much to a new shape and how much to where the actor looks or points. A deliberate pause can be the strongest action.

- **Give the movement a cause.** A sound might interrupt a reach before the actor turns. A deliberate signal might start with a change of support. A startle can move the whole body together. Choose the order that expresses this character. For a figure without a face, aim its most directional shape or interrupt a familiar rhythm.
- **Make the gesture readable.** Follow the leading edge through its arc. When a hand approaches a face, check the gap just before it overlaps and the expression that remains visible. A hand can open while the gaze holds. If two accents compete, try moving one earlier or keeping it quiet. Let an established grip or brace constrain what the rest of the body can do.
- **Play through the end.** Mark where the main effort stops. Decide whether the actor holds, relaxes or carries that momentum into the next action. Watch the last moving detail return to support or pass into the next beat. For a loop, give the return its own intent when a reversal would undo the acting.

For example, a proud archer pretending to ignore a miss could leave the bow extended, drop the eyes briefly, then lower the bow with exaggerated care. A brash archer might already be reaching for another arrow. Neither needs a prescribed number of beats. Fit the available drawings and holds to the chosen reading.

For a **turn in place**, distinguish the passing pose from the landing. On a toe pivot the heel can travel while the toe stays in contact. The head may already face the target while the chest is still oblique and the free foot is crossing. A loose hem can keep travelling after the body faces front. Check the narrowest side view and the first newly exposed shape. If the shot cuts here, carry the unfinished part of the action into the next view. A fully settled pose on both sides can erase the turn.

## Choose the smallest useful drawing request

Use only the rows needed for the action. The six labels follow [Agent Sprite Forge's painted motion workflow](https://github.com/0x0funky/agent-sprite-forge/blob/6b4e565a14712af701d94acd13cdbbeb1633d14a/skills/generate2dsprite/references/painted-motion.md). They describe requests to an artist or an available drawing tool. Voxlet imports the resulting art.

| What is missing | Supply | Decide whether to keep it |
|---|---|---|
| Key poses (`keys`) | Approved still, scale reference and one independent sentence per pose | Read the action from silhouettes. Trace both hands to their shoulders. |
| Consistent scale (`fit`) | Good roughs placed on the intended grid with the same reference feature | Check size and pixel spacing across rows. Keep deliberate compression and stretch. |
| A specific transition (`between`) | The two neighbours, fraction through the move and a visible difference from each | Reject a duplicate endpoint. For a swing, follow the tip's arc and keep grip order. |
| Even spacing (`even`) | Two fixed ends and just the missing positions of a steady movement | Compare distances along the path. Keep authored accents and holds outside this span. |
| The other half of a stride (`swap`) | First half with named supports and the limb roles exchanged | Verify the opposite foot carries weight. Keep handed props and asymmetrical marks attached. |
| A local repair (`mend`) | The offending drawing between its neighbours, the master and the allowed region | Recheck the defect, protected area and playback. Redraw the pose if its weight or silhouette is wrong. |

## Worked timing for a single hammer strike

This example uses six playback positions at 60 time units per second. Position zero is the first drawing. Intervals include the start and exclude the end. The final pose reuses the ready drawing.

| Position | Drawing | Units | Interval in ms | Visible decision |
|---|---|---:|---|---|
| 0 | Ready | 6 | 0–100 | Both boots down, handle across waist |
| 1 | Lift | 3 | 100–150 | Back boot loaded, hammer behind shoulder |
| 2 | Swing | 1 | 150–167 | Hips forward, head of hammer still clear of target |
| 3 | Strike | 2 | 167–200 | Front boot loaded, hammer face touches target |
| 4 | Rebound | 3 | 200–250 | A gap opens while knees remain bent |
| 5 | Ready | 3 | 250–300 | Original grip and silhouette restored |

Round **cumulative** time to the nearest millisecond, then subtract adjacent boundaries if durations are needed. Here the boundaries are `[0,100,150,167,200,250,300]`. Six uniform drawings at 20 fps also last 300 ms but make contact 17 ms early. [Import the reviewed sheet with its boundaries](../../voxlet-craft/references/drawing-sheets.md#keep-uneven-holds).

If the host needs an impact cue, associate it with the **occurrence** at position 3. A drawing can recur. Recompute its time after changing holds and revisit the occurrence after inserting or reordering drawings. The host can [subscribe before playback](../../../docs/ANIMATION.md#subscribe-and-play) with `{"name":"impact","time_ms":167}` in its complete marker list for this actor and logical clip. Replacing the subscription replaces the list. Keep markers and application responses in the host. Record the matching asset revision for reload.

## Build a walk or a turn

- Mark touchdown, loaded support, push-off and swing for each foot. For a full stride, return to the same foot with the same travel direction. Compare a half-stride candidate against the full cycle, especially when the legs look alike. Treat a video loop finder as a proposal. Keep the closing pose as a timing boundary so it adds no unintended pause.
- For eight directions, lay out one row per facing with the same contact phases in each column. Check front, back and side silhouettes before adding diagonals. Mirror only when the design, grip, lighting and motion permit it. For an asymmetric design, redraw the affected views or parts. Keep the same actor-relative attachment even when it disappears from view.
- With [direction variants](../../../docs/AUTHORING.md#playback-identity-and-sampling), associate the actual clips with the intended camera-relative sectors. The logical action owns duration and looping. Compare each variant at the same normalized progress, including both sides of a sector boundary. A row number on a sheet has no inherent facing.
- Review [support, timing and the seam](../../voxlet-visual-qa/SKILL.md#review-drawn-action) before polishing. When only timing fails, keep the drawings. When one contact fails, preserve the other accepted poses.
