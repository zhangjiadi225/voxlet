import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { rgbaPng } from '../../../../scripts/authoring/rgba-png.mjs';
import { unzipSync } from 'fflate';
import { authorEntity, recordVoxletSession, voxletSessionSourceId } from '@voxlet/web/runtime';
import * as wasm from '../../wasm/voxlet_ffi.js';
import {
  exportSessionFrames, newSessionDocument, openSessionDocument, recut,
  sessionBoard, sessionFile, sessionInputs, undoSession,
} from '../../src/features/projects/session/document.ts';
import { EMPTY_STORYBOARD } from '../../src/playback/storyboard.ts';

wasm.initSync({ module: readFileSync(new URL('../../wasm/voxlet_ffi_bg.wasm', import.meta.url)) });
const png = rgbaPng(1, 1, [30, 60, 90, 255]).toString('base64');
function build(masked) {
  const source = {
    schema_version: 5, entity_id: 'blink', license: 'MIT', parts: {
      rim: { role: 'rim' }, iris: { role: 'eye', parent: 'rim' },
    },
    actions: { blink: { beats_ms: [0, 200, 400], tracks: {
      iris: { kind: 'angle', keys: [{ ms: 0, deg: 0 }, { ms: 200, deg: 10 }, { ms: 400, deg: 0 }] },
    } } },
    representations: { front: { kind: 'pixels', canvas: [16, 16], live: {
      tiles: { a: { png, origin: [3, 3] }, b: { png, origin: [5, 3] } },
      layers: [
        { part: 'rim', pivot: [3.5, 3.5], frames: ['a'], ...(masked && { mask_only: true }) },
        { part: 'iris', pivot: [3.5, 3.5], frames: ['a', 'b'], ...(masked && { mask: 'rim' }) },
      ],
    } } },
  };
  const { files } = authorEntity(wasm, { op: 'build', source, rep: 'front' });
  return Array.from(files).find(([name]) => name.endsWith('.vxc'))[1];
}
const bytes = build(true);
const id = 'hero_sprite';
const signal = () => new AbortController().signal;

async function session() {
  const engine = wasm.WasmVoxletEngine.createHeadless();
  try {
    engine.loadVxc(bytes);
    const layers = JSON.parse(engine.getLiveLayersJson(id));
    assert.equal(layers.find(l => l.part === 'rim').maskOnly, true);
    assert.equal(layers.find(l => l.part === 'iris').mask, 'rim');
    const live = recordVoxletSession(engine, await voxletSessionSourceId(bytes, []));
    const start = live.controller.observeActors();
    const result = live.controller.act(start.cursor, [{ cmd: 'playActorClip', actor_id: id, clip_id: 'blink' }]);
    assert.equal(result.complete, true, JSON.stringify(result));
    for (let i = 0; i < 480; i++) {
      if (i === 160) {
        const edit = live.edit(id, { cmd: 'setLayerFrame', part: 'iris', frame: 1 });
        assert.equal(edit.timeMs, 4000, JSON.stringify(edit));
      }
      live.stepObserved(25);
    }
    return live.finish();
  } finally { engine.free(); }
}

// This exercises the real CPU engine, archive and exporter. Only the browser's
// canvas encoding is stubbed. Pixel equality belongs to the offscreen GPU tests.
function isolated(t) {
  const previous = { document: globalThis.document, raf: globalThis.requestAnimationFrame };
  const stages = [];
  globalThis.requestAnimationFrame = callback => { queueMicrotask(callback); return 0; };
  globalThis.document = { createElement(tag) {
    assert.equal(tag, 'canvas');
    return {
      removed: 0, remove() { this.removed++; },
      getContext() {
        return { clearRect() {}, drawImage() {}, getImageData: () => ({ data: new Uint8ClampedArray([0, 0, 0, 255]) }) };
      },
      toBlob(callback) { callback(new Blob(['stand-in for browser PNG'])); },
    };
  } };
  t.after(() => {
    globalThis.document = previous.document;
    globalThis.requestAnimationFrame = previous.raf;
    for (const stage of stages) {
      assert.equal(stage.canvas.removed, 1);
      assert.equal(stage.freed, 1);
    }
  });
  return { WasmVoxletEngine: {
    createHeadless: () => wasm.WasmVoxletEngine.createHeadless(),
    async createOnCanvas(canvas) {
      const engine = wasm.WasmVoxletEngine.createHeadless();
      const stage = { canvas, freed: 0 };
      stages.push(stage);
      const free = engine.free.bind(engine);
      engine.free = () => { stage.freed++; free(); };
      return engine;
    },
  } };
}

