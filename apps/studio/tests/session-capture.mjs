import assert from 'node:assert/strict';
import { test } from 'node:test';
import { validateVoxletSession, voxletSessionSourceId } from '@voxlet/web/runtime';
import { createSessionCapture } from '../src/features/projects/session/capture.ts';

const source = new Uint8Array([86, 88, 67, 49, 6, 0]);
const actors = ['left', 'right'].map(id => ({
  id, position: [0, 0, 0], yaw: 0, scale: 1, clockMs: 0, state: 'idle',
  requestedClip: 'idle', controllable: true, spawned: false,
}));
const hit = (actorId, part, frame = 0) => ({ actorId, part, frame, local: [1, 2] });

function studio(t) {
  const controller = new AbortController();
  const previous = globalThis.document;
  const canvas = { removed: 0, remove() { this.removed++; } };
  globalThis.document = { createElement: () => canvas };
  const layers = new Map(actors.map(({ id }) => [id, [
    { part: 'eye', frames: 2, frame: 0 },
    { part: 'ear', frames: 1, frame: 0 },
    { part: 'hair', frames: 1, frame: 0 },
  ]]));
  let timeMs = 0;
  let revision = 0;
  let frameId = 0;
  const cursor = () => 'capture-' + revision;
  const engine = {
    freed: 0, draws: [], writes: [], picks: 0, pick: {}, lost: 0,
    free() { this.freed++; },
    loadVxc(bytes) { assert.deepEqual(bytes, source); },
    inspectJson(json) {
      const { op, actorIds, actorId, edit, cursor: expected } = JSON.parse(json);
      if (op === 'observeActors') return JSON.stringify({
        ok: true, cursor: cursor(), paused: false, timeMs, actors: actorIds?.length === 0 ? [] : actors,
      });
      assert.equal(expected, cursor());
      if (op === 'checkSessionEdit') return JSON.stringify({ ok: true, cursor: cursor() });
      assert.equal(op, 'applySessionEdit');
      this.writes.push({ actorId, edit });
      if (edit.cmd === 'setLayerFrame') layers.get(actorId).find(l => l.part === edit.part).frame = edit.frame;
      else for (const joint of edit.joints) {
        joint.start_ms ??= timeMs;
        joint.velocity_deg_s ??= 0;
      }
      revision++;
      return JSON.stringify({ ok: true, cursor: cursor(), actorId: this.redirect ?? actorId, edit, timeMs });
    },
    stepObserved(dt) {
      this.draws.push(dt);
      timeMs += dt;
      if (dt) revision++;
      const frame = { loadGeneration: 9, frameId: ++frameId, timeMs, actors };
      const missed = this.lost > 0;
      if (missed) this.lost--;
      return JSON.stringify({ frame: missed ? null : frame, events: dt ? [{ at_ms: timeMs }] : [] });
    },
    pickLiveLayerAtJson() {
      this.picks++;
      return JSON.stringify({ ok: true, loadGeneration: 9, frameId, hasLiveLayers: true, hit: null, ...this.pick });
    },
    getLiveLayersJson(id) { return JSON.stringify(layers.get(id)); },
  };
  const mod = { WasmVoxletEngine: { createOnCanvas: async () => engine } };
  const open = (bytes = source) => createSessionCapture(mod, bytes, { width: 640, height: 360 }, controller.signal);
  t.after(() => {
    if (previous) globalThis.document = previous;
    else delete globalThis.document;
    assert.equal(engine.freed, 1);
    assert.equal(canvas.removed, 1);
  });
  return { open, engine, controller };
}

test('capture only the confirmed drawing on the tapped actor and save against untouched source bytes', async t => {
  const { open, engine } = studio(t);
  const bytes = source.slice();
  const opening = open(bytes);
  bytes.fill(0);
  const capture = await opening;
  engine.pick = { hit: hit('right', 'eye') };
  assert.deepEqual(capture.tap(0.5, -0.5), { kind: 'frame', actorId: 'right', part: 'eye', frame: 1 });
  capture.step(33);
  engine.pick = { hit: hit('right', 'eye', 1) };
  assert.equal(capture.tap(0, 0).frame, 0);
  assert.equal(engine.picks, 2);
  assert.deepEqual(engine.draws, [0, 0, 33, 0]);
  assert.deepEqual(engine.writes, [1, 0].map(frame => ({
    actorId: 'right', edit: { cmd: 'setLayerFrame', part: 'eye', frame },
  })));
  const data = validateVoxletSession(capture.finish());
  assert.equal(data.sourceId, await voxletSessionSourceId(source, []));
  assert.deepEqual(data.entries.filter(e => e.op === 'host').map(e => e.timeMs), [0, 33]);
  assert.doesNotMatch(JSON.stringify(data), /pointerId|local|loadGeneration|frameId/);
  assert.throws(() => capture.tap(0, 0), /closed/);
  capture.close();
});

