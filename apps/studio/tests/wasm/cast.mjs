import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import {
  authorEntity, createVoxletController, createVoxletSessionPlayer, editVoxletSession, recordVoxletSession,
  replayVoxletSession, stepObserved, voxletSessionFrames, voxletSessionSourceId,
} from '@voxlet/web/runtime';
import * as mod from '../../wasm/voxlet_ffi.js';
import { hinge } from './fixtures/hinge.mjs';
import { captureScene, captureView, restoreScene, seekScope, timelineSeek } from '../../src/playback/scene.ts';
import { EMPTY_STORYBOARD } from '../../src/playback/storyboard.ts';
import { sampleTimes } from '../../src/playback/clock.ts';
import { packProject, unpackProject } from '../../src/features/projects/archive.ts';
import { validateProject } from '../../src/features/projects/performance.ts';

mod.initSync({ module: readFileSync(new URL('../../wasm/voxlet_ffi_bg.wasm', import.meta.url)) });

const settings = {
  night: 0, upscale: 1, secondary: false, fitFrame: false,
  transition: { p1x: 0, p1y: 0.5, p2x: 0.5, p2y: 1, duration_ms: 480, subframe_smooth: false, clip_morph: false, arc_strength: 0.5 },
  style: { transparent_bg: false, sprite_lighting: 0.6, dof_strength: 0, parallax_strength: 0 },
  surface: { outline: null, lod_bias: 1, use_compute_skin: false },
};

function duet(sync_group, withTip = false) {
  const base = hinge(withTip);
  const cast = { id: 'duet', assets: { base: { directory: 'base', rep: 'front' } }, actors: {
    left: { sync_group, asset: 'base', action: 'swing', position: [-6, 0, 0] },
    right: { sync_group, asset: 'base', action: 'swing', position: [6, 0, 0], phase_ms: 150 },
  } };
  return authorEntity(mod, { op: 'scene', sources: { base }, cast }).files.get('scene.vxc');
}

test('recover every drawing at its own canvas origin without changing the live frame', t => {
  const engine = mod.WasmVoxletEngine.createHeadless();
  t.after(() => engine.free());
  engine.loadVxc(duet(undefined, true));
  const before = engine.getLiveLayersJson('left');
  for (const [frame, x] of [3, 6].entries()) {
    const expected = new Uint8Array(8 * 8 * 4);
    expected.set([30, 60, 90, 255], (3 * 8 + x) * 4);
    assert.deepEqual(engine.getLayerFrameRgba('left', 'tip', frame), expected);
  }
  assert.equal(engine.getLayerFrameRgba('left', 'tip', 2).length, 0);
  assert.equal(engine.getLayerFrameRgba('right', 'unknown', 0).length, 0);
  assert.equal(engine.getLiveLayersJson('left'), before);
});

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

test('a timed pose survives capture across the browser bridge without granting control of layers to a seat', () => {
  const engine = mod.WasmVoxletEngine.createHeadless();
  try {
    engine.loadVxc(duet());
    const actorId = 'left';
    const [part] = JSON.parse(engine.getLiveLayersJson(actorId));
    const layer = { root_bone_id: part.part, clip_id: 'swing', weight: 0.75 };
    const packet = { cmd: 'setActorPoseLayers', actor_id: actorId, layers: [layer] };
    assert.equal(JSON.parse(engine.getRuntimeCapabilitiesJson()).actorPoseLayers, true);
    const controller = createVoxletController(engine);
    assert.equal(controller.checkActions(controller.observeActors().cursor, [packet]).ok, false);
    engine.stepDeterministic(50);
    engine.sendPacket(JSON.stringify(packet));
    engine.stepDeterministic(75);
    const inspect = request => JSON.parse(engine.inspectJson(JSON.stringify({ actorId, ...request })));
    const snapshot = inspect({ op: 'captureTake' });
    assert.equal(snapshot.ok, true, JSON.stringify(snapshot));
    assert.deepEqual(snapshot.take.poseLayers, [{ ...layer, start_ms: 50 }]);
    assert.equal(snapshot.take.frameTimeMs, 125);
    engine.sendPacket(JSON.stringify({ ...packet, layers: [] }));
    const replayed = inspect({ op: 'replayTake', take: snapshot.take });
    assert.deepEqual(replayed.take?.poseLayers, snapshot.take.poseLayers);
    assert.deepEqual(JSON.parse(engine.pickLiveLayerAtJson(0, 0)), { ok: false, reason: 'noFrame' });
  } finally {
    engine.free();
  }
});

