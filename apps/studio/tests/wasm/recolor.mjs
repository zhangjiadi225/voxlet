// Run after building the compiler-enabled Studio WASM and the web package.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import * as mod from '../../wasm/voxlet_ffi.js';
import {
  checkDrawing, prepareDrawing, startEdit,
} from '../../src/features/recolor/drawing.ts';
import { colorHits, swatches } from '../../src/features/recolor/colors.ts';
import { packProject, unpackProject } from '../../src/features/projects/archive.ts';
import { drawingProject } from '../../src/features/projects/examples.ts';
import { validateProject } from '../../src/features/projects/performance.ts';

const read = path => readFileSync(new URL(path, import.meta.url));
const data = path => JSON.parse(read('../../../../examples/authoring/' + path + '.json'));
const artwork = name => ({ source: data(name + '/entity'), policy: data(name + '/checks') });
const duet = () => prepareDrawing(mod, artwork('airmail'), data('airmail/duet'));
const orange = '#ff592dff';
const violet = '#8e5aff';
mod.initSync({ module: read('../../wasm/voxlet_ffi_bg.wasm') });

test('a whole-action trial forks only the edited actor, survives a project round trip and leaves the other clip intact', async () => {
  const { drawing: base } = await duet();
  const session = await startEdit(mod, base, 'alba');
  const scarf = session.colors('scarf', 'idle');
  const parcel = session.colors('parcel', 'idle');
  const express = session.colors('scarf', 'express');
  assert.ok(swatches(parcel).includes(orange));
  const hits = colorHits(scarf, orange);
  assert.equal(hits.length, 10);
  assert.equal(hits.reduce((n, h) => n + h.pixels, 0), 611);
  const prior = session.preview(scarf, orange, '#ffaabb', [0]);
  const edit = session.preview(scarf, orange, violet, hits.map(h => h.beat));
  assert.throws(() => session.accept(prior), /does not match/);
  assert.equal(edit.eligible, true);
  assert.equal(edit.review, false);
  assert.deepEqual(edit.drawing.documents.base, base.documents.base);
  assert.equal(base.cast.actors.alba.asset, base.cast.actors.pip.asset);
  assert.notEqual(edit.drawing.cast.actors.alba.asset, edit.drawing.cast.actors.pip.asset);
  session.accept(edit);
  assert.throws(() => session.accept(edit));
  session.close();

  const work = drawingProject(mod, edit.drawing, edit.bytes, 'Couriers');
  const restored = await unpackProject(await packProject(work, 'local'));
  validateProject(mod, restored);
  const { drawing, bytes } = restored.primary;
  await checkDrawing(mod, drawing, bytes);
  const alba = await startEdit(mod, drawing, 'alba');
  const pip = await startEdit(mod, drawing, 'pip');
  try {
    assert.deepEqual(pip.colors('scarf', 'idle'), scarf);
    assert.deepEqual(alba.colors('scarf', 'express').beats, express.beats);
    assert.deepEqual(alba.colors('parcel', 'idle').beats, parcel.beats);
    const output = alba.colors('scarf', 'idle');
    assert.equal(swatches(output).includes(orange), false);
    assert.equal(output.beats.at(-1).sampled_beat, 0);
    assert.deepEqual(output.beats.at(-1).hits, output.beats[0].hits);
    assert.deepEqual(colorHits(output, violet + 'ff').map(h => h.pixels), hits.map(h => h.pixels));
    const next = alba.preview(output, violet + 'ff', '#ff592d', [3]);
    assert.equal(Object.keys(next.drawing.documents).length, 2);
    assert.equal(next.changes[0].ops[0].color, undefined);
    alba.discard();
    assert.throws(() => alba.accept(next));
    assert.deepEqual(alba.colors('scarf', 'idle'), output);
  } finally {
    alba.close();
    pip.close();
  }
});

test('rejecting an edit and requesting human review are distinct and neither can be accepted in Studio', async () => {
  const { drawing: base } = await prepareDrawing(mod, artwork('shanhai/jiuwei'));
  const session = await startEdit(mod, base, 'shanhai_jiuwei');
  try {
    const info = session.colors('body', 'idle');
    const from = '#fdf6e3ff';
    const all = session.preview(info, from, violet, colorHits(info, from).map(h => h.beat));
    assert.equal(all.eligible, false);
    assert.equal(all.failure.key, 'aura_a_float_motion');
    assert.throws(() => session.accept(all));
    const middle = session.preview(info, from, violet, [2]);
    assert.equal(middle.eligible, true);
    assert.equal(middle.review, true);
    assert.throws(() => session.accept(middle));
    session.discard();
    assert.deepEqual(session.colors('body', 'idle'), info);
  } finally {
    session.close();
  }
});

test('the project rejects stale source stamps, bad policies and unrelated compiled bytes', async () => {
  const { drawing: original, bytes } = await duet();
  assert.equal(original.compilerVersion, mod.sceneCompilerVersion());
  await checkDrawing(mod, original, bytes);
  const legacy = structuredClone(original);
  delete legacy.compilerVersion;
  await checkDrawing(mod, legacy, bytes);
  const previous = { ...legacy, compilerVersion: '0.1.0' };
  await checkDrawing(mod, previous, bytes);
  await assert.rejects(checkDrawing(mod, previous, bytes.slice(1)), /0\.1\.0/);
  const modified = structuredClone(original);
  modified.documents.base.source.display_name += ' edited';
  await assert.rejects(checkDrawing(mod, modified, bytes));
  const invalid = structuredClone(original);
  invalid.documents.base.policy = { rules: { broken: { kind: 'invalid' } } };
  await assert.rejects(checkDrawing(mod, invalid, bytes));
  const other = structuredClone(original);
  other.cast.actors.pip.position[0] += 5;
  await assert.rejects(checkDrawing(mod, other, bytes), /does not match/);
});

test('a static translucent layer can replace multiple equivalent glyphs without changing shape', async () => {
  const source = {
    schema_version: 2, entity_id: 'flag', parts: { flag: { role: 'flag', locked: ['shape'] } },
    representations: { front: { kind: 'pixels', canvas: [9, 9],
      palette: { aa: '#2a675ab0', bb: '#2a675ab0' },
      layers: [{ part: 'flag', offset: [0, 0], frames: [['aabb', 'bbaa']] }] } },
  };
  const { drawing } = await prepareDrawing(mod, { source, policy: {} });
  const session = await startEdit(mod, drawing, 'flag');
  const info = session.colors('flag', '__rest');
  const edit = session.preview(info, '#2a675ab0', '#ee4699', [0]);
  assert.equal(edit.changes[0].ops.length, 2);
  assert.equal(edit.configured, false);
  await checkDrawing(mod, edit.drawing, edit.bytes);
  session.accept(edit);
  session.close();
  const next = await startEdit(mod, edit.drawing, 'flag');
  const painted = next.colors('flag', '__rest');
  assert.deepEqual(swatches(painted), ['#ee4699b0']);
  assert.equal(colorHits(painted, '#ee4699b0')[0].pixels, 4);
  next.close();
});
