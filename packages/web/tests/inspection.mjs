// Run after building @voxlet/protocol and @voxlet/web.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { supportsVoxletExport } from '@voxlet/protocol';
import { actorJoints, liveLayerHitRegions, getLiveLayers, inspectTake, inspectView, pickActorAt, pickLiveLayerAt, runtimeCapabilities, setLayerOverride } from '../dist/inspection.js';

test('joint reads never fall through to point inspection on an invalidated frame', () => {
  const frame = { actorId: 'arm', loadGeneration: 1, sampleId: 3, bones: [{ id: 'tip', world: [1,2,3] }] };
  let scans = 0;
  const legacy = { getActorPoseJson: () => { scans++; return JSON.stringify(frame); } };
  const current = { ...legacy, getActorJointsJson: () => JSON.stringify(frame) };
  assert.deepEqual(actorJoints(current, 'arm'), frame);
  assert.equal(actorJoints(current, 'leg'), null);
  current.getActorJointsJson = () => undefined;
  assert.equal(actorJoints(current, 'arm'), null);
  assert.equal(scans, 0);
  assert.deepEqual(actorJoints(legacy, 'arm'), frame);
  assert.equal(scans, 1);
});

test('coarse picks skip live candidates before depth selection and verify legacy results', () => {
  const options = { excludeLiveLayers: true };
  const legacy = {
    pickActorAt: () => 'front',
    getInspectionMetaJson: () => JSON.stringify({
      actors: [{ id: 'front', layerCanvas: [16, 16] }, { id: 'card', layerCanvas: null }],
    }),
  };
  const current = {
    ...legacy,
    pickNonLayeredActorAt(...args) {
      assert.deepEqual(args, [-0.5, 1, 2]);
      return 'card';
    },
  };
  const pick = engine => pickActorAt(engine, -0.5, 1, 2, options);
  assert.equal(pickActorAt(current, -0.5, 1, 2), 'front');
  assert.equal(pick(current), 'card');
  assert.equal(pick(legacy), null);
  legacy.pickActorAt = () => 'card';
  assert.equal(pick(legacy), 'card');
  assert.equal(pick({ ...legacy, pickNonLayeredActorAt: () => undefined }), null);
  assert.equal(pick({ ...legacy, getInspectionMetaJson: undefined }), null);
  assert.equal(pickActorAt({ pickActorAt: () => 'card' }, 0, 0, 1), 'card');
});

test('live picks distinguish visible parts, transparent pixels and unavailable samples', () => {
  const hit = { actorId: 'left', part: 'hat', frame: 0, local: [11.75, 24] };
  const picked = { ok: true, loadGeneration: 2, frameId: 37, hasLiveLayers: true, hit };
  const call = value => pickLiveLayerAt({
    pickLiveLayerAtJson(x, y) {
      assert.deepEqual([x, y], [-0.5, 1]);
      return JSON.stringify(value);
    },
  }, -0.5, 1);
  const particle = { rigId: 'hero', part: 'hat', frame: 0, id: 12 };
  for (const response of [picked, { ...picked, hit: { ...hit, particle } }, { ...picked, hit: null }, { ...picked, hit: null, hasLiveLayers: false },
    { ok: false, reason: 'staleSample' }, { ok: false, reason: 'noFrame' }]) {
    assert.deepEqual(call(response), response);
  }
  for (const invalid of [{ ...picked, frameId: -1 },
    { ...picked, hit: { ...hit, particle: { ...particle, part: 'arm' } } },
    { ...picked, hit: { ...hit, particle: { ...particle, id: -1 } } }, { ...picked, hasLiveLayers: false },
    { ...picked, hit: { ...hit, actorId: '*' } }, { ...picked, hit: { ...hit, local: [NaN, 0] } }]) {
    assert.equal(call(invalid).reason, 'invalidResponse');
  }
  assert.equal(pickLiveLayerAt(null, 0, 0).reason, 'noScene');
  assert.equal(pickLiveLayerAt({}, 0, 0).reason, 'unavailable');
  const engine = { pickLiveLayerAtJson: () => '{' };
  for (const y of [NaN, Infinity, null, '0']) {
    assert.equal(pickLiveLayerAt(engine, 0, y).reason, 'invalidPoint');
  }
  assert.equal(pickLiveLayerAt(engine, 1.1, 0).reason, 'invalidPoint');
  assert.equal(pickLiveLayerAt(engine, 0, 0).reason, 'invalidResponse');
});

test('timed subtrees and layer picks require independent playback support', () => {
  const legacy = { getRuntimeCapabilitiesJson: () => '{}' };
  assert.equal(runtimeCapabilities(legacy, null).actorPoseLayers, false);
  assert.equal(runtimeCapabilities(legacy, null).liveLayerPicking, false);
  const current = { getRuntimeCapabilitiesJson: () => '{"actorPoseLayers":true}', pickLiveLayerAtJson() {} };
  assert.equal(runtimeCapabilities(current, null).actorPoseLayers, true);
  assert.equal(runtimeCapabilities(current, null).liveLayerPicking, true);
});

