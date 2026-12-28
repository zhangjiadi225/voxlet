import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { authorEntity } from '@voxlet/web/runtime';
import * as mod from '../../wasm/voxlet_ffi.js';
import { captureScene, captureView, restoreScene, seekScope, timelineSeek } from '../../src/playback/scene.ts';
import { EMPTY_STORYBOARD } from '../../src/playback/storyboard.ts';
import { packProject, unpackProject } from '../../src/features/projects/archive.ts';
import { validateProject } from '../../src/features/projects/performance.ts';

mod.initSync({ module: readFileSync(new URL('../../wasm/voxlet_ffi_bg.wasm', import.meta.url)) });

const settings = {
  night: 0, upscale: 1, secondary: false, fitFrame: false,
  transition: { p1x: 0, p1y: 0.5, p2x: 0.5, p2y: 1, duration_ms: 480, subframe_smooth: false, clip_morph: false, arc_strength: 0.5 },
  style: { transparent_bg: false, sprite_lighting: 0.6, dof_strength: 0, parallax_strength: 0 },
  surface: { outline: null, lod_bias: 1, use_compute_skin: false },
};

function duet(sync_group) {
  // Same one-pixel tile as the CLI live drawing example. Both actors share this rig.
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGOQs4n6DwAC5AG0HngVlgAAAABJRU5ErkJggg==';
  const base = {
    schema_version: 5, entity_id: 'hinge', parts: { bar: { role: 'joint' } },
    actions: { swing: { beats_ms: [0, 150, 300], tracks: {
      bar: { kind: 'angle', keys: [{ ms: 0, deg: 0 }, { ms: 75, deg: 45 }, { ms: 300, deg: 0 }] },
    } } },
    representations: { front: { kind: 'pixels', canvas: [8, 8], live: {
      tiles: { a: { png, origin: [3, 3] } },
      layers: [{ part: 'bar', pivot: [3.5, 3.5], frames: ['a'] }],
    } } },
  };
  const cast = { id: 'duet', assets: { base: { directory: 'base', rep: 'front' } }, actors: {
    left: { sync_group, asset: 'base', action: 'swing', position: [-6, 0, 0] },
    right: { sync_group, asset: 'base', action: 'swing', position: [6, 0, 0], phase_ms: 150 },
  } };
  return authorEntity(mod, { op: 'scene', sources: { base }, cast }).files.get('scene.vxc');
}

function headlessStage(engine) {
  return {
    getInspectionMeta: () => JSON.parse(engine.getInspectionMetaJson()),
    getPlaybackTelemetry: () => JSON.parse(engine.getPlaybackTelemetryJson()),
    getActorOverrides: () => JSON.parse(engine.getActorOverridesJson()),
    setInspectActor: id => engine.setInspectActor(id),
    setLayerOverride: (id, part, edit) => engine.setLayerOverrideJson(id, part, JSON.stringify(edit)),
    sendPackets: packets => packets.forEach(packet => engine.sendPacket(JSON.stringify(packet))),
    setPixelUpscale: scale => engine.setPixelUpscale(scale),
    stepDeterministic: dt => engine.stepDeterministic(dt),
  };
}

