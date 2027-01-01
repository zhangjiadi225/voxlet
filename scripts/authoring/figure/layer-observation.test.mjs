// Supply VOXLET_CLI and VOXLET_VISION_PYTHON for the optional local readback.
// Only registration stripes are synthetic. No network or learned model required.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { portrait, sockets } from '../../../skills/voxlet-craft/scripts/figure/flat/portrait.mjs';
import { project, read, save } from '../../../skills/voxlet-craft/scripts/figure/flat/project.mjs';
import { rgbaPng } from '../../../skills/voxlet-craft/scripts/figure/rgba-png.mjs';

function temporary(t) {
  const dir = mkdtempSync(join(tmpdir(), 'layer-observation-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function fixture() {
  const parts = {}, layers = [], tiles = {};
  const add = (part, parent, x, size, extra = {}) => {
    const origin = [x-size/2, 32-size/2].map(Math.floor);
    const rgba = Buffer.alloc(4*size*size, 255);
    tiles[part] = { origin, png: rgbaPng(size, size, rgba).toString('base64') };
    parts[part] = { role: 'plane', parent };
    layers.push({ part, frames: [part], keys: {}, pivot: [x, 32], ...extra });
  };
  add('base', null, 48, 1);
  for (const [i,x] of [24,72].entries()) {
    add('socket'+i, 'base', x, 24, { mask_only: true });
    add('color'+i, 'base', x, 16, { mask: 'socket'+i, keys: { blink: [{}, { hidden: true }] } });
    add('glint'+i, 'base', x, 1, { mask: 'socket'+i, sampling: 'nearest' });
  }
  add('unused', 'base', 24, 20);
  add('descendant', 'unused', 72, 20);
  add('clipped', 'base', 24, 20, { mask: 'unused' });
  const front = { kind: 'pixels', canvas: [96,64], live: { tiles, layers } };
  const back = structuredClone(front);
  back.live.tiles.color0.origin = [4,4];
  return { schema_version: 5, entity_id: 'registration', parts,
    actions: { blink: { beats_ms: [0,100] } },
    sockets: { optional: { parent: 'base', options: { spare: 'unused' } } },
    representations: { back, front } };
}

const reference = layers => ({ layers, eyes: [[24,32],[72,32]], eye_gap: 48,
  evidence: { detector: [48,32,96,64,.85], multiple: false } });

test('only separate, unambiguous mask pairs bind', () => {
  const layers = [24,72].flatMap((x,i) => [
    { part: 's'+i, bounds: [x-12,20,x+12,44] },
    { part: 'c'+i, mask: 's'+i, bounds: [x-8,24,x+8,40] },
  ]);
  assert.ok(sockets(reference(layers)));
  assert.equal(sockets(reference(layers.slice(0,3))), null);
  assert.equal(sockets(reference([...layers, { ...layers[0], part: 'alt' },
    { ...layers[1], mask: 'alt', part: 'other' }])), null);
});

const cli = process.env.VOXLET_CLI;
const python = process.env.VOXLET_VISION_PYTHON;
function readLayers(path) {
  const module = resolve(import.meta.dirname, '../../../skills/voxlet-craft/scripts/figure/vision');
  return JSON.parse(execFileSync(python, ['-B', '-c', `
import json, sys
from pathlib import Path
sys.path.insert(0, sys.argv[1])
from planes import read
pixels, layers = read(Path(sys.argv[2]), "front")
print(json.dumps(dict(layers=layers, area=int((pixels[:,:,3] > 0).sum()))))
`, module, path], { stdio: 'pipe' }));
}

test('default equipment, masks and registered chunks are resolved before inference', { skip: !python }, t => {
  const path = join(temporary(t), 'v1.json');
  const source = fixture();
  const view = { source_chunks: 1, revision: 'v1', source };
  const run = () => {
    writeFileSync(path, JSON.stringify(view));
    return readLayers(path);
  };
  const { area, layers } = run();
  assert.equal(area, 2*16*16+1); // No disabled option, descendant, consumer or mask-only ink.
  assert.equal(layers.length, 7);
  source.sockets.optional.default = 'spare';
  assert.equal(run().layers.length, 10);
  source.drivers = { spin: { rep: 'back' } };
  assert.equal(run().layers.length, 10);
  source.drivers.spin.rep = 'front';
  assert.throws(run, /evaluated transforms/);
  source.drivers = {};
  const layer = source.representations.front.live.layers[2];
  layer.mask = 'missing';
  assert.throws(run, /Unknown or nested mask/);
  layer.mask = 'socket0';
  layer.keys.__rest = [{ frame: 0, angle: 30 }];
  assert.throws(run, /without a transform/);
  view.revision = 'other';
  assert.throws(run, /Unregistered source/);
});

test('a failed geometry candidate is recoverable, a lock or changed action is not', { skip: !cli || !python }, async t => {
  const dir = temporary(t);
  const io = project(cli, dir, fixture(), 'front', false);
  const detect = async path => reference(readLayers(path).layers);
  const input = await detect(io.base.file);
  const fail = message => { throw Object.assign(Error('CLI refused'), { stderr: Buffer.from(message) }); };
  const run = draft => portrait({ ...io, draft }, detect, input, 'front', 1.08);
  await assert.rejects(run(() => fail('shape lock forbids changing drawing bounds or alpha')), /CLI refused/);
  const result = await run((id,tasks) => id === 'direct'
    ? fail('error: shape task 0: form would clip occupied source row 2 at the canvas edge')
    : io.draft(id,tasks));
  assert.equal(result.winner, 'fitted');
  assert.deepEqual(result.attempts[0].score.reasons, ['clipped_pixels']);
  await assert.rejects(run((id,tasks) => {
    const draft = io.draft(id,tasks);
    const wrong = read(draft.file);
    wrong.representations.front.live.layers[2].keys.blink[0].hidden = true;
    const file = join(dir, 'changed-clip.json');
    save(file, wrong);
    return { ...draft, file };
  }), /Non-rest source/);
});

test('repeat on a prior draft preserves named frames and validates the selected view', { skip: !cli || !python }, async t => {
  const dir = temporary(t);
  let source = fixture();
  for (let i = 0; i < 2; ++i) {
    const folder = join(dir,String(i));
    mkdirSync(folder);
    const io = project(cli, folder, source, 'front', false);
    const { build } = io.base;
    assert.notEqual(build.primary_vxc_path, build.representations.front.vxc_path);
    assert.equal(io.prove('base', io.base).scene, build.representations.front.vxc_path);
    const before = read(io.base.file);
    const input = reference(readLayers(io.base.file).layers);
    const result = await portrait(io, async path => reference(readLayers(path).layers), input, 'front', 1.08);
    assert.equal(result.status, 'draft');
    const best = result.attempts.find(a => a.id === result.winner);
    source = read(join(folder,'project/sources',best.revision+'.json'));
    const edited = source.representations.front.live.layers.find(l => l.part === 'color0');
    assert.equal(edited.frames.at(-1), i ? 'iris_0_0_1' : 'iris_0_0');
    assert.deepEqual(edited.keys.blink, before.representations.front.live.layers[2].keys.blink);
    assert.deepEqual(source.representations.back, before.representations.back);
    const { tasks } = read(join(folder,'direct.request.json'));
    assert.ok(tasks.every(a => !a.input.target.part.startsWith('glint')));
  }
});
