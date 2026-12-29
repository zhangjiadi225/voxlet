import assert from 'node:assert/strict';
import { test } from 'node:test';
import { bundleHitSample, bundleRoster, trackBundleRegions } from '../src/bundleRegions.ts';
import { beginBundleDrag, takeBundleDrag } from '../src/bundlePick.ts';

const base = { epoch: 7, revision: 0, loadGeneration: 2, frameId: 4, regions: [[0, 0, 1, 1]] };
const toolbar = { left: 100, top: 360, width: 200, height: 40 };
const canvas = { left: 50, top: 0, width: 300, height: 200 };
const controls = [0.25, 0.9, 0.75, 1];
const hit = {
  ok: true, loadGeneration: 2, frameId: 5, hasLiveLayers: true,
  regions: [[0, 0, 0.25, 0.5], [0.5, 0, 1, 1]],
};

test('native cursor, canvas and toolbar use the same normalized window, preserving transparent gaps', () => {
  const measure = (response, cursor = [0.5, 0.25], layered = true) => bundleHitSample(base, {
    liveLayerHitRegions(x, y) {
      assert.deepEqual([x, y], [0, 0]);
      return response;
    },
  }, layered, cursor, 400, 400, canvas, toolbar);
  assert.deepEqual(measure(hit), {
    ...base, frameId: 5, regions: [controls, [0.125, 0, 0.3125, 0.25], [0.5, 0, 0.875, 0.5]],
  });
  for (const response of [{ ...hit, loadGeneration: 1 }, { ...hit, frameId: 3 }, { ok: false, reason: 'noFrame' }]) {
    assert.deepEqual(measure(response), { ...base, regions: [controls] });
  }
  assert.deepEqual(measure({ ...hit, regions: [] }).regions, [controls]);
  assert.deepEqual(measure(hit, null).regions, [controls]);
  assert.deepEqual(measure(hit, [0, 0]).regions, [controls]);
  assert.equal(measure(hit, null, false).regions.length, 2);
  assert.deepEqual(bundleHitSample(base, null, true, null, 0, 0).regions, []);
});

test('mixed scenes add one physical cursor pixel only for a confirmed non-layered actor', () => {
  const roster = bundleRoster({
    loadGeneration: 2,
    actors: [{ id: 'prop' }, { id: 'hero', layerCanvas: [16, 16] }],
  });
  assert.deepEqual(roster, { generation: 2, layered: true, coarse: ['prop'] });
  const measure = (id, reply = hit, cursor = [0.4, 0.25]) => bundleHitSample(base, {
    liveLayerHitRegions: () => reply,
    pickActorAt(x, y, aspect, options) {
      assert.equal(reply, hit);
      assert.deepEqual([x, y, aspect], [110 / 300 * 2 - 1, 0, 1.5]);
      assert.equal(options?.excludeLiveLayers, true);
      return id;
    },
  }, roster.layered, cursor, 400, 400, canvas, toolbar, roster.coarse, 2);
  const exact = [controls, [0.125, 0, 0.3125, 0.25], [0.5, 0, 0.875, 0.5]];
  const delta = 0.5 / 800;
  assert.deepEqual(measure('prop').regions, [...exact, [0.4 - delta, 0.25 - delta, 0.4 + delta, 0.25 + delta]]);
  for (const id of ['hero', 'missing', null]) assert.deepEqual(measure(id).regions, exact);
  assert.deepEqual(measure('prop', hit, [0.5, 0.25]).regions, exact);
  assert.deepEqual(measure('prop', { ...hit, frameId: 3 }).regions, [controls]);
  assert.deepEqual(measure('prop', { ok: false, reason: 'noFrame' }).regions, [controls]);
  const failed = bundleRoster(null);
  assert.deepEqual(failed, { generation: 0, layered: false, coarse: [] });
  assert.deepEqual(bundleHitSample(base, null, failed.layered, null, 400, 400, canvas, toolbar).regions,
    [controls, [0.18, 0.14, 0.82, 0.88]]);
});