test('a cast reopens with independent live layers, exact seeks and inherited phases in either focus order', async () => {
  const bytes = duet();
  const engine = mod.WasmVoxletEngine.createHeadless();
  const stage = headlessStage(engine);
  const primary = { id: 'duet', bytes, category: '2d-sprite', hasParallax: true, label: 'Duet', notice: 'MIT', upscale: 1 };
  try {
    engine.loadVxc(bytes);
    stage.sendPackets([{ cmd: 'setPaused', paused: true },
      { cmd: 'seekActorTimeMs', actor_id: 'left', clip_id: 'swing', time_ms: 475 }]);
    const part = JSON.parse(engine.getLiveLayersJson('left'))[0].part;
    stage.setLayerOverride('left', part, { dx: 4, hidden: false });
    stage.setInspectActor('right');
    const view = captureView(stage, stage.getInspectionMeta(), settings);
    assert.equal(view.cursorClip, 'swing');
    assert.equal(view.scene.clip, null);
    assert.equal(view.scene.actors.left.time, 475);
    stage.setLayerOverride('right', part, { dy: -2, frame: 0 });
    const expected = stage.getActorOverrides().actors;
    for (const actor of ['right', 'left']) {
      stage.setInspectActor(actor);
      const scene = captureScene(stage, stage.getInspectionMeta(), settings);
      assert.equal(stage.getInspectionMeta().actorId, actor);
      const input = { title: 'Duet', primary, scene, board: EMPTY_STORYBOARD, targets: [] };
      const project = await unpackProject(await packProject(input, 'local'));
      assert.equal(validateProject(mod, project).binding.meta.actorId, actor);
      engine.loadVxc(project.primary.bytes);
      stage.sendPackets([{ cmd: 'setPaused', paused: true }]);
      restoreScene(stage, project.scene);
      assert.equal(stage.getInspectionMeta().actorId, actor);
      assert.deepEqual(stage.getActorOverrides().actors, expected);
      stage.setInspectActor('right');
      assert.equal(stage.getPlaybackTelemetry().requestedTimeMs, 150);
      const other = Object.values(project.scene.actors)[0];
      other.layers.missing = { dx: 1 };
      assert.throws(() => validateProject(mod, project), /unknown layer/);
    }
  } finally {
    engine.free();
  }
});

test('group offsets and a local correction survive export setup, reverse and project reload', async () => {
  const bytes = duet('swing-pair');
  const engine = mod.WasmVoxletEngine.createHeadless();
  const stage = headlessStage(engine);
  const primary = { id: 'duet', bytes, category: '2d-sprite', hasParallax: true, label: 'Duet', notice: 'MIT', upscale: 1 };
  try {
    engine.loadVxc(bytes);
    const meta = stage.getInspectionMeta();
    assert.equal(seekScope(meta, 'group'), 'group');
    assert.equal(seekScope(meta, 'scene'), 'scene');
    assert.equal(meta.actors.find(a => a.id === 'right').phaseMs, 150);
    stage.sendPackets([{ cmd: 'setPaused', paused: true }, timelineSeek(meta, 'swing', 500)]);
    stage.stepDeterministic(0);
    stage.setInspectActor('right');
    assert.equal(stage.getPlaybackTelemetry().requestedTimeMs, 650);
    const right = stage.getInspectionMeta();
    stage.sendPackets([timelineSeek(right, 'swing', 325, 'actor'), { cmd: 'setTimeScale', scale: -1 }]);
    stage.stepDeterministic(0);
    const scene = captureScene(stage, right, settings);
    assert.deepEqual(scene.timeline, { timeMs: 500, scale: -1, tour: false });
    assert.equal(scene.time, 325);
    assert.equal(scene.actors.left.time, 500);
    const project = await unpackProject(await packProject({
      title: 'Duet', primary, scene, board: EMPTY_STORYBOARD, targets: [],
    }, 'local'));
    validateProject(mod, project);
    engine.loadVxc(project.primary.bytes);
    stage.sendPackets([{ cmd: 'setPaused', paused: true }]);
    restoreScene(stage, project.scene);
    assert.equal(stage.getPlaybackTelemetry().sceneTimeMs, 500);
    assert.equal(stage.getPlaybackTelemetry().requestedTimeMs, 325);
    stage.stepDeterministic(25);
    assert.equal(stage.getPlaybackTelemetry().requestedTimeMs, 300);
    stage.setInspectActor('left');
    assert.equal(stage.getPlaybackTelemetry().requestedTimeMs, 475);
    stage.sendPackets([{ cmd: 'setTimeScale', scale: 1 }, timelineSeek(meta, 'swing', 200, 'scene')]);
    stage.stepDeterministic(20);
    stage.setInspectActor('right');
    assert.equal(stage.getPlaybackTelemetry().requestedTimeMs, 370);
    assert.equal(stage.getPlaybackTelemetry().sceneTimeMs, 220);
  } finally {
    engine.free();
  }
});
