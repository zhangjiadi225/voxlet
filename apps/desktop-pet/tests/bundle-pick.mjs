import assert from 'node:assert/strict';
import { test } from 'node:test';
import { beginBundleDrag, moveBundleDrag, pointerToNdc, takeBundleDrag } from '../src/bundlePick.ts';

const point = { ndcX: 0, ndcY: 0, aspect: 2 };
const actors = [{ id: 'hero', layerCanvas: [16, 16] }, { id: 'prop', layerCanvas: null }];
const miss = { ok: true, loadGeneration: 2, frameId: 12, hasLiveLayers: true, hit: null };
const hit = { ...miss, hit: { actorId: 'hero', part: 'eye', frame: 1, local: [5, 8] } };

function stage(pick, coarse = null, meta = { actors, loadGeneration: 2 }) {
  return {
    pickLiveLayerAt: () => pick,
    pickActorAt: () => coarse,
    getInspectionMeta: () => meta,
  };
}

test('visible layer captures one pointer and actor without re-querying during drag', () => {
  const player = stage(hit);
  player.pickActorAt = () => assert.fail('unexpected coarse selection');
  const ref = { current: beginBundleDrag(player, point, 1, 100) };
  assert.equal(ref.current.actorId, 'hero');
  player.getInspectionMeta = player.pickLiveLayerAt = () => assert.fail('unexpected second query');

  const next = { ndcX: 0.25, ndcY: -0.5, aspect: 2 };
  assert.equal(moveBundleDrag(ref.current, 2, next, 150), null);
  assert.equal(takeBundleDrag(ref, 2), null);
  assert.deepEqual(moveBundleDrag(ref.current, 1, next, 150), {
    cmd: 'pointerInteract', actor_id: 'hero', dx: 3, dy: -6, impulse: false,
  });
  const released = takeBundleDrag(ref, 1);
  assert.deepEqual([released.actorId, released.velX, released.velY], ['hero', 5, -10]);
  assert.equal(takeBundleDrag(ref, 1), null);
});

test('transparent holes and older modules only allow verified non-layered targets', () => {
  for (const result of [miss, { ok: false, reason: 'unavailable' }]) {
    for (const id of ['hero', 'absent', null]) {
      assert.equal(beginBundleDrag(stage(result, id), point, 1, 100), null);
    }
    assert.equal(beginBundleDrag(stage(result, 'prop', null), point, 1, 100), null);
    assert.equal(beginBundleDrag(stage(result, 'prop'), point, 1, 100).actorId, 'prop');
  }
  const layered = stage(miss, null, { loadGeneration: 2, actors: [actors[0]] });
  layered.pickActorAt = () => assert.fail('no eligible actors');
  assert.equal(beginBundleDrag(layered, point, 1, 100), null);
});

test('a transparent actor in front cannot hide the regular actor behind it from a drag', () => {
  const player = stage(miss);
  player.pickActorAt = (x, y, aspect, options) => {
    assert.deepEqual([x, y, aspect], [0, 0, 2]);
    return options?.excludeLiveLayers ? 'prop' : 'hero';
  };
  const drag = beginBundleDrag(player, point, 1, 100);
  assert.equal(drag.actorId, 'prop');
  assert.equal(moveBundleDrag(drag, 1, point, 120).actor_id, 'prop');
});

test('traditional scenes retain coarse selection and never broadcast an empty hit', () => {
  const traditional = { ...miss, hasLiveLayers: false };
  const pick = id => beginBundleDrag(stage(traditional, id), point, 1, 100);
  assert.equal(pick('prop').actorId, 'prop');
  for (const id of [null, '', '  ', '*']) assert.equal(pick(id), null);
});

test('invalid frames and new bundles cannot target a stale actor', () => {
  for (const reason of ['noFrame', 'noScene', 'invalidPoint', 'staleSample', 'invalidResponse']) {
    const player = stage({ ok: false, reason }, 'prop');
    player.pickActorAt = () => assert.fail('failed samples cannot fall back');
    assert.equal(beginBundleDrag(player, point, 1, 100), null);
  }
  for (const result of [hit, miss, { ...miss, hasLiveLayers: false }]) {
    const stale = stage(result, 'prop', { loadGeneration: 3, actors });
    assert.equal(beginBundleDrag(stale, point, 1, 100), null);
  }

  const ref = { current: beginBundleDrag(stage(hit), point, 1, 100) };
  takeBundleDrag(ref); // Bundle replacement, blur or loss of capture.
  assert.equal(moveBundleDrag(ref.current, 1, point, 150), null);
  assert.equal(takeBundleDrag(ref, 1), null);
});

test('canvas coordinates exclude margins at grab time but allow dragging outside', () => {
  const rect = { left: 20, top: 30, width: 200, height: 100 };
  assert.deepEqual(pointerToNdc(70, 55, rect), { ndcX: -0.5, ndcY: 0.5, aspect: 2 });
  assert.equal(pointerToNdc(10, 10, { ...rect, width: 0 }), null);
  assert.equal(pointerToNdc(NaN, 10, rect), null);
  const outside = pointerToNdc(270, 80, rect);
  assert.equal(beginBundleDrag(stage(hit), outside, 1, 100), null);
  const drag = beginBundleDrag(stage(hit), point, 1, 100);
  assert.equal(moveBundleDrag(drag, 1, outside, 150).dx, 18);
});