test('missing and incorrect sources retain a recoverable recording. Edit, undo and reopen are independent', async t => {
  const mod = isolated(t);
  const data = await session();
  const history = new File([sessionFile(data)], 'blink.session.json');
  const missing = await openSessionDocument(mod, [history], undefined, undefined, signal());
  assert.match(missing.problem, /Missing/);
  const wrong = new File([build(false)], 'blink.vxc');
  const mismatch = await openSessionDocument(mod, [wrong], missing, undefined, signal());
  assert.match(mismatch.problem, /mismatch/);
  assert.deepEqual(mismatch.original, data);
  const correct = new File([bytes], 'blink.vxc');
  const working = await openSessionDocument(mod, [correct], mismatch, undefined, signal());
  assert.deepEqual(working.bytes, bytes);
  const paired = await openSessionDocument(mod, [history], working, build(false), signal());
  assert.equal(paired.bytes, working.bytes);
  assert.match((await openSessionDocument(mod, [history, wrong], working, bytes, signal())).problem, /mismatch/);
  await assert.rejects(openSessionDocument(mod, [wrong], working, undefined, signal()), /mismatch/);
  const { inputs, durationMs } = sessionInputs(working.cut);
  assert.equal(durationMs, 12000);
  assert.deepEqual(inputs.map(row => row.time), [0, 4000]);
  const { change, seq } = inputs[1];
  await assert.rejects(recut(mod, working, seq, { ...change, actorId: '*' }, signal()), /scope/);
  const cut = await recut(mod, working, seq, { ...change, edit: { ...change.edit, frame: 0 } }, signal());
  assert.deepEqual(cut.original, data);
  assert.equal(cut.cut.entries[seq].applied.frame, 0);
  assert.deepEqual(undoSession(cut).cut, working.original);
  const exported = new File([sessionFile(cut.cut)], 'blink.cut.session.json');
  const reopened = await openSessionDocument(mod, [exported, correct], undefined, undefined, signal());
  assert.deepEqual(reopened.cut, cut.cut);
  const { copy, issues } = sessionBoard(reopened.cut, EMPTY_STORYBOARD, [id]);
  assert.deepEqual(copy.events.map(e => e.time_ms), [0]);
  assert.deepEqual(issues.map(i => i.timeMs), [4000]);
  const missingActor = sessionBoard(reopened.cut, EMPTY_STORYBOARD, []);
  assert.equal(missingActor.copy, undefined);
  assert.equal(missingActor.issues[0].seq, inputs[0].seq);
  assert.throws(() => newSessionDocument('broken', { ...data, count: data.count - 1 }));
});

test('a zero-time step outside recording consumes history without moving the actor cursor', async t => {
  const engine = wasm.WasmVoxletEngine.createHeadless();
  t.after(() => engine.free());
  engine.loadVxc(bytes);
  const live = recordVoxletSession(engine, await voxletSessionSourceId(bytes, []));
  const before = live.controller.observeActors().cursor;
  live.stepObserved(0);
  engine.previewObserved(12);
  live.stepObserved(0);
  engine.stepObserved(0);
  assert.equal(live.controller.observeActors().cursor, before);
  assert.throws(() => live.finish(), /outside/);
});

test('unknown effect bindings fail during a headless reopen before any action is played', async t => {
  const mod = isolated(t);
  const data = await session();
  const command = { op: 'play', id: 'light', startMs: 10, tracks: [
    { at: { actor: id, bone: 'absent' }, color: 0xabcdef, durationMs: 40, effect: { kind: 'glow', radius: 5 } },
  ] };
  data.entries.push({ op: 'effect', command, seq: data.count++ });
  const reopen = () => openSessionDocument(mod, [new File([sessionFile(data)], 'fx.session.json')], undefined, bytes, signal());
  const broken = await reopen();
  assert.match(broken.problem, /entry \d+ at 12000 ms.*absent/);
  assert.deepEqual(broken.original, data);
  command.tracks[0].at.bone = 'iris';
  data.entries.push({ op: 'effect', command: { op: 'cancel', id: 'light' }, seq: data.count++ });
  assert.equal((await reopen()).problem, undefined);
});

test('the tail after the last encoded frame still needs a matching host receipt', async t => {
  const mod = isolated(t);
  const data = await session();
  const start = data.entries[0];
  const edit = data.entries.find(row => row.op === 'host');
  data.entries = [start, { seq: 1, op: 'step', dtMs: 20 }, { ...edit, seq: 2, timeMs: 19 }];
  data.count = data.entries.length;
  const doc = { ...newSessionDocument('tail', data), bytes };
  let encoded = 0;
  await assert.rejects(exportSessionFrames(mod, doc, EMPTY_STORYBOARD, signal(), () => encoded++),
    /entry 2 at 20 ms.*receipt diverged/);
  assert.equal(encoded, 1);
  assert.deepEqual(doc.original, data);
});

test('cancel on frame 17, then export 360 archive entries without changing the original playhead', async t => {
  const mod = isolated(t);
  const data = await session();
  const project = wasm.WasmVoxletEngine.createHeadless();
  t.after(() => project.free());
  project.loadVxc(bytes);
  project.stepObserved(217);
  const before = project.inspectJson('{"op":"observeActors"}');
  const doc = { ...newSessionDocument('scene', data), bytes };
  const task = new AbortController();
  let done = 0;
  await assert.rejects(exportSessionFrames(mod, doc, EMPTY_STORYBOARD, task.signal, n => {
    done = n;
    if (n === 17) task.abort();
  }), { name: 'AbortError' });
  assert.equal(done, 17);
  const { blob } = await exportSessionFrames(mod, doc, EMPTY_STORYBOARD, signal(), (n, total) => {
    assert.equal(total, 360);
    done = n;
  });
  assert.equal(done, 360);
  const zip = unzipSync(new Uint8Array(await blob.arrayBuffer()));
  const { frames } = JSON.parse(new TextDecoder().decode(zip['animation.json']));
  assert.equal(frames.length, 360);
  assert.equal(frames.at(-1).time_ms, 11966);
  assert.equal(frames.reduce((sum, f) => sum + f.duration_ms, 0), 12000);
  assert.ok(frames.every((f, i) => f.time_ms === Math.floor(i * 1000 / 30) && zip[f.file]?.length));
  assert.equal(project.inspectJson('{"op":"observeActors"}'), before);
  assert.deepEqual(doc.original, data);
});
