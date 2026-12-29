# Produce and repair drawings

Start with the [approved design](../../voxlet-reference/SKILL.md#carry-a-design-across-drawings) and the part of the [action](../../voxlet-motion/references/drawn-actions.md) that needs art. For a single bad pose, go straight to [local repair](#repair-one-occurrence).

## Choose the source

| Available material | First move |
|---|---|
| Editable actor | Inspect the revision, active representation, parts, locks, drawings and motion. Try an existing pose, timing or joint change before commissioning art. |
| Small original pixel design | Use [the L0 pixel grid recipe](pipeline-recipes.md). Preserve the grid recipe for the next edit. |
| A still and a desired action | Retain an untouched master, transparent working art, original dimensions and placement. Stage the extremes before requesting transitions. Keep one layer until separate control or replacement justifies more. |
| Video | Use `dissect-video` for usable footage. For a motion study, select poses from one take and redraw against the master. Keep source times, framing and the reason for a rejected take so the next attempt addresses that issue. |
| A finished sheet | Review the grid and anchors first. Use `dissect-sprite` for uniform timing, [fixed-canvas proofing](../../../docs/AUTHORING.md#proofing-a-hand-drawn-sprite) for exact hand drawings or [reviewed regions](#keep-uneven-holds) for editable pixel animation. |
| Independent hand-drawn parts | Preserve each part's source PNG, canvas origin, pivot, anchors and paint order in [live 2D drawings](../../../docs/AUTHORING.md#live-2d-drawings). Use separate views for live drawings and baked palette layers. |

## Prepare art for a performance

Start with the moment that asks the most of this design. A turn can expose a hidden side, an expression can change the cheek outline, a mechanical latch can open a gap. Compare that pose with the approved art at the actual viewing size. A small silhouette change can do the whole job. Reserve alternate views, part drawings and close detail for changes the audience will see.

| What changes on screen | What to prepare |
|---|---|
| A rigid shape moves, all attachments stay visible | Try the existing drawing and pivot. Track the point of contact in the moving part's space. |
| The outline changes, two parts trade depth or a hidden area appears | Draw the new silhouette, including the exposed backing. A single combined pose may be clearer than splitting every digit or link. For a moving camera check the required viewing arc before choosing flat art. |
| One detail changes while a pose holds | Reuse the approved pose. If independent control matters, keep a replacement drawing registered to its parent, such as a folded ear against a still head. Otherwise use a single revised cell. |
| A close view reveals detail absent from the wide drawing | Work from the highest-detail approved art. Carry the spacing of landmarks, the color masses and the pose through the cut. Supply a matched closer drawing when enlargement leaves the expression unreadable. |

When commissioning art, translate the desired effect into **visible differences between neighbours**. State which reference wins when views disagree. For example, “Keep the clasp on the wearer's left shoulder. As the far arm passes behind the collar, let the elbow disappear. We see the cuff again above the collar in the next drawing.” Leave the artist room to solve the remaining shapes. If a prop stays in one hand, name what the other hand can do. A sheet that restages the same gesture in different crops still needs the missing poses.

For a revision, give the artist the last good pose and the next required result. Describe the missing shape by a landmark the artist can place, such as “the cuff clears the jaw and comes to rest below the collarbone.” Preserve the approved crop, scale and light. Keep a new drawing only for the occurrence that needs it. Retain the accepted drawings, their placement and the action keys together in the editable source.

## Prepare a request and read the result

Use [the native drawing workflow](../../../docs/SPRITE_PLAN.md#guide-and-repair-a-drawing) for an executable strip, mask and patch example. A guide with `cells:[0,null,1]` places an empty slot between two approved poses. Add temporary color marks only on the copy shown to the painter. Apply the returned cell through the reviewed mask on a clean copy. Reuse the current sheet for [standalone playback](../../../docs/SPRITE_PLAN.md#share-selected-drawings) when the user just wants the animation.

Keep each attempt with its inputs in the working area. Reuse the existing project history for accepted versions. For an external artist or model, provide only the relevant authorized references, in a stable order. A useful request fits in a few lines.

> **Reference 1** establishes character, palette, proportions and grip. **Reference 2** shows the lift. **Reference 3** shows contact. Draw the missing swing in the supplied cell. Both boots stay planted. The near hand holds the handle end, the far hand stays below the hammer head. The head has a narrow gap above the block. Leave the other cells untouched.

1. **Lay out the work.** Use a shared canvas, ground guide and a clear cell for each requested pose. Leave room for the widest arc, hair and tool tips. Keep the order, cell rectangles, intended scale and instructions beside the request. If a crowded row keeps shrinking, split it into fewer, larger cells. Give each in-between its actual pair of neighbours.
2. **Disambiguate only where necessary.** On a copy, use confirmed layers or masks to mark confusing limbs with distinct temporary colors. Choose colors absent from the subject and backdrop. Keep a key to the original ramps. Inspect the mask at native resolution and enlarged, including the full sleeve, fingers and gaps around the handle. Stop at uncertain boundaries. A mark that includes the prop can turn it into an extra limb.
3. **Check registration before cutting.** Compare returned cell count, order, dimensions, scale and offset against the layout. For pixel art, compare a known patch or scale strip with the master. Check how many returned pixels represent one authored pixel and where the grid starts. A frame rectangle alone cannot establish this. Correct a known uniform offset once. Rework inconsistent rows instead of stretching the whole sheet. Preserve soft alpha in painted art.
4. **Restore the design.** Remove guides and temporary colors using the saved mapping and original pixels for unchanged areas. Redraw details lost under temporary marks, especially fingers and cuffs. Check for residual marks, extra limbs, duplicate poses, clipped tips and altered grip. Compare stable landmarks across the row. Preserve deliberate travel and airborne height. Use a shared crop for a registered sequence.
5. **Keep or retry selectively.** Preserve good cells at their original resolution. Fix a misplaced row in the layout. Rewrite the instruction for a wrong pose. Use local repair for an isolated defect. If art is still missing, preserve the pose plan and identify the missing drawings.

For work spanning several attempts, keep the source revision, ordered references, tool, raw result, selected cells and reason for any retry together. Record known costs and unresolved requests when using paid tools. Recover an outstanding request before repeating it. On resumption, compare inputs with the current source and revisit only affected decisions. Keep candidate selection, visual review and project acceptance distinct.

## Keep uneven holds

For the [hammer example](../../voxlet-motion/references/drawn-actions.md#worked-timing-for-a-single-hammer-strike), arrange six equal transparent cells in playback order, including both occurrences of Ready. In a fresh work directory with `strike.png`, request a draft.

```sh
voxlet entity query strike.png --request '{"op":"sprite_plan","options":{"grid":[6,1],"frame_ms":50}}' > plan.json
```

Inspect `cells` and `region_options`. The 50 ms value only seeds the proposal. Keep each visible region assigned exactly once. A single drawing per cell is a valid starting point. If a seeded track reports `lost_at`, inspect the break and reassess the assignment. Never infer hidden anatomy from a successful translation. See [planning limits](../../../docs/SPRITE_PLAN.md#interpret-the-evidence).

Copy the reviewed `region_options` into the `options` field of a request with `"op":"regions"`. Set the actual `confirm.entity_id` and license. Keep the source ID and reviewed assignments. Replace only the timing proposal at `options.confirm.clip` with this object for the example.

```json
{
  "action": "hammer",
  "looped": false,
  "edges_ms": [0, 100, 150, 167, 200, 250, 300]
}
```

Save that complete request as `review.json`. Read the candidate with the same original sheet. This example uses `jq` to extract the editable document.

```sh
voxlet entity query strike.png --request review.json > result.json
jq -e '.candidate' result.json > entity.json
```

Check `actions.hammer.beats_ms` against the intended boundaries. For N cells supply N starts from zero and one exclusive end. Times increase strictly and total duration is at least 16 ms. A loop returns to the first drawing at its end. A one-shot can hold the last drawing. A change to the image, grid or grouping invalidates the assignments. Replan from the changed sheet.

Keep the candidate separate from existing projects. Follow [the editable import example](../../../docs/SPRITE_PLAN.md#try-it-with-voxbot) for compilation and [review the action](../../voxlet-visual-qa/SKILL.md#review-drawn-action). A flat sheet carries no automatic mapping onto an existing character's joints.

## Repair one occurrence

Identify the actor, revision, representation, resolved action, time interval and part. Inspect neighbouring poses, other occurrences of that drawing and the corresponding original. Distinguish the **context shown to the painter** from the **area permitted to change**. Use a mask in the source artwork's coordinates. Composite the allowed change onto the original and compare the protected region, including alpha. If a meaningful change needs more space, revisit the selection before writing.

- **Baked pixel layer.** Query visible ownership with `pixel` or `pixel_colors`. Trial `paint_pixel` for a single visible pixel or `recolor_visible` for the selected visible color. Use `shift_layer` for an actual placement error. Retain the project's locks, checks and [acceptance process](../../../docs/AUTHORING.md#repair-acceptance-and-recovery).
- **Live drawing.** Read the layer keys, then resolve the local frame through its `frames` list. For example, `{"op":"source","rep":"front","part":"hand","frame":1}` reads the second local drawing. The action can reference it at many beats. An actor override can preview an existing drawing. Palette edits cannot repaint a live PNG.
- **New live art.** Check `history` for `capabilities.appearance_ops`. If it lists [`edit_drawing`](../../../docs/AUTHORING.md#change-the-source-of-a-held-drawing-or-a-surface-patch), give the action, beat, part, current `expected_tile` and a new `tile`. Use `recolor` for one exact source RGB or `replace` for a new PNG with an explicit origin. The edit preserves the rest drawing, pairs loop endpoints and leaves other uses of the original tile intact. Select each intended beat explicitly. For an older project without the operation, keep the replacement in a separate source copy for review.

For example, if beats 3 through 10 all show the same palm, correcting beat 5 at [720, 910) ms must leave the other seven occurrences intact. Inspect 719, 720, 909 and 910 ms, another use of the palm and the loop seam. Compare other actors sharing the source before accepting. Retain the exact source revision, candidate, reference order, changed area and review result for resuming work.

## Keep hard props consistent across views

For a rigid prop seen from many angles, establish simple geometry or use an authored mesh. Render aligned orthographic guides at a fixed scale. Use the same landmarks and part boundaries when painting the visible faces. Resolve disagreement at shared edges and flag inferred backs or undersides. Rotate the result under fixed light to check that paint and attachments stay on the form. A painted highlight alone establishes no relief. Use existing voxel or mesh tools for the geometry, and an external art tool for any needed texture projection.
