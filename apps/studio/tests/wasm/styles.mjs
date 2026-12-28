import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import * as mod from '../../wasm/voxlet_ffi.js';
import { STYLE_STUDIES } from '../../src/registries/styleStudies.ts';
import { changeTrack, channels, retime } from '../../src/features/motion/tracks.ts';
import { timelineSeek } from '../../src/playback/scene.ts';
import { prepareStudy, checkDrawing } from '../../src/features/recolor/drawing.ts';
import { studyProject } from '../../src/features/projects/examples.ts';
import { packProject, unpackProject } from '../../src/features/projects/archive.ts';
import { validateProject } from '../../src/features/projects/performance.ts';

const read = path => readFileSync(new URL(path, import.meta.url));
mod.initSync({ module: read('../../wasm/voxlet_ffi_bg.wasm') });

for (const study of STYLE_STUDIES) {
  test(`style study ${study.id} keeps its camera, loop and artwork through a project round trip`, async () => {
    const folder = '../../../../examples/styles/' + study.id + '/';
    const source = JSON.parse(read(folder + 'entity.json'));
    const cast = JSON.parse(read(folder + 'cast.json'));
    const pixels = source.representations[cast.assets.base.rep].kind === 'pixels';
    const sources = { base: source };
    for (const { directory } of Object.values(cast.assets)) {
      sources[directory] ??= JSON.parse(read(folder + directory + '/entity.json'));
      assert.equal(sources[directory].license, 'MIT');
    }
    const prepared = await prepareStudy(mod, sources, cast);
    const project = studyProject(mod, cast, study.title[0], source.license, prepared);
    const copy = await unpackProject(await packProject(project, 'share'));
    const { binding } = validateProject(mod, copy);
    if (study.id === 'hibit-3d') {
      checkInspectionSeek(copy, binding.meta);
      await checkBrushTiming(copy.primary.bytes, sources, cast);
    } else {
      assert.equal(timelineSeek(binding.meta, copy.scene.clip, 15570).cmd, 'seekActorTimeMs');
    }
    const action = source.actions[copy.scene.clip];
    assert.equal(action.looped, true);
    assert.equal(copy.board.duration_ms, action.beats_ms.at(-1));
    assert.equal(copy.board.aspect, 'landscape16x9');
    assert.equal(copy.scene.fitFrame, false);
    assert.ok(Math.abs(copy.scene.camera.ortho_height_voxels - cast.cameras[0].ortho_height_voxels) < 1e-4);
    assert.equal(copy.primary.notice, 'MIT');
    assert.equal(copy.primary.category, pixels ? '2d-sprite' : '3d-voxel');
    assert.equal(study.category, copy.primary.category);
    assert.equal(!!copy.primary.drawing, pixels);
    assert.deepEqual(copy.primary.bytes, prepared.bytes);
    if (pixels) {
      const saved = copy.primary.drawing;
      assert.deepEqual(saved.documents.base.source, source);
      await checkDrawing(mod, saved, prepared.bytes);
    }
  });
}

function checkInspectionSeek(copy, meta) {
  const { clip } = copy.scene;
  const time = 15570;
  const packet = timelineSeek(meta, clip, time);
  assert.deepEqual(packet, { cmd: 'seekTimeline', group: 'inspection', time_ms: time });
  assert.deepEqual(timelineSeek({ ...meta, bundleId: 'other' }, clip, time), packet);
  assert.deepEqual(timelineSeek({ ...meta, actorId: 'vista' }, 'idle', time), packet);
  assert.deepEqual(timelineSeek(meta, clip, time, 'actor'),
    { cmd: 'seekActorTimeMs', actor_id: 'subject', clip_id: clip, time_ms: time });

  const engine = mod.WasmVoxletEngine.createHeadless();
  try {
    engine.loadVxc(copy.primary.bytes);
    engine.sendPacket(JSON.stringify({ cmd: 'setPaused', paused: true }));
    engine.sendPacket(JSON.stringify(packet));
    engine.stepDeterministic(0);
    assert.equal(JSON.parse(engine.getPlaybackTelemetryJson()).sceneTimeMs, time);
    assert.equal(JSON.parse(engine.getPlaybackTelemetryJson()).requestedTimeMs, time);
    engine.setInspectActor('vista');
    assert.equal(JSON.parse(engine.getPlaybackTelemetryJson()).requestedTimeMs, time);
  } finally {
    engine.free();
  }
}

// Render the same strokes with the brush alone retimed in the curve editor.
// The scenery, staging and the other tracks must keep their authored timing.
async function checkBrushTiming(bytes, sources, cast) {
  const { base } = sources;
  const brush = channels(base, 'solid').find(channel => channel.part === 'paintbrush');
  const strokes = base.actions.idle.motion_links.solid.filter(link => link.kind === 'trace');
  assert.equal(strokes.length, 26);
  const faster = changeTrack(base, brush, track => assert.ok(retime(track, 0, 10500)));
  const accelerated = await prepareStudy(mod, { ...sources, base: faster }, cast);
  const engine = mod.WasmVoxletEngine.createHeadless();
  const seek = time_ms => {
    engine.sendPacket(JSON.stringify({ cmd: 'seekTimeline', group: 'inspection', time_ms }));
    engine.stepDeterministic(0);
    const { resolvedParams } = JSON.parse(engine.getInspectionMetaJson());
    return Object.fromEntries(resolvedParams.map(p => [p.id, p.value]));
  };
  try {
    for (const [scene, speed] of [[bytes, 1], [accelerated.bytes, 2]]) {
      engine.loadVxc(scene);
      engine.setInspectActor('subject');
      engine.sendPacket(JSON.stringify({ cmd: 'setPaused', paused: true }));
      for (const { target, param, path } of strokes) {
        const surface = cast.environment.staging.surfaces.find(s => s.part === target);
        assert.equal(surface.param, param);
        assert.deepEqual(surface.reveal.points, path);
        const start = base.representations.solid.nodes[target].offset;
        const i = brush.track.keys.findIndex(k => start.every((x, j) => x === k.translation[j]));
        assert.ok(i >= 0, target);
        const [down, turn, lift] = brush.track.keys.slice(i, i + 3).map(k => Math.round(k.ms / speed));
        assert.ok(seek(down)[param] < 0.001, target + ' started early');
        const value = seek(turn)[param];
        assert.ok(value > 0.45 && value < 0.50, target + ' lost contact');
        assert.ok(seek(lift)[param] > 0.999, target + ' unfinished');
      }
      const rewind = seek(0);
      assert.ok(strokes.every(({ param }) => rewind[param] === 0));
    }
  } finally {
    engine.free();
  }
}
