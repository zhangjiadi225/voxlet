---
name: voxlet-style-cel-shaded
description: "Optional Voxlet preset for cel-shaded 3D (赛璐璐三渲二). Preserve graphic light bands, selective ink and readable silhouettes through changes of view. Use only on explicit selection or when the user delegates an undecided look. Do not infer selection from subject keywords, supplied art or an existing scene."
---

# Cel-shaded 3D · 赛璐璐三渲二

Design the light and shadow as shapes that still explain the volume in profile. Keep the user's proportions, palette and viewing range.

## Design the turn

Start at the angle where two important forms nearly touch. Open the gap with pose or geometry. Group hair, fabric folds or casing panels into broad planes. Carry a few interior ink marks on the surface, such as a seam under a collar. Let the outer contour follow whichever surface is nearest as the subject turns.

Try 45% sky blue `#5489BE`, 30% warm ivory `#F5EDDA`, 15% vermilion `#DC523A` and 10% ink navy `#1B283B`. For each major local color, choose a light face and a cooler shadow. Reserve a third value for a deep overlap or a sharp reflection. Give a visor a harder highlight than a sleeve.

## Choose what controls the shading

- **Drawn views or a fixed shot.** Paint the shadow boundary into the [pose drawings](../voxlet-craft/references/drawing-sheets.md#prepare-art-for-a-performance). Redraw the boundary where the form turns or a cast shadow crosses a joint. Keep ink and fills on the same registration.
- **Free rotation.** Start with a textured mesh. For a skinned surface, [bake the mesh](../voxlet-usage/references/cli-reference.md#6-voxlet-bake-mesh) with `--representation surfel`. Compare the same view with and without `--surfel-outline` if an outer line helps. Keep material divisions and durable markings in the source art. Voxlet's soft anime lighting can smooth a transition. The outline option controls the contour and does not create hard shadow bands. Painted shadows stay fixed to the surface, so check any required relighting separately.

## Check the moving drawing

Follow one plane break, one narrow gap and one asymmetric marking through a front, oblique and side view. At a turn, the near edge can replace the far edge without doubling it. If an ink line swallows a finger or strap, inspect the unoutlined version at delivery size. If the shadow flickers, compare adjacent poses under fixed light before changing the palette. Check an angle between the designed views before claiming a freely rotating result.

[Authoring and release checks](../voxlet-craft/SKILL.md#standard-production-loop)