test('a recorded turn replays a mid-move and its pending sequence on a fresh WASM scene', () => {
  const bytes = duet();
  const source = mod.WasmVoxletEngine.createHeadless();
  const copy = mod.WasmVoxletEngine.createHeadless();
  try {
    // Both scenes have the same trusted host setup. The seats can only move
    // and animate actors. They cannot install gestures or event subscriptions.
    for (const engine of [source, copy]) {
      engine.loadVxc(bytes);
      const [layer] = JSON.parse(engine.getLiveLayersJson('left'));
      engine.sendPacket(JSON.stringify({ cmd: 'setPaused', paused: true }));
      engine.sendPacket(JSON.stringify({
        cmd: 'setActorPoseLayers', actor_id: 'left',
        layers: [{ root_bone_id: layer.part, clip_id: 'swing', weight: 1, start_ms: 45 }],
      }));
      engine.sendPacket(JSON.stringify({
        cmd: 'setClipMarkers', actor_id: 'right', clip_id: 'swing',
        markers: [{ name: 'relay', time_ms: 100 }],
      }));
    }
    const pose = engine => JSON.parse(engine.getActorPoseJson('left', '')).bones;
    const recording = recordVoxletSession(source, 'duet-with-gesture-v1');
    const live = recording.controller;
    const reply = live.act(live.observeActors().cursor, [
      { cmd: 'setActorTransform', actor_id: 'left', position: [6, 0, 0], yaw: 0, duration_ms: 480 },
      { cmd: 'playActorSequence', actor_id: 'right', clips: ['swing', 'swing'] },
    ]);
    assert.equal(reply.complete, true);
    const frames = [0, 120, 220, 140].map(dt => {
      const { events } = recording.stepObserved(dt);
      return { actors: live.observeActors().actors, events, bones: pose(source) };
    });
    assert.ok(frames[0].bones.length > 0);
    assert.notDeepEqual(frames[0].bones, frames[1].bones);
    assert.ok(frames.some(frame => frame.events.some(e => e.event === 'clipMarker' && e.name === 'relay')));
    const saved = JSON.parse(JSON.stringify(recording.finish()));
    const replay = replayVoxletSession(copy, 'duet-with-gesture-v1', saved);
    const check = createVoxletController(copy);
    for (const expected of frames) {
      const { frame, events } = replay.next().value;
      assert.ok(frame, 'sequential replay presents every recorded step');
      assert.deepEqual(events, expected.events);
      assert.deepEqual(check.observeActors().actors, expected.actors);
      assert.deepEqual(pose(copy), expected.bones);
    }
    assert.equal(replay.next().done, true);
  } finally {
    copy.free();
    source.free();
  }
});

