import assert from 'node:assert/strict';
import { test } from 'node:test';
import { beginLayerPickGesture, finishLayerPick, withinClick } from '../src/features/viewport/layerPick.ts';

const meta = {
  actorId: 'hero', loadGeneration: 3,
  actors: [{ id: 'hero', layerCanvas: [128, 128] }, { id: 'friend', layerCanvas: [64, 64] }],
};
const pointer = { pointerId: 7, clientX: 110, clientY: 42, isPrimary: true, button: 0 };
const rect = { left: 10, top: 17, width: 400, height: 100 };
const sample = {
  ok: true, loadGeneration: 3, frameId: 12, hasLiveLayers: true,
  hit: { actorId: 'hero', part: 'eye', frame: 1, local: [12, 15] },
};

test('only a primary click with a known scene can select a layer', () => {
  for (const change of [{ button: 2 }, { isPrimary: false }, { shiftKey: true }, { metaKey: true },
    { altKey: true }, { ctrlKey: true }]) {
    assert.equal(beginLayerPickGesture({ ...pointer, ...change }, meta), null);
  }
  assert.equal(beginLayerPickGesture(pointer, { ...meta, loadGeneration: undefined }), null);
  const start = beginLayerPickGesture(pointer, meta);
  assert.ok(withinClick(start, { ...pointer, clientY: 45 }));
  assert.equal(withinClick(start, { ...pointer, clientY: 47 }), false);
  assert.equal(withinClick(start, { ...pointer, pointerId: 8 }), false);
});

function select({ result = sample, source = meta, actor, point = pointer, bounds = rect } = {}) {
  const calls = [];
  finishLayerPick(beginLayerPickGesture(pointer, meta), point, bounds, {
    pickLiveLayerAt(x, y) { calls.push([x, y]); return result; },
  }, {
    meta: source,
    onSelectActor(id) { calls.push(id); return actor; },
    onSelectPart(hit) { calls.push(hit); },
  });
  return calls;
}

test('the submitted hit uses canvas bounds without refreshing the current actor or reading pending edits', () => {
  assert.deepEqual(select(), [[-0.5, 0.5], { source: meta, part: 'eye' }]);
  for (const bounds of [{ ...rect, width: 0 }, { ...rect, height: -1 }, { ...rect, left: 200 },
    { ...rect, width: NaN }]) {
    assert.deepEqual(select({ bounds }), []);
  }
  for (const change of [{ pointerId: 0 }, { button: 1 }, { clientX: 140 }]) {
    assert.deepEqual(select({ point: { ...pointer, ...change } }), []);
  }
  // A reloaded scene can have the same IDs and generation on a fresh engine.
  assert.deepEqual(select({ source: { ...meta } }), []);
});

test('miss, stale draw and unavailable frame leave the current selection untouched', () => {
  for (const result of [{ ...sample, hit: null }, { ...sample, loadGeneration: 4 },
    { ...sample, hit: { ...sample.hit, actorId: 'missing' } },
    { ok: false, reason: 'staleSample' }, { ok: false, reason: 'noFrame' }]) {
    assert.deepEqual(select({ result }), [[-0.5, 0.5]]);
  }
});

test('switching actors binds the part only to a confirmed inspection of the same scene', () => {
  const actor = { ...meta, actorId: 'friend' };
  const result = { ...sample, hit: { ...sample.hit, actorId: 'friend' } };
  assert.deepEqual(select({ result, actor }), [[-0.5, 0.5], 'friend', { source: actor, part: 'eye' }]);
  for (const stale of [undefined, meta, { ...actor, loadGeneration: 4 }]) {
    assert.deepEqual(select({ result, actor: stale }), [[-0.5, 0.5], 'friend']);
  }
});