function bridge(overrides = {}) {
  const samples = [];
  const ended = [];
  const drags = [];
  const api = {
    begin: async () => 7,
    end: async epoch => { ended.push(epoch); },
    cursor: async () => [[7, 0], [0.2, 0.2]],
    submit: async sample => { samples.push(sample); return sample.revision; },
    drag: async (held, token) => { drags.push({ held, ...token }); return true; },
    ...overrides,
  };
  return { api, samples, ended, drags };
}

test('a burst while busy triggers one follow-up read, and input after unmount cannot publish', async () => {
  let reads = 0;
  const first = Promise.withResolvers(), pending = Promise.withResolvers();
  const { api, samples, ended } = bridge({
    cursor: () => [first.promise, [[7, 0], [0.2, 0.2]], pending.promise][reads++],
  });
  const tracker = trackBundleRegions(api, 2, true, last => ({ ...last, frameId: last.frameId + 1 }), () => {});
  const initial = tracker.refresh();
  await Promise.resolve();
  await tracker.refresh();
  await tracker.refresh();
  assert.equal(reads, 1);
  first.resolve([[7, 0], [0.2, 0.2]]);
  await initial;
  assert.deepEqual(samples, [1, 2].map(frameId => ({ ...base, frameId, regions: [] })));
  const late = tracker.refresh();
  tracker.stop();
  tracker.stop();
  pending.resolve([[7, 0], [0.1, 0.3]]);
  await late;
  await tracker.refresh();
  assert.equal(samples.length, 2);
  assert.equal(reads, 3);
  assert.deepEqual(ended, [7]);
});

test('an unmounted player releases a pending begin without publishing or dragging', async () => {
  const begin = Promise.withResolvers();
  const { api, samples, ended } = bridge({ begin: () => begin.promise });
  const tracker = trackBundleRegions(api, 2, false, value => value, () => {});
  const initial = tracker.refresh();
  tracker.stop();
  begin.resolve(9);
  await initial;
  assert.deepEqual(ended, [9]);
  assert.deepEqual(samples, []);
  assert.equal(await tracker.drag(true), false);
});

test('the final non-layered resize is submitted even while the first layout awaits native approval', async () => {
  let width = 400;
  const first = Promise.withResolvers();
  const { api, samples } = bridge({
    submit: async sample => { samples.push(sample); return samples.length === 1 ? first.promise : 0; },
    cursor: () => assert.fail('static targets do not poll'),
  });
  const tracker = trackBundleRegions(api, 2, false,
    last => bundleHitSample(last, null, false, null, width, 400, canvas, toolbar), () => {});
  const initial = tracker.refresh();
  await Promise.resolve();
  width = 600;
  await tracker.refresh();
  width = 800;
  await tracker.refresh();
  first.resolve(0);
  await initial;
  await tracker.refresh();
  assert.deepEqual(samples.map(s => s.regions[0]), [controls, [0.125, 0.9, 0.375, 1]]);
});

test('a scale or tray reset resubmits unchanged controls and cancels each old drag only once', async () => {
  let cancels = 0;
  const { api, samples, drags } = bridge();
  const tracker = trackBundleRegions(api, 2, false, value => value, () => cancels++);
  await tracker.refresh();
  assert.equal(await tracker.drag(true, 1), false);
  assert.equal(await tracker.drag(true, 2), true);
  assert.equal(await tracker.drag(false, 2), true);
  assert.equal(tracker.resync([8, 1]), false);
  assert.equal(tracker.resync([7, 1]), true);
  assert.equal(tracker.resync([7, 1]), false);
  assert.equal(await tracker.drag(true), false);
  await tracker.refresh();
  assert.equal(await tracker.drag(true), true);
  assert.deepEqual(samples.map(s => s.revision), [0, 1]);
  assert.deepEqual(drags.map(d => [d.held, d.epoch, d.revision, d.loadGeneration, d.seq]),
    [[true, 7, 0, 2, 1], [false, 7, 0, 2, 2], [true, 7, 1, 2, 3]]);
  assert.equal(cancels, 1);
});

