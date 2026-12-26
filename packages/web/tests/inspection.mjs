// Run after building @voxlet/protocol and @voxlet/web.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { supportsVoxletExport } from '@voxlet/protocol';
import { inspectTake, inspectView, runtimeCapabilities } from '../dist/inspection.js';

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