function compareSessionJumps(source, target, load, sourceId, recording) {
  function track(engine, allowAdvance) {
    const calls = { stepObserved: 0, advanceSession: 0 };
    // Keep WASM methods bound to their native instance. Hiding one method
    // exercises the previous SDK path on the exact same runtime and bundle.
    const wrapped = new Proxy(engine, {
      get(instance, key) {
        if (!allowAdvance && key === 'advanceSession') return undefined;
        const member = instance[key];
        if (typeof member !== 'function') return member;
        if (!Object.hasOwn(calls, key)) return member.bind(instance);
        return (...args) => {
          calls[key]++;
          return member.apply(instance, args);
        };
      },
    });
    const player = createVoxletSessionPlayer(() => load(wrapped), sourceId, recording);
    const controller = createVoxletController(engine);
    return {
      calls,
      seek(time) {
        const { frame, events, timeMs } = player.seek(time);
        assert.equal(timeMs, time);
        assert.equal(frame?.timeMs, time);
        // Generations and frame IDs are local to each engine's submissions.
        const { loadGeneration, frameId, ...sample } = frame;
        const state = controller.observeActors();
        assert.equal(state.ok, true);
        const tip = JSON.parse(engine.getLiveLayersJson('left')).find(layer => layer.part === 'tip');
        return { sample, events, clock: state.timeMs, paused: state.paused, actors: state.actors, tip: tip.frameOverride };
      },
    };
  }
  const legacy = track(source, false);
  const fast = track(target, true);
  function compare(time) {
    const current = fast.seek(time);
    assert.deepEqual(current, legacy.seek(time), `seek to ${time} ms`);
    return current;
  }

  // Jump over the initial zero step, a marker, a gesture, a spring and the
  // tip override. Previewing between inputs must leave the recorded clock alone.
  const between = compare(4017);
  assert.equal(between.clock, 4000);
  assert.equal(between.tip, 1);
  assert.ok(between.events.some(e => e.event === 'ready'));
  assert.ok(between.events.some(e => e.event === 'clipMarker' && e.name === 'beat' && e.at_ms === 4000));
  assert.ok(fast.calls.advanceSession > 0);
  assert.ok(fast.calls.stepObserved < legacy.calls.stepObserved);
  compare(4033);
  compare(11_999);
  compare(12_000);
  assert.deepEqual(compare(12_000).events, []);

  // Rewind onto the edits, cross the layer release, then restart at zero.
  assert.equal(compare(4000).tip, 1);
  compare(4033);
  assert.equal(compare(4200).tip, null);
  compare(4233);
  assert.ok(compare(0).events.some(e => e.event === 'ready'));
  assert.deepEqual(compare(0).events, []);
  compare(33);
}

