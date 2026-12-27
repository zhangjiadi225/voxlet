import assert from 'node:assert/strict';
import { test } from 'node:test';
import { applyScene, captureScene } from '../src/playback/scene.ts';

const meta = {
  actorId: 'second', bundleId: 'pair', loadGeneration: 2, actors: [{ id: 'first' }, { id: 'second' }],
  camera: { yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 40, target: [0, 0, 0] },
};
const first = {
  actorId: 'first', clipId: null, timeMs: 0, equipment: { hat: null }, palette: [[1, 2]],
  params: { tilt: 0.25 }, layers: {},
};
const capture = (actors, loadGeneration = 2) => captureScene({
  getInspectionMeta: () => meta,
  getActorOverrides: () => ({ loadGeneration, actors }),
}, meta, {});

test('capture refuses a stale, partial or ambiguous cast instead of falling back to a single actor', () => {
  assert.throws(() => captureScene({ getInspectionMeta: () => meta }, meta, {}), /runtime/);
  assert.throws(() => capture([first], 1), /changed/);
  assert.throws(() => capture([first, first]), /actor/);
  assert.throws(() => capture([{ ...first, actorId: 'missing' }]), /actor/);
});

test('non-selected equipment, palette and parameters are sent and confirmed before replay', () => {
  const scene = capture([first]);
  const packets = [];
  let actorId;
  let confirm = true;
  const stage = {
    setInspectActor(id) { actorId = id; },
    getInspectionMeta() {
      if (actorId === meta.actorId) return meta;
      const applied = confirm && packets.length > 0;
      return {
        ...meta, actorId,
        sockets: [{ id: 'hat', explicit: applied, activePartId: applied ? null : 'cap' }],
        materialPalette: { slots: [{ index: 1, used: true }, { index: 2 }], overrides: applied ? first.palette : [] },
        resolvedParams: applied ? [{ id: 'tilt', value: 0.25, source: 'host_override' }] : [],
      };
    },
    sendPackets(batch) { packets.push(...batch); },
  };
  assert.equal(applyScene(stage, scene).actorId, 'second');
  assert.deepEqual(packets.filter(p => p.actor_id), [
    { cmd: 'setAgentParam', actor_id: 'first', name: 'tilt', value: 0.25 },
    { cmd: 'setSocketPart', actor_id: 'first', socket_id: 'hat', part_id: null },
    { cmd: 'setActorPalette', actor_id: 'first', remap: first.palette },
  ]);
  assert.equal(packets.filter(p => p.cmd === 'setCamera').length, 1);
  confirm = false;
  assert.throws(() => applyScene(stage, scene), /equipment/);
  assert.equal(actorId, 'second');
});
