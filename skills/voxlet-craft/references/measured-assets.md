# Construct for the next edit

Start with the existing source when one exists. Name the smallest thing the user wants to change, what it is attached to, who else uses it and what must survive. Review the silhouette at delivery size before spending samples on fine detail. Keep a full view, a detail and one unseen pose or angle for comparison.

## Establish the editable source

- For a sprite, read the named layer, palette, pivots, frames and action keys. A shared swatch can color both clothing and the face. Allocate a fresh key for the affected layer or use a guarded recolor. Preserve transparent cells and unchanged frame references.
- For a complex model, use the supplied artwork, reviewed planes or real mesh. [Inspect the mesh](../../voxlet-usage/references/cli-reference.md#6-voxlet-bake-mesh) before promising later part edits. A static mesh can play with no editable joints. A skinned mesh can exceed the editable influence model. Keep the original and state the returned reason. Changing skin weights, flattening the art or dropping animation needs a separate decision.
- For a saved world, read the current publication with `world_history` at the scene directory. Resolve actor → asset alias → pinned directory, revision and representation. Other actors can share the alias. Work from that revision even if the library directory has a newer head. Preview one actor before proposing shared changes. See [world editing](../../../docs/PARTICLE_WORLDS.md).

## Pick construction boundaries

| Subject | Measure first | Keep independent | Review under motion |
| --- | --- | --- | --- |
| Character | Head width, eye line, jaw, shoulder slope, pelvis, grip and supporting foot | Face and gaze, hair roots and ends, garment panels and held prop. Use approved art for fine organic detail | Turn through profile, blink, pass the hand across the face and inspect the hairline after a trim |
| Building | Site footprint, entrance clearance, floor rise, eave overlap and roof pitch | Ground contact, repeatable storey, sign, roof and cap. Attach an addition in the existing parent's coordinates | Compare the occupied entrance, moving actor path and upper silhouette during growth and settling |
| Plant or animal | Trunk or body axis, branch or wing attachments, rest silhouette and asymmetry | Structural branches, canopy clusters, seasonal materials and attached objects. Keep a seed if sampling | Change one cluster or motion arc. Inspect attachment drift, ground clearance and the return to rest |
| Mechanism | Hinge axis, rest angle, travel limits, contact and tip offset | Housing, moving links, tool and receiving surface | Inspect both stops and the crossing between them. Derive a trace from the moving tip where appropriate |

## Edit a material on one part

For a fresh editable GLB import, read the target part's patches with `source`. The slot number distinguishes identically named materials, and different parts may use the same slot. Check `history` for `capabilities.appearance_ops` before trying [`recolor_patch`](../../../docs/AUTHORING.md#change-the-source-of-a-held-drawing-or-a-surface-patch). Use it for a uniform base color. It also sets explicit point colors, so choose a stroke for small accents or to preserve texture variation elsewhere. Omit `roughness` to leave it unchanged. Check both rendered views and a sibling part before acceptance. A re-export can renumber the slots. Read the new source before carrying an edit across.

## Verify a grip or strike after compilation

When adding a tool to an existing surface, first decide which actions show it. [Use a visibility key](../../../docs/AUTHORING.md#keep-new-props-out-of-existing-actions) in each older action that must stay unchanged. Compare the old shots and the new one after switching actions in both directions.

Put a named anchor on each side of the contact. Replay the saved scene and measure both markers in world coordinates throughout the hold, at impact and between keys. Compare with the tolerance for this work at the intended scale. A script that generated the poses can have smaller errors than the decoded playback. Preserve both measurements. Use `trace` for a tool lifted from a low point and returned to it. Reserve `motion` for swings that cross both sides of the starting projection.

Start with the [wrist query](../../../examples/authoring/inspector/check-wrist.json). Replace both actors, markers, views, times, tolerance and clip. Use `inspection.summary_only` to locate the peak. Read `acceptance.passed` and every unknown count. Omit the flag to inspect individual samples. A missing point cannot certify contact.

## Measure and sample a patch

Use an existing box, plane, cylinder or revolution profile when it describes the part. For an irregular strip or shell with measured sections, [loft.mjs](../scripts/loft.mjs) interpolates between corresponding landmarks and emits a v5 `shape` with named points. It needs Node.js only. The section coordinates are local to the patch. This small roof strip illustrates the file format.

```json
{
  "landmarks": ["left", "crest", "right"],
  "sections": [
    {"id":"front","points":{"left":[-2,0,0],"crest":[0,0,1],"right":[2,0,0]}},
    {"id":"back","points":{"left":[-2,3,0],"crest":[0,3,1],"right":[2,3,0]}}
  ],
  "closed": false, "across": 8, "along": 12, "pointBudget": 192
}
```

From this skill directory, use `node scripts/loft.mjs sections.json > new-shape.json` with a fresh output. Assign the result to the intended patch's `shape` in a working copy. Retain its material, transform and binding. The helper does no scene compilation or acceptance.

- `across` samples each landmark interval. `along` samples each pair of sections. The point count is their product times the number of intervals times the number of section pairs. Keep the spacing similar in both directions. Choose a budget for this patch within the existing scene budget.
- Order sections consistently. `closed:true` joins the last landmark to the first around each section. Leave the first landmark out of the end of the list. End caps are separate patches. Normals follow the cross product of the across and along tangents. Use `flip:true` to reverse all normals. Inspect seams and diagonal coverage at the intended size.
- Point names include both section IDs, both landmark names, the sampling counts and cell coordinates. Moving landmarks preserves names. Changed adjacency or density changes addresses. Review strokes, morph targets, anchors and geometry revisions before replacing any existing geometry.

## Leave a reproducible handoff

Save the generator inputs and the generated baseline beside the working project. For a measured dimension record the parameter name, units, source view and landmark pair. For a chosen value record why and which parts may change. For example, the [Maple crossing edit](../../../examples/styles/README.md#compare-an-edit) derives the new deck from two existing ridges. Its 0.8 taper is a design choice. Its five cap pieces move together. The original actor and camera remain pinned.

On the next request compare the saved generated baseline with the current approved source by part, patch and point ID. Carry forward unrelated edits. If both a regeneration and a manual edit touch the same address, show that conflict before replacing the current value. With missing provenance or changed topology, keep the current work and create a separate candidate. Never infer the original recipe from a playback bundle.

Include source revisions, cast, policies, input rights, tool version, commands, draft status, proof paths and remaining unknowns. Reopen with no conversation context and attempt one narrow follow-up using the saved work when authorized. Keep approval and publication separate from candidate generation.
