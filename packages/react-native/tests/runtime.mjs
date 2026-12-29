// Run after the protocol and React Native TS builds via node --test packages/react-native/tests/runtime.mjs.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createViewHandle, readCapabilities } from '../dist/runtime.js';

const pose = {
  ok: true, actorId: 'fox', surfaceId: 'face', scope: 'view', viewId: 'portrait',
  cameraVersion: 3, loadGeneration: 1, sampleId: 40, sampledTimeMs: 120.5,
  morphWeights: [{ surfaceId: 'face', target: 'blink', weight: 0.5 }],
};
const take = {
  actorId: 'fox', clip: 'wave', variant: 'wave.right', timeMs: 120.5,
  camera: { target: [0, 0, 2], yaw_rad: 1, pitch_rad: 0, ortho_height_voxels: 20 },
  overrides: { blink: 0, smile: 0.75 },
};

test('independent pose clocks require explicit support from the installed engine', () => {
  assert.equal(readCapabilities('{"poseReadback":true,"actorPoseLayers":true}').actorPoseLayers, true);
  for (const raw of ['{}', '{"actorPoseLayers":true}', '{"poseReadback":true,"actorPoseLayers":"true"}',
    '{"ok":false,"poseReadback":true,"actorPoseLayers":true}']) {
    assert.equal(readCapabilities(raw).actorPoseLayers, false);
  }
});

test('old, malformed and incomplete bridges cannot grant export', async () => {
  const partial = {
    rigDrivers: true, sparseMorph: false, poseReadback: true, viewPoseReadback: true,
    captureTake: true, replayTake: true, rigDriverExport: true, sparseMorphExport: true,
  };
  const rig = readCapabilities(JSON.stringify(partial));
  assert.equal(rig.rigDriverExport, true);
  assert.equal(rig.sparseMorphExport, false);
  const full = { ...partial, sparseMorph: true };
  assert.equal(readCapabilities(JSON.stringify(full)).sparseMorphExport, true);
  for (const raw of [undefined, '{', '{}', JSON.stringify({ ...full, replayTake: 'true' }),
    JSON.stringify({ ...full, ok: false })]) {
    const caps = readCapabilities(raw);
    assert.equal(caps.sparseMorphExport, false);
    assert.equal(caps.rigDriverExport, false);
  }
  const old = createViewHandle({ current: {} }, 'old.vxc', '');
  assert.equal((await old.getRuntimeCapabilities()).poseReadback, false);
  assert.equal((await old.getActorPose('fox')).reason, 'unsupported');
});

test('readback and single-request replay preserve the view, surface and fractional clock', async () => {
  const seen = [];
  const current = {
    async inspectJson(uri, generation, raw) {
      assert.equal(uri, 'demo.vxc');
      assert.equal(generation, 'second');
      const request = JSON.parse(raw);
      seen.push(request);
      return JSON.stringify(request.op === 'actorPoseForView' ? pose : { ok: true, pose, take });
    },
  };
  const ref = createViewHandle({ current }, 'demo.vxc', 'second');
  const view = { ...take.camera, view_id: 'portrait', camera_version: 3 };
  assert.deepEqual(await ref.getActorPoseForView('fox', 'face', view), pose);
  assert.deepEqual((await ref.captureTake('fox', 'face')).take, take);
  assert.deepEqual((await ref.replayTake('fox', take, 'face')).pose, pose);
  assert.equal((await ref.replayTake('another', take, 'face')).reason, 'staleSample');
  assert.deepEqual(seen, [
    { op: 'actorPoseForView', actorId: 'fox', surfaceId: 'face', view },
    { op: 'captureTake', actorId: 'fox', surfaceId: 'face' },
    { op: 'replayTake', actorId: 'fox', surfaceId: 'face', take },
  ]);
});

test('discard results after detach, across actors and surfaces, or from a stale camera', async () => {
  const selection = { current: { inspectJson: async () => JSON.stringify(pose) } };
  const ref = createViewHandle(selection, 'demo.vxc', '1');
  const view = { ...take.camera, view_id: 'portrait', camera_version: 4 };
  assert.equal((await ref.getActorPoseForView('fox', 'face', view)).reason, 'staleSample');
  assert.equal((await ref.getActorPoseForView('fox', 'torso')).reason, 'staleSample');
  assert.equal((await ref.getActorPoseForView('cat', 'face')).reason, 'staleSample');
  const pending = ref.getActorPoseForView('fox', 'face');
  selection.current = null;
  assert.equal((await pending).reason, 'staleSample');
  assert.equal((await ref.getActorPose('fox')).reason, 'noScene');
});

test('control guards are scoped to the mounted renderer and the original request', async () => {
  let finish;
  const selection = { current: {
    inspectJson(uri, key, raw) {
      assert.equal(uri, 'duet.vxc');
      assert.equal(key, 'take');
      assert.equal(JSON.parse(raw).op, 'act');
      return new Promise(resolve => { finish = resolve; });
    },
  } };
  const mounted = createViewHandle(selection, 'duet.vxc', 'take');
  const packets = [{ cmd: 'resetActorTransform', actor_id: 'one' }];
  const pending = mounted.act('a', packets);
  packets[0].actor_id = 'two';
  const reply = JSON.stringify({
    ok: true, cursor: 'b', complete: true, accepted: 1, applied: 1,
    receipts: [{ index: 0, targets: [{ actor_id: 'one', status: 'changed' }] }],
  });
  finish(reply);
  assert.equal((await pending).complete, true);
  const moved = mounted.act('b', packets);
  selection.current = null;
  finish(reply);
  assert.equal((await moved).reason, 'staleSample');
  assert.equal((await mounted.observeActors()).reason, 'noScene');
  selection.current = {};
  assert.equal((await mounted.checkActions('c', [])).reason, 'unsupported');
});

