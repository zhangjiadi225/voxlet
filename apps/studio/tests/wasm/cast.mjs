import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { authorEntity } from '@voxlet/web/runtime';
import * as mod from '../../wasm/voxlet_ffi.js';
import { captureScene, captureView, restoreScene } from '../../src/playback/scene.ts';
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

function duet() {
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
    left: { asset: 'base', action: 'swing', position: [-6, 0, 0] },
    right: { asset: 'base', action: 'swing', position: [6, 0, 0], phase_ms: 150 },
  } };
  return authorEntity(mod, { op: 'scene', sources: { base }, cast }).files.get('scene.vxc');
}

test('a cast reopens with independent live layers, exact seeks and inherited phases in either focus order', async () => {
  const bytes = duet();
  const engine = mod.WasmVoxletEngine.createHeadless();
  const stage = {
    getInspectionMeta: () => JSON.parse(engine.getInspectionMetaJson()),
    getPlaybackTelemetry: () => JSON.parse(engine.getPlaybackTelemetryJson()),
    getActorOverrides: () => JSON.parse(engine.getActorOverridesJson()),
    setInspectActor: id => engine.setInspectActor(id),
    setLayerOverride: (id, part, edit) => engine.setLayerOverrideJson(id, part, JSON.stringify(edit)),
    sendPackets: packets => packets.forEach(packet => engine.sendPacket(JSON.stringify(packet))),
    setPixelUpscale: scale => engine.setPixelUpscale(scale),
    stepDeterministic: dt => engine.stepDeterministic(dt),
  };
  const primary = { id: 'duet', bytes, category: '2.5d-layer', label: 'Duet', notice: 'MIT', upscale: 1 };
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
