import assert from 'node:assert/strict';
import { test } from 'node:test';
import { anchor, axis, chain, compose, distance, inv, local, point, product, rot, world }
  from '../../skills/voxlet-motion/scripts/pose.mjs';

function rig() {
  const parts = { arm: { limits_deg: [-90, 90] }, hand: { parent: 'arm' } };
  const nodes = {
    arm: { offset: [1, 0, 0], axis: [0, 0, 2] },
    hand: { offset: [2, 0, 0], anchors: { grip: [0, 1, 0] } },
  };
  return { parts, representations: { solid: { kind: 'surface', nodes } } };
}

function near(a, b) {
  assert.ok(distance(a, b) < 1e-10, JSON.stringify({ a, b }));
}

test('parent and child rotations compose in order and invert point coordinates', () => {
  const parent = { p: [1, 2, 3], q: axis([0, 0, 1], 90) };
  const child = { p: [3, 0, 0], q: axis([1, 0, 0], 90) };
  const v = [0, 1, 0];
  near(rot(product(parent.q, child.q), v), [0, 0, 1]);
  near(rot(inv(child.q), rot(child.q, v)), v);
  const pose = compose(parent, child);
  near(point(pose, v), [1, 5, 4]);
  near(local(pose, point(parent, point(child, v))), v);
});

test('exact joint keys compose rest offsets, anchor positions and an optional placement', () => {
  const doc = rig();
  const keys = { arm: { deg: 90 }, hand: { translation: [0, 1, 0], rotation_quat: axis([1, 0, 0], 90) } };
  assert.deepEqual(chain(doc, 'hand'), ['arm', 'hand']);
  near(anchor(doc, 'solid', 'hand', 'grip'), [3, 1, 0]);
  near(world(doc, 'solid', 'hand', keys).p, [0, 2, 0]);
  near(anchor(doc, 'solid', 'hand', 'grip', keys), [0, 2, 1]);
  const base = { p: [10, 0, 0], q: axis([0, 0, 1], 90) };
  near(anchor(doc, 'solid', 'hand', 'grip', keys, base), [8, 0, 1]);
});

test('a missing anchor, invalid axis, non-rigid key, full track or cyclic hierarchy cannot silently become rest', () => {
  const doc = rig();
  assert.throws(() => anchor(doc, 'solid', 'hand', 'tip'), /anchor/);
  assert.throws(() => axis([0, 0, 0], 45), /direction/);
  for (const arm of [{ deg: 91 }, { scale: [1, 2, 1] }, { keys: [] }, { rotation_quat: [0, 0, 0, 0] }])
    assert.throws(() => world(doc, 'solid', 'hand', { arm }));
  doc.parts.arm.parent = 'hand';
  assert.throws(() => chain(doc, 'hand'), /cyclic/);
});
