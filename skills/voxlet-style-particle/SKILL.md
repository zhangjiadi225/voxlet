---
name: voxlet-style-particle
description: "Optional Voxlet preset for particle art (粒子艺术). Build a moving form from density, spacing and negative space. Use only on explicit preset selection or when the user delegates an undecided look. Do not infer selection from subject keywords, supplied art or an existing scene."
---

# Particle art · 粒子艺术

Build a moving form from density, spacing and negative space. Keep any user constraints. If the work already has a direction, follow it unless the user asks for a change.

## Shape and light

Sketch the filled form and its empty channels first. Vary point density, radius or luminance deliberately so the form survives at thumbnail size. Reserve enough space between samples for movement to remain visible.

## Movement

For a gathering or transformation, decide where each persistent point starts, travels and settles. Offset adjacent groups in time so motion propagates. Let isolated accents carry speed. For a response to input, specify how the form returns to rest when input stops.

## Production and review

Use named oriented points with poses or morph targets for recoverable shapes. Use emitters for expendable trails. A recorded loop cannot stand in for a live input binding. Inspect the densest and sparsest instants and the loop seam for holes, clipping and abrupt resets.

## Check the transition

Trace point identity between forms and preserve negative space at intermediate weights. Inspect the outermost points including their radii. For input-driven work, check rest, a sustained input, rapid changes and release. Keep a way to return control to the underlying animation.

In [Tidal pulse](../../examples/styles/particle/preview.png), the [same named points](../../examples/styles/particle/entity.json) describe a ring, a wave and wings. Try overriding `pulse` on actor `subject` with 0, 0.5 and 1, then clear the override. A host can supply that value from a control. The study contains no microphone or audio analysis.

[Original study](../../examples/styles/particle/) · [Authoring and release checks](../voxlet-craft/SKILL.md#standard-production-loop)
