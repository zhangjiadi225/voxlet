import assert from 'node:assert/strict';
import { test } from 'node:test';
import { recordVoxletSession, voxletSessionSourceId } from '@voxlet/web/runtime';
import { RELAY_PREFIX, relaySetup } from '../../../packages/web/examples/agent-runtime/setup.mjs';
import {
  createSessionPerformance, editSessionPerformance, verifySessionSource,
} from '../src/features/projects/sessionPerformance.ts';

const bytes = new Uint8Array([86, 88, 67, 49, 6, 0]);
const size = { width: 960, height: 432 };
const drawing = frame => ({ cmd: 'setLayerFrame', part: 'eye', frame });
const signal = () => new AbortController().signal;

function actor(id) {
  return {
    id, state: 'idle', yaw: 0, scale: 1, position: [0, 0, 0], clockMs: 0, requestedClip: '__rest',
    controllable: true, spawned: id === 'relay-right', clips: ['__rest', 'turn'], bones: ['sprite_body'],
  };
}

function instance({ template = 'hero_sprite', missing = false, rejectEdit = false } = {}) {
  let time = 0;
  let revision = 0;
  let actors = [];
  const cursor = () => 'scene-' + revision;
  return {
    freed: 0, writes: [], loads: [],
    free() { this.freed++; },
    loadVxc(data) {
      assert.equal(this.freed, 0);
      this.loads.push([...data]);
      actors = [actor(template)];
      time = 0;
      revision++;
    },
    sendPacket(json) {
      const packet = JSON.parse(json);
      this.writes.push(packet);
      if (packet.cmd === 'spawnActor') actors.push(actor(packet.actor_id));
      if (packet.position) actors.find(a => a.id === packet.actor_id).position = packet.position;
      revision++;
    },
    inspectJson(json) {
      assert.equal(this.freed, 0);
      const request = JSON.parse(json);
      if (request.op === 'observeActors') {
        return JSON.stringify({
          ok: true, actors: request.actorIds?.length === 0 ? [] : actors, cursor: cursor(), paused: true, timeMs: time,
        });
      }
      assert.equal(request.cursor, cursor());
      if (request.op === 'checkSessionEdit') return JSON.stringify({ ok: true, cursor: cursor() });
      assert.equal(request.op, 'applySessionEdit');
      this.writes.push(request.edit);
      if (rejectEdit) return '{}';
      revision++;
      return JSON.stringify({ ok: true, cursor: cursor(), actorId: request.actorId, timeMs: time, edit: request.edit });
    },
    stepObserved(dt) {
      assert.equal(this.freed, 0);
      this.writes.push(dt);
      if (dt) revision++;
      time += dt;
      return JSON.stringify({
        frame: missing === 'always' || (missing && dt) ? null : { timeMs: time },
        events: dt ? [{ at_ms: time }] : [],
      });
    },
  };
}

async function capture(relay = false) {
  const engine = instance();
  engine.loadVxc(bytes);
  const setup = relay ? relaySetup([actor('hero_sprite')]) : [];
  for (const packet of setup) engine.sendPacket(packet);
  const id = (relay ? RELAY_PREFIX : '') + await voxletSessionSourceId(bytes, setup);
  const session = recordVoxletSession(engine, id);
  session.stepObserved(20);
  if (!relay) session.edit('hero_sprite', drawing(1));
  session.stepObserved(0);
  session.stepObserved(80);
  return session.finish();
}

function studio(t, options = {}) {
  const canvases = [];
  const engines = [];
  const create = () => {
    const engine = instance(options);
    engines.push(engine);
    return engine;
  };
  const mod = {
    WasmVoxletEngine: {
      createHeadless: create,
      async createOnCanvas(canvas, upscale) {
        canvas.upscale = upscale;
        if (options.failOpen) throw Error('No device');
        const engine = create();
        options.onOpen?.();
        return engine;
      },
    },
  };
  const previous = globalThis.document;
  globalThis.document = { createElement(tag) {
    assert.equal(tag, 'canvas');
    const canvas = { removed: 0, remove() { this.removed++; } };
    canvases.push(canvas);
    return canvas;
  } };
  t.after(() => {
    if (previous) globalThis.document = previous;
    else delete globalThis.document;
    for (const e of engines) assert.equal(e.freed, 1);
    for (const c of canvases) assert.equal(c.removed, 1);
  });
  return { mod, canvases, engines };
}

test('verify without playing, then scrub a detached scene with the original source and step order', async t => {
  const { mod, engines, canvases } = studio(t);
  const data = await capture();
  await verifySessionSource(mod, bytes, data);
  assert.deepEqual(engines[0].writes, []);
  assert.equal(engines[0].freed, 1);
  assert.equal(canvases.length, 0);
  const source = bytes.slice();
  const opening = createSessionPerformance(mod, source, data, size, signal());
  source.fill(0);
  data.entries[1].edit.frame = 0;
  const player = await opening;
  assert.equal(player.durationMs, 100);
  assert.equal(player.canvas.width, size.width);
  assert.equal(player.canvas.height, size.height);
  assert.equal(player.seek(20).frame.timeMs, 20);
  assert.equal(player.seek(33).frame.timeMs, 33);
  player.render(100);
  assert.deepEqual(engines[1].writes, [20, drawing(1), 0, 13, 20, drawing(1), 0, 80]);
  player.render(20);
  assert.deepEqual(engines[1].loads, [[...bytes], [...bytes], [...bytes]]);
  player.close();
  player.close();
  assert.throws(() => player.render(20), /closed/);
});