test('mobile effect commands serialize once, reject non-finite input and tolerate older views', async () => {
  const seen = [];
  const selection = { current: {} };
  const handle = createViewHandle(selection, 'actors.vxc', 'g1');
  assert.equal((await handle.sendEffectCommand({ op: 'clear' })).reason, 'unsupported');
  selection.current = {
    async inspectJson(uri, key, raw) {
      assert.equal(uri, 'actors.vxc');
      assert.equal(key, 'g1');
      seen.push(JSON.parse(raw));
      return JSON.stringify({ ok: true });
    },
  };
  assert.deepEqual(await handle.sendEffectCommand({ op: 'clock', timeMs: null }), { ok: true });
  assert.equal((await handle.sendEffectCommand({ op: 'clock', timeMs: Infinity })).reason, 'invalidResponse');
  assert.deepEqual(seen, [{ op: 'effect', command: { op: 'clock', timeMs: null } }]);
  selection.current = { inspectJson: async () => 'null' };
  assert.equal((await handle.sendEffectCommand({ op: 'clear' })).reason, 'invalidResponse');
});

test('an accepted pass must consume the observed version on mobile', async () => {
  const current = { inspectJson: async () => JSON.stringify({
    ok: true, cursor: 'old', accepted: 0, applied: 0, complete: true, receipts: [],
  }) };
  const view = createViewHandle({ current }, 'sample.vxc', 'g2');
  assert.equal((await view.act('old', [])).reason, 'invalidResponse');
});

test('mounted live picks use one normalized point and distinguish transparent pixels from bad samples', async () => {
  const hit = { actorId: 'hero', part: 'ear', frame: 2, local: [1.5, 9] };
  const pick = { ok: true, loadGeneration: 3, frameId: 42, hasLiveLayers: true, hit };
  let reply = JSON.stringify(pick);
  const calls = [];
  const selection = { current: { async inspectJson(uri, key, request) {
    calls.push([uri, key, JSON.parse(request)]);
    return reply;
  } } };
  const caps = readCapabilities('{"poseReadback":true,"liveLayerPicking":true}');
  const handle = createViewHandle(selection, 'hero.vxc', 'r1', caps);
  for (const [x, y] of [[NaN, 0], [0, -1.01], [Infinity, 0], [null, 0]]) {
    assert.equal((await handle.pickLiveLayerAt(x, y)).reason, 'invalidPoint');
  }
  assert.deepEqual(await handle.pickLiveLayerAt(-1, 0.25), pick);
  assert.deepEqual(calls, [['hero.vxc', 'r1', { op: 'pickLiveLayerAt', ndcX: -1, ndcY: 0.25 }]]);
  for (const value of [{ ...pick, hit: null }, { ...pick, hit: null, hasLiveLayers: false },
    { ok: false, reason: 'noFrame' }, { ok: false, reason: 'staleSample' }]) {
    reply = JSON.stringify(value);
    assert.deepEqual(await handle.pickLiveLayerAt(0, 0), value);
  }
  for (const value of [{ ...pick, frameId: -1 }, { ...pick, hit: { ...hit, actorId: '*' } },
    { ...pick, hit: { ...hit, actorId: ' * ' } }, { ...pick, hit: { ...hit, part: '\t*' } },
    { ...pick, hit: { ...hit, local: [NaN, 0] } }, null]) {
    reply = JSON.stringify(value);
    assert.equal((await handle.pickLiveLayerAt(0, 0)).reason, 'invalidResponse');
  }
});

test('unsupported installations and a missing native picker stay distinct from empty scenes', async () => {
  const fallback = createViewHandle({ current: null }, 'same.vxc', '', readCapabilities());
  assert.equal((await fallback.pickLiveLayerAt(0, 0)).reason, 'unavailable');
  for (const reason of ['unsupported', 'unavailable']) {
    const view = { inspectJson: async () => JSON.stringify({ ok: false, reason }) };
    const mounted = createViewHandle({ current: view }, 'same.vxc', '', { liveLayerPicking: true });
    assert.deepEqual(await mounted.pickLiveLayerAt(0, 0), { ok: false, reason: 'unavailable' });
  }
});

test('mobile picks cannot use an older binary or return after a reload or detach', async () => {
  const selection = { current: { inspectJson: () => assert.fail('old binaries cannot inspect a live point') } };
  for (const raw of ['{}', '{"poseReadback":true}', '{"poseReadback":true,"liveLayerPicking":"true"}']) {
    const old = createViewHandle(selection, 'same.vxc', 'a', readCapabilities(raw));
    assert.equal((await old.pickLiveLayerAt(0, 0)).reason, 'unavailable');
  }
  let resolve;
  selection.current = { inspectJson: () => new Promise(done => { resolve = done; }) };
  const mounted = createViewHandle(selection, 'same.vxc', 'a', { liveLayerPicking: true });
  const pending = mounted.pickLiveLayerAt(0, 0);
  selection.current = {};
  resolve('{"ok":true,"loadGeneration":1,"frameId":7,"hasLiveLayers":true,"hit":null}');
  assert.equal((await pending).reason, 'staleSample');
  assert.equal((await mounted.pickLiveLayerAt(0, 0)).reason, 'unavailable');
  selection.current = null;
  assert.equal((await mounted.pickLiveLayerAt(0, 0)).reason, 'noScene');
});
