# Block a rigid pose

Use [pose.mjs](../scripts/pose.mjs) for a surface rig when designing a key pose or aligning an attachment. It has no dependencies or native calls. Start from the active source returned by [inspect](../../voxlet-craft/references/revise.md#inspect-a-surface-rig). Import relative to your own script. This example assumes a workspace with sibling `delivery/` and `skills/` folders and a script under `delivery/scripts/`.

```js
import { anchor, axis, distance, local, point, world } from '../../skills/voxlet-motion/scripts/pose.mjs';

// doc is the saved source. This example uses the rest pose except for one hinge.
const keys = { 'forearm.r': { deg: -25 } };
const hand = world(doc, 'solid', 'hand.r', keys);
const grip = anchor(doc, 'solid', 'hand.r', 'grip', keys);
const tool = world(doc, 'solid', 'wrench', keys);
const desiredGripInTool = local(tool, grip);
const currentGrip = point(tool, doc.representations.solid.nodes.wrench.anchors.grip);
const gap = distance(grip, currentGrip);

// For a stationary unit-scale actor, supply its placement as the final argument.
const base = { p: [12, 0, 0], q: axis([0, 0, 1], 30) };
const sceneGrip = anchor(doc, 'solid', 'hand.r', 'grip', keys, base);
```

- `chain(doc, part)` returns root through part. `world(doc, rep, part, keys, base)` composes each local translation plus rest offset and rotation in that order along the chain. `anchor` takes the anchor name after the part. The default base `id` gives model coordinates. Keep both points in the same space.
- A pose is `{p, q}` with an XYZ position and XYZW quaternion. `point` maps a local point out, `local` maps it back. `compose(parent, child)` combines poses. For rotations use `axis(vector, degrees)`, `product(parentQ, localQ)`, `inv(q)`, `rot(q, vector)` and identity `I`. Vector helpers include `add`, `sub`, `mul(vector, scalar)`, `dot`, `cross`, `norm`, `unit` and `distance`.
- Supply one exact local key per moving ancestor, using `deg` or `rotation_quat` with optional `translation` and unit `scale`. Omitted joints are at rest. Keys at the same array index can have different times. Use native playback for interpolation, non-unit scales, motion links, drivers, deformations and final limit checks. Confirm actual contact and separation with [saved motion checks](../../voxlet-craft/references/revise.md#check-a-saved-action).