test('only the exact legacy relay bytes, fixed sprite and trusted setup can spawn the second actor', async t => {
  const { mod, engines } = studio(t);
  const data = await capture(true);
  assert.equal(data.version, 1);
  const input = new Blob([bytes, JSON.stringify(relaySetup([actor('hero_sprite')]))]);
  const legacyDigest = await crypto.subtle.digest('SHA-256', await input.arrayBuffer());
  assert.equal(data.sourceId, 'relay-v1-' + Buffer.from(legacyDigest).toString('hex'));
  await verifySessionSource(mod, bytes, data);
  assert.equal(engines[0].writes.filter(p => p.cmd === 'spawnActor').length, 1);
  const player = await createSessionPerformance(mod, bytes, data, size, signal());
  assert.equal(player.canvas.upscale, 2);
  player.render(100);
  player.render(20);
  assert.equal(engines[1].writes.filter(p => p.cmd === 'spawnActor').length, 2);
  player.close();
  await assert.rejects(createSessionPerformance(mod, bytes.slice(1), data, size, signal()), /source mismatch/);
  assert.deepEqual(engines.at(-1).writes, []);
  await assert.rejects(verifySessionSource(mod, bytes, { ...data, setup: [{ cmd: 'despawnActor' }] }), /source/);
  const bad = structuredClone(data);
  bad.initial.actors[0].position[0]++;
  await assert.rejects(verifySessionSource(mod, bytes, bad), /cast/);
  await assert.rejects(verifySessionSource(mod, new Uint8Array(), data), /Missing/);
});

test('copying the same frame again requests a fresh presentation with no duplicate elapsed time', async t => {
  const { mod, engines } = studio(t);
  const data = await capture();
  const player = await createSessionPerformance(mod, bytes, data, size, signal());
  try {
    const first = player.seek(100);
    assert.ok(first.frame);
    const before = engines[0].writes.slice();
    player.render(100);
    assert.deepEqual(engines[0].writes, [...before, 0]);
    assert.deepEqual(player.seek(100).events, []);
  } finally {
    player.close();
  }
});

test('a matching relay key cannot redirect setup to another sprite', async t => {
  const { mod, engines } = studio(t, { template: 'other' });
  await assert.rejects(verifySessionSource(mod, bytes, await capture(true)), /relay sprite/);
  assert.deepEqual(engines[0].writes, []);
});

test('editing uses an isolated renderer, protects the source and frees even a rejected edit', async t => {
  const { mod, engines } = studio(t);
  const data = await capture();
  const before = JSON.stringify(data);
  const change = { op: 'host', actorId: 'hero_sprite', edit: drawing(0) };
  const copy = await editSessionPerformance(mod, bytes, data, 1, change, signal());
  assert.deepEqual(copy.entries[1].applied, drawing(0));
  assert.equal(engines[0].freed, 1);
  await assert.rejects(editSessionPerformance(mod, bytes, data, 1, { ...change, actorId: 'other' }, signal()), /scope/);
  assert.equal(engines[1].freed, 1);
  assert.deepEqual(engines[1].writes, []);
  assert.equal(JSON.stringify(data), before);
});

test('a failed runtime confirmation closes the temporary player and preserves the input', async t => {
  const { mod, engines } = studio(t, { rejectEdit: true });
  const data = await capture();
  const player = await createSessionPerformance(mod, bytes, data, size, signal());
  assert.throws(() => player.render(100), /entry 1 at 20 ms/);
  assert.equal(engines[0].freed, 1);
  assert.equal(data.entries[1].edit.frame, 1);
});

test('lost presentations retry at zero without dropping the first observed events', async t => {
  const { mod, engines } = studio(t, { missing: true });
  const player = await createSessionPerformance(mod, bytes, await capture(), size, signal());
  const sample = player.seek(100);
  assert.deepEqual(sample.events, [{ at_ms: 20 }, { at_ms: 100 }]);
  assert.equal(sample.frame.timeMs, 100);
  assert.deepEqual(engines[0].writes, [20, drawing(1), 0, 80, 0]);
  player.close();
});

test('a persistent missing frame stops export before encoding a stale image', async t => {
  const { mod, engines } = studio(t, { missing: 'always' });
  const player = await createSessionPerformance(mod, bytes, await capture(), size, signal());
  assert.throws(() => player.render(100), /Missing session frame at 100 ms/);
  assert.equal(engines[0].freed, 1);
});

test('abort before opening, during renderer creation and after opening always releases owned resources', async t => {
  const controller = new AbortController();
  let abortOnOpen = true;
  const { mod, engines } = studio(t, { onOpen() { if (abortOnOpen) controller.abort(); } });
  const data = await capture();
  await assert.rejects(createSessionPerformance(mod, bytes, data, size, AbortSignal.abort()), { name: 'AbortError' });
  assert.equal(engines.length, 0);
  await assert.rejects(createSessionPerformance(mod, bytes, data, size, controller.signal), { name: 'AbortError' });
  assert.equal(engines[0].freed, 1);
  abortOnOpen = false;
  const retry = new AbortController();
  const player = await createSessionPerformance(mod, bytes, data, size, retry.signal);
  retry.abort();
  assert.equal(engines[1].freed, 1);
  assert.throws(() => player.seek(20), { name: 'AbortError' });
  player.close();
});

test('failed WebGPU creation releases the unattached canvas', async t => {
  const { mod, canvases } = studio(t, { failOpen: true });
  await assert.rejects(createSessionPerformance(mod, bytes, await capture(), size, signal()), /No device/);
  assert.equal(canvases[0].removed, 1);
});