test('12 seconds at 30 fps preserve both poses, markers, rewind and an independent 4-second edit', async t => {
  const bytes = duet(undefined, true);
  const packets = [
    { cmd: 'setPaused', paused: true },
    { cmd: 'setClipMarkers', actor_id: 'right', clip_id: 'swing', markers: [{ name: 'beat', time_ms: 100 }] },
  ];
  const tip = { dx: 1, hidden: false };
  const sourceId = await voxletSessionSourceId(bytes, { packets, tip });
  const load = engine => {
    engine.loadVxc(bytes);
    for (const packet of packets) engine.sendPacket(JSON.stringify(packet));
    engine.setLayerOverrideJson('left', 'tip', JSON.stringify(tip));
    return engine;
  };
  const spring = initial_deg => ({ cmd: 'setActorJointSprings', joints: [
    { bone_id: 'bar', axis: [0, 0, 2], rest_deg: 0, initial_deg, max_deg: 30, frequency_hz: 2, damping_ratio: 0.35 },
  ] });
  const source = mod.WasmVoxletEngine.createHeadless();
  const target = mod.WasmVoxletEngine.createHeadless();
  try {
    const session = recordVoxletSession(load(source), sourceId);
    const live = session.controller;
    const reply = live.act(live.observeActors().cursor, [
      { cmd: 'setActorTransform', actor_id: 'left', position: [-3, 0, 0], yaw: 0, duration_ms: 480 },
      { cmd: 'playActorSequence', actor_id: 'right', clips: Array(42).fill('swing'), priority: 1 },
    ]);
    assert.equal(reply.complete, true);
    const edit = spec => {
      const reply = session.edit('left', spec);
      assert.equal(reply.ok, true, JSON.stringify(reply));
      return reply.edit;
    };
    const times = sampleTimes(12_000, 30);
    const expected = [];
    let elapsed = 0;
    for (const { time } of times) {
      let { frame, events } = session.stepObserved(time - elapsed);
      elapsed = time;
      if (time === 4000 || time === 4200) {
        if (time === 4000) {
          assert.equal(edit({ cmd: 'setActorPoseLayers', layers: [
            { root_bone_id: 'bar', clip_id: 'swing', weight: 0.75 },
          ] }).layers[0].start_ms, time);
          assert.equal(edit(spring(20)).joints[0].start_ms, time);
        }
        const before = live.observeActors().cursor;
        edit({ cmd: 'setLayerFrame', part: 'tip', frame: time === 4000 ? 1 : null });
        assert.notEqual(live.observeActors().cursor, before);
        const layer = JSON.parse(source.getLiveLayersJson('left')).find(l => l.part === 'tip');
        assert.deepEqual([layer.dx, layer.hiddenOverride, layer.frameOverride], [1, false, time === 4000 ? 1 : null]);
        const draw = session.stepObserved(0);
        frame = draw.frame;
        events.push(...draw.events);
      }
      assert.equal(frame.timeMs, time);
      assert.equal(frame.headless, true);
      assert.ok(frame.actors.every(a => a.bones.length === 2));
      expected.push({ actors: frame.actors, cast: live.observeActors().actors, events });
    }
    const end = session.stepObserved(12_000 - elapsed);
    const json = JSON.stringify(session.finish());
    const original = JSON.parse(json);
    assert.equal(original.version, 2);
    assert.deepEqual(voxletSessionFrames(original, 30), times);
    assert.equal(expected.length, 360);
    const beats = expected.flatMap(f => f.events).filter(e => e.event === 'clipMarker' && e.name === 'beat');
    assert.ok(beats.some(e => e.at_ms === 4000 && e.actor_id === 'right'));

    const player = createVoxletSessionPlayer(() => load(target), sourceId, original);
    const viewer = createVoxletController(target);
    for (const [i, { time }] of times.entries()) {
      const sample = player.seek(time);
      assert.equal(sample.frame.timeMs, time);
      assert.deepEqual(sample.frame.actors, expected[i].actors);
      assert.deepEqual(sample.events, expected[i].events);
      assert.deepEqual(viewer.observeActors().actors, expected[i].cast);
    }
    const final = player.seek(12_000);
    assert.deepEqual(final.frame.actors, end.frame.actors);
    assert.deepEqual(final.events, end.events);

    const start = performance.now();
    const rewind = player.seek(4000);
    const ms = performance.now() - start;
    assert.deepEqual(rewind.frame.actors, expected[120].actors);
    assert.deepEqual(rewind.events, expected.slice(0, 121).flatMap(f => f.events));
    assert.deepEqual(viewer.observeActors().actors, expected[120].cast);
    const cursor = viewer.observeActors().cursor;
    const intermediate = player.seek(4017);
    assert.equal(intermediate.frame.timeMs, 4017);
    assert.equal(intermediate.frame.preview, true);
    assert.deepEqual(intermediate.events, []);
    createVoxletSessionPlayer(() => load(source), sourceId, original).seek(4000);
    assert.deepEqual(intermediate.frame.actors, stepObserved(source, 17).frame.actors);
    assert.equal(viewer.observeActors().cursor, cursor);
    const next = player.seek(4033);
    assert.deepEqual(next.frame.actors, expected[121].actors);
    assert.deepEqual(next.events, expected[121].events);

    const release = original.entries.find(e => e.op === 'host' && e.edit.cmd === 'setActorJointSprings');
    const copy = await editVoxletSession(load(target), sourceId, original, release.seq, {
      op: 'host', actorId: 'left', edit: spring(-20),
    });
    assert.equal(JSON.stringify(original), json);
    const revised = createVoxletSessionPlayer(() => load(target), sourceId, copy).seek(4000);
    const bones = (frame, id) => frame.actors.find(a => a.id === id).bones;
    assert.notDeepEqual(bones(revised.frame, 'left'), bones(rewind.frame, 'left'));
    assert.deepEqual(bones(revised.frame, 'right'), bones(rewind.frame, 'right'));
    assert.deepEqual(revised.events, rewind.events);
    const restored = createVoxletSessionPlayer(() => load(target), sourceId, original).seek(4000);
    assert.deepEqual(restored.frame.actors, rewind.frame.actors);
    assert.deepEqual(restored.events, rewind.events);
    compareSessionJumps(source, target, load, sourceId, original);
    t.diagnostic(`Headless WASM duet · 360 samples · ${beats.length} beats · ${Buffer.byteLength(json)} bytes · load + replay to 4000 ms in ${ms.toFixed(2)} ms`);
  } finally {
    source.free();
    target.free();
  }
});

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