test('native reset during submit wins over a late reply even without a DOM resize', async () => {
  let cancels = 0;
  const { api, samples } = bridge({
    submit: async sample => { samples.push(sample); return 2; },
  });
  const tracker = trackBundleRegions(api, 2, false, value => value, () => cancels++);
  await tracker.refresh();
  assert.deepEqual(samples.map(s => s.revision), [0, 2]);
  assert.equal(cancels, 1);
});

test('a reset observed during submission cannot be overwritten by the earlier acknowledgement', async () => {
  const first = Promise.withResolvers();
  const { api, samples } = bridge({
    submit: async sample => {
      samples.push(sample);
      return samples.length === 1 ? first.promise : sample.revision;
    },
  });
  const tracker = trackBundleRegions(api, 2, false, value => value, () => {});
  const initial = tracker.refresh();
  await Promise.resolve();
  assert.equal(tracker.resync([7, 1]), true);
  await tracker.refresh();
  first.resolve(0);
  await initial;
  assert.deepEqual(samples.map(s => s.revision), [0, 1]);
});

test('lost release and cleanup replies retry with the same sequence and epoch', async () => {
  const { api, drags, ended } = bridge({
    drag: async (held, token) => {
      drags.push({ held, ...token });
      if (drags.length === 2) throw Error('lost release');
      return true;
    },
    end: async epoch => {
      ended.push(epoch);
      if (ended.length === 1) throw Error('lost cleanup');
    },
  });
  const tracker = trackBundleRegions(api, 2, false, value => value, () => {});
  await tracker.refresh();
  assert.equal(await tracker.drag(true), true);
  assert.equal(await tracker.drag(false), true);
  assert.equal(drags.length, 3);
  assert.deepEqual(drags[1], drags[2]);
  tracker.stop();
  await Promise.resolve();
  assert.deepEqual(ended, [7, 7]);
});

test('a cursor read heals a missed native event, and a late release cannot send an impulse', async () => {
  const release = Promise.withResolvers();
  let revision = 0;
  const { api, samples } = bridge({
    cursor: async () => [[7, revision], [0.2, 0.2]],
    drag: async held => held || release.promise,
  });
  const tracker = trackBundleRegions(api, 2, true, value => value, () => {});
  await tracker.refresh();
  await tracker.drag(true);
  const late = tracker.drag(false);
  revision++;
  await tracker.refresh();
  release.resolve(true);
  assert.equal(await late, false);
  assert.deepEqual(samples.map(s => s.revision), [0, 1]);
});

test('one confirmed grab releases only in the original scene, cancellation never re-picks', () => {
  const stage = {
    pickLiveLayerAt: () => ({ ...hit, hit: { actorId: 'hero', part: 'hat', frame: 0, local: [1, 2] } }),
    getInspectionMeta: () => ({ loadGeneration: 2, actors: [{ id: 'hero', layerCanvas: [8, 8] }] }),
  };
  for (const [phase, generation, expected] of [['release', 2, 'release'], ['release', 3, 'cancel'], ['cancel', 2, 'cancel']]) {
    const ref = { current: beginBundleDrag(stage, { ndcX: 0, ndcY: 0, aspect: 1 }, 3, 100) };
    const gesture = ref.current.grab;
    assert.equal(gesture.phase, 'grab');
    const result = takeBundleDrag(ref, 3, phase, generation);
    assert.deepEqual(result.gesture, { ...gesture, phase: expected });
    assert.equal(result.outcome, expected);
    assert.equal(takeBundleDrag(ref, 3, 'release', 2), null);
  }
});
