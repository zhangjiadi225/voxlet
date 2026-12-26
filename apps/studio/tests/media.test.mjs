// node --test apps/studio/tests/media.test.mjs
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

const glue = new URL('../wasm/voxlet_ffi.js', import.meta.url);
const binary = new URL('../wasm/voxlet_ffi_bg.wasm', import.meta.url);
const skip = (!existsSync(glue) || !existsSync(binary)) && 'Run VOXLET_SKIP_VIDEO_DOWNLOAD=1 pnpm run playground --build-only';

function sample(frame_id) {
  return {
    frame_id, anchor_px: [0, 0], rect: { x: frame_id, y: 0, width: 2, height: 2 },
    color: { rel_path: `color/${frame_id}.png`, width: 2, height: 2 },
    visibility: 'visible', provenance: 'observed', confidence: 1,
  };
}

const time_base = { num: 1, den: 1000 };
const track = { kind: 'subject', blend: 'over', entity_id: 'item', samples: [sample(0), sample(1)] };
const project = {
  schema_version: 1, id: 'studio', revision: 3, time_base, canvas: [3, 2],
  source: { src_path: 'memory', width: 3, height: 2, time_base, frame_count: 3,
    duration_us: 140000, color_space: 'bt709', audio_tracks: 0 },
  frames: [
    { frame_id: 0, pts: 7, duration: 40 },
    { frame_id: 1, pts: 47, duration: 70 },
    { frame_id: 2, pts: 117, duration: 30 },
  ],
  layers: [
    { ...track, id: 'a', order: [{ frame_id: 0, z_order: -1 }, { frame_id: 1, z_order: 1 }] },
    { ...track, id: 'b', order: [] },
  ],
  edits: [{ kind: 'layer_visibility', layer_id: 'b', visible: false }],
  annotations: [], shots: [], audio: [],
};

test('Studio media sessions with the local WebAssembly module', { skip }, async t => {
  const wasm = await import(glue.href);
  await wasm.default({ module_or_path: readFileSync(binary) });

  await t.test('all five commands return the current plan and failed packets preserve it', () => {
    const session = wasm.createMediaSession(JSON.stringify(project));
    try {
      const plan = () => JSON.parse(session.planJson());
      const send = packet => {
        const result = JSON.parse(session.sendPacket(JSON.stringify(packet)));
        assert.deepEqual(result, plan());
        return result;
      };
      const initial = plan();
      assert.equal(initial.frame_id, 0);
      assert.equal(initial.pts, '7');
      assert.equal(initial.reconstruction_mode, 'layers_linear');
      assert.equal(initial.color_space, 'bt709');
      assert.deepEqual(initial.canvas, [3, 2]);
      assert.deepEqual(initial.layers.map(l => [l.layer_id, l.visible]), [['a', true], ['b', false]]);

      const field = { layer_id: 'a', amount: 0.25, origin_px: [1, 1], displacement_px: 4,
        radius_px: 2, start_pts: 47, seed: 2, effect: 'vortex' };
      const transform = { cmd: 'setLayerTransform', layer_id: 'a', transform_2d: [1, 0, 0, 1, 3, 4], opacity: 0.75 };
      const seek = frame_id => send({ cmd: 'seekMediaFrame', frame_id });
      assert.deepEqual(send({ cmd: 'setParticleField', field }).fields, []);
      send(transform);
      const atOne = seek(1);
      assert.equal(atOne.frame_id, 1);
      assert.equal(atOne.pts, '47');
      assert.deepEqual(atOne.layers.map(l => l.layer_id), ['b', 'a']);
      assert.deepEqual(atOne.layers[1].transform_2d, transform.transform_2d);
      assert.equal(atOne.layers[1].opacity, transform.opacity);
      assert.equal(atOne.fields[0].state.effect, 'vortex');
      assert.equal(atOne.fields[0].mix_factor, 0.15625);
      assert.deepEqual(seek(2).layers, []);
      assert.deepEqual(seek(1), atOne);

      for (const packet of [
        { cmd: 'seekMediaFrame', frame_id: 3 },
        { cmd: 'setLayerVisible', layer_id: 'missing', visible: true },
        { ...transform, opacity: 2 },
        { cmd: 'setParticleField', field: { ...field, radius_px: -1 } },
        { cmd: 'restoreReconstruction', mode: 'unrecognized' },
      ]) {
        assert.throws(() => session.sendPacket(JSON.stringify(packet)));
        assert.deepEqual(plan(), atOne);
      }
      const hidden = send({ cmd: 'setLayerVisible', layer_id: 'a', visible: false });
      assert.equal(hidden.layers[1].visible, false);
      assert.deepEqual(hidden.fields, []);
      const source = send({ cmd: 'restoreReconstruction', mode: 'source_reference' });
      assert.equal(source.reconstruction_mode, 'source_reference');
      assert.deepEqual(source.layers, []);
      seek(0);
      assert.deepEqual(send({ cmd: 'restoreReconstruction' }), initial);
    } finally {
      session.free();
    }
  });

  await t.test('source playback returns exact signed timestamps beyond JavaScript integer precision', () => {
    // Keep the native manifest's integer tokens intact until Rust reads them.
    const json = JSON.stringify({ ...project, layers: [], edits: [], frames: [
      { frame_id: 0, pts: -9, duration: 40 }, { frame_id: 1, pts: 'last', duration: 30 },
    ], source: { ...project.source, frame_count: 2 } }).replace('"last"', '9007199254740993');
    const session = wasm.createMediaSession(json);
    try {
      assert.equal(JSON.parse(session.planJson()).pts, '-9');
      const plan = JSON.parse(session.sendPacket('{"cmd":"seekMediaFrame","frame_id":1}'));
      assert.equal(plan.reconstruction_mode, 'source_reference');
      assert.equal(plan.pts, '9007199254740993');
    } finally {
      session.free();
    }
  });

  await t.test('a standalone image needs no blobs and cannot restore an original video', () => {
    assert.throws(() => wasm.createMediaSession('{}'));
    const session = wasm.createMediaSession(JSON.stringify({
      schema_version: 1, id: 'still', revision: 1, entity_id: 'item', kind: 'image_layer',
      tags: [], dominant_colors: [], preview_rel_path: 'preview.png', provenance: {},
      quality: { status: 'draft', mean_confidence: 1 },
      payload: { kind: 'image', data: { ...sample(0), rect: { x: 5, y: 10, width: 2, height: 2 } } },
    }));
    try {
      const plan = JSON.parse(session.sendPacket('{"cmd":"setLayerVisible","layer_id":"still","visible":false}'));
      assert.deepEqual(plan.canvas, [2, 2]);
      assert.deepEqual(plan.layers[0].sample.rect, { x: 0, y: 0, width: 2, height: 2 });
      assert.equal(plan.layers[0].visible, false);
      assert.throws(() => session.sendPacket('{"cmd":"restoreReconstruction","mode":"source_reference"}'));
      assert.deepEqual(JSON.parse(session.planJson()), plan);
    } finally {
      session.free();
    }
  });
});