test('live edits preserve explicit pins and never queue across scene boundaries', () => {
  const writes = [];
  const layers = [{ part: 'back' }, { part: 'front' }];
  const engine = {
    getLiveLayersJson: actor => JSON.stringify(actor === 'hero' ? layers : []),
    setLayerOverrideJson: (actor, part, json) => writes.push([actor, part, JSON.parse(json)]),
  };
  for (const unavailable of [null, {}]) {
    assert.deepEqual(getLiveLayers(unavailable, 'hero'), []);
    assert.throws(() => setLayerOverride(unavailable, 'hero', 'front', {}), /unavailable/);
  }
  assert.deepEqual(getLiveLayers(engine, 'hero'), layers);
  assert.deepEqual(getLiveLayers(engine, 'other'), []);
  assert.throws(() => setLayerOverride(engine, 'hero', 'front', { frame: NaN }), /finite/);
  setLayerOverride(engine, 'hero', 'front', { dx: -7, frame: 0, hidden: false });
  setLayerOverride(engine, 'hero', 'front', { dx: -7, frame: undefined, hidden: undefined });
  setLayerOverride(engine, 'hero', '*', null);
  assert.deepEqual(writes, [
    ['hero', 'front', { dx: -7, frame: 0, hidden: false }],
    ['hero', 'front', { dx: -7 }],
    ['hero', '*', null],
  ]);
});

test('export requires both a compiler and a complete destination bridge', () => {
  const caps = {
    rigDrivers: true, sparseMorph: true, poseReadback: true, viewPoseReadback: true,
    replayTake: true, captureTake: true, rigDriverExport: true, sparseMorphExport: true,
  };
  const engine = {
    getRuntimeCapabilitiesJson: () => JSON.stringify(caps),
    getActorPoseJson() {},
    inspectJson() {},
  };
  const compiler = { authorEntity() {} };
  assert.equal(supportsVoxletExport(runtimeCapabilities(engine, compiler), 'sparseMorph'), true);
  assert.equal(supportsVoxletExport(runtimeCapabilities(engine, {}), 'rigDrivers'), false);
  assert.equal(supportsVoxletExport(runtimeCapabilities({ ...engine, inspectJson: undefined }, compiler), 'sparseMorph'), false);
  for (const missing of Object.keys(caps)) {
    const target = { ...caps, [missing]: undefined };
    assert.equal(supportsVoxletExport(target, 'sparseMorph'), false, missing);
    assert.equal(supportsVoxletExport(target, 'rigDrivers'), missing.startsWith('sparse'), missing);
  }
});

test('main camera reads cannot silently fall back to a supplied view or another pose', () => {
  const take = {
    actorId: 'hero', timeMs: 1100.25, clip: 'turn', variant: 'side',
    camera: { target: [1, 0, 2], yaw_rad: 1, pitch_rad: 0.3, ortho_height_voxels: 40 },
    overrides: { blink: 0 },
  };
  const pose = {
    ok: true, actorId: 'hero', surfaceId: 'face', scope: 'view', viewId: 'main',
    requestedTimeMs: 1100.25, sampledTimeMs: 899.75, requestedClipId: 'turn', resolvedClipId: 'side',
  };
  const expected = { ok: true, take, pose };
  const requests = [];
  const engine = { inspectJson(raw) {
    const req = JSON.parse(raw);
    requests.push(req);
    return JSON.stringify(req.op === 'actorPoseForView' ? pose : expected);
  } };
  assert.deepEqual(inspectView(engine, 'hero', 'face'), pose);
  assert.equal(Object.hasOwn(requests[0], 'view'), false);
  assert.deepEqual(inspectTake(engine, 'hero', 'face'), expected);
  assert.deepEqual(inspectTake(engine, 'hero', 'face', take), expected);
  assert.deepEqual(requests[2], { op: 'replayTake', actorId: 'hero', surfaceId: 'face', take });
  assert.equal(inspectTake(engine, 'other', 'face').reason, 'staleSample');
  assert.equal(inspectTake(engine, 'hero', 'hat').reason, 'staleSample');
  assert.equal(inspectTake(engine, 'hero', 'face', { ...take, timeMs: 1 }).reason, 'staleSample');
  assert.equal(inspectTake(engine, 'hero', 'face', { ...take, variant: 'front' }).reason, 'staleSample');
  assert.equal(inspectTake(null, 'hero', 'face').reason, 'noScene');
  const legacy = { getActorPoseForViewJson: () => JSON.stringify(pose) };
  assert.equal(inspectView(legacy, 'hero', 'face').reason, 'unsupported');
  assert.equal(inspectTake(legacy, 'hero', 'face').reason, 'unsupported');
});

test('cursor spans reject malformed regions without broadening the hit area', () => {
  const expected = { ok: true, loadGeneration: 9, frameId: 2, hasLiveLayers: true, regions: [[0, 0.1, 1, 0.7]] };
  const ask = result => liveLayerHitRegions({
    inspectJson(payload) {
      assert.deepEqual(JSON.parse(payload), { op: 'liveLayerHitRegions', ndcX: -1, ndcY: 0.5 });
      return JSON.stringify(result);
    },
  }, -1, 0.5);
  assert.deepEqual(ask(expected), expected);
  for (const regions of [null, [null], [[0, 0, 1]], [[0, -0.01, 1, 1]], [[0, 0.5, 0.2, 0.5]]]) {
    assert.equal(ask({ ...expected, regions }).reason, 'invalidResponse');
  }
  assert.equal(ask({ ...expected, hasLiveLayers: false }).reason, 'invalidResponse');
  assert.equal(ask({ ok: false, reason: 'staleSample' }).reason, 'staleSample');
});