test('a one-drawing part springs independently and preserves the confirmed starts of other joints', async t => {
  const { open, engine } = studio(t);
  const capture = await open();
  for (const [actorId, part] of [['left', 'ear'], ['left', 'hair'], ['right', 'ear'], ['left', 'ear']]) {
    capture.step(20);
    engine.pick = { hit: hit(actorId, part) };
    assert.deepEqual(capture.tap(0, 0), { kind: 'spring', actorId, part });
  }
  const edits = validateVoxletSession(capture.finish()).entries.filter(e => e.op === 'host');
  assert.deepEqual(edits.map(e => e.applied.joints.map(j => [e.actorId, j.bone_id, j.start_ms])), [
    [['left', 'ear', 20]],
    [['left', 'ear', 20], ['left', 'hair', 40]],
    [['right', 'ear', 60]],
    [['left', 'hair', 40], ['left', 'ear', 80]],
  ]);
});

test('reject a miss, an absent rig, stale frame, generation, actor or drawing without dispatch', async t => {
  const { open, engine } = studio(t);
  const capture = await open();
  assert.equal(capture.tap(2, 0).kind, 'miss');
  assert.equal(engine.picks, 0);
  assert.equal(capture.tap(0, 0).kind, 'miss');
  engine.pick = { hasLiveLayers: false };
  assert.equal(capture.tap(0, 0).kind, 'empty');
  for (const change of [
    { frameId: 0 }, { loadGeneration: 10 }, { hit: hit('other', 'eye') },
    { hit: hit('left', '*') }, { hit: hit('left', 'missing') }, { hit: hit('left', 'eye', 1) },
  ]) {
    engine.pick = { hit: hit('left', 'eye'), ...change };
    assert.equal(capture.tap(0, 0).kind, 'stale');
  }
  delete engine.pickLiveLayerAtJson;
  assert.equal(capture.tap(0, 0).kind, 'unavailable');
  assert.deepEqual(engine.writes, []);
  assert.deepEqual(capture.finish().entries, [{ seq: 0, op: 'step', dtMs: 0 }]);
});

test('retry missed presentations only at zero and invalidate the old target until the next draw', async t => {
  const { open, engine } = studio(t);
  const capture = await open();
  engine.lost = 1;
  const sample = capture.step(20);
  assert.equal(sample.frame.timeMs, 20);
  assert.deepEqual(sample.events, [{ at_ms: 20 }]);
  engine.lost = 2;
  assert.equal(capture.step(30).frame, null);
  engine.pick = { hit: hit('left', 'eye') };
  assert.equal(capture.tap(0, 0).kind, 'stale');
  assert.equal(engine.picks, 0);
  capture.step(0);
  assert.equal(capture.tap(0, 0).kind, 'frame');
  assert.deepEqual(capture.finish().entries.filter(e => e.op === 'step').map(e => e.dtMs), [0, 20, 0, 30, 0, 0, 0]);
});

test('abort closes the isolated capture and prevents more draws or a partial save', async t => {
  const { open, engine, controller } = studio(t);
  const capture = await open();
  controller.abort();
  assert.equal(engine.freed, 1);
  assert.throws(() => capture.step(20), { name: 'AbortError' });
  assert.throws(capture.finish, { name: 'AbortError' });
  assert.deepEqual(engine.draws, [0]);
});

test('an unconfirmed write cannot be retried or saved', async t => {
  const { open, engine } = studio(t);
  const capture = await open();
  engine.pick = { hit: hit('left', 'eye') };
  engine.redirect = 'right';
  assert.throws(() => capture.tap(0, 0), /Unconfirmed/);
  assert.equal(engine.freed, 1);
  assert.throws(() => capture.tap(0, 0), /closed/);
  assert.throws(capture.finish, /closed/);
  assert.equal(engine.writes.length, 1);
});
