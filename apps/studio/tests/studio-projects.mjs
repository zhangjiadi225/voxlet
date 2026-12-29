import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { unzipSync, zipSync, strFromU8, strToU8 } from 'fflate';
import { packProject, unpackProject } from '../src/features/projects/archive.ts';
import { playbackClock, sampleTimes } from '../src/playback/clock.ts';
import { changePair, checkPalette, replacePalette, samePalette } from '../src/playback/palette.ts';
import {
  equipmentPackets, readEquipment, readOverrides, replaceEquipment,
} from '../src/playback/equipment.ts';
import { assertApplied, captureScene, captureView, drawingSceneTime, scenePackets } from '../src/playback/scene.ts';
import { collectProject, resolveAsset, sourceOf } from '../src/features/projects/sources.ts';
import { eventPacket, parseStoryboard, sparkParams, standaloneEvents, EMPTY_STORYBOARD } from '../src/playback/storyboard.ts';
import { problemText } from '../src/shared/problem.ts';
import { changeDestination, particleSegment, reuseBoard, reuseParticleEffect } from '../src/features/projects/reuse.ts';
import { appendEffect, effectDefaults, lookbookChoices, makeEffect, supportsRoles } from '../src/features/projects/templates.ts';
import { canExportTrack, frameAlpha, outsideParticleLifetime, transparentPass } from '../src/features/projects/sequence.ts';
import { framing } from '../src/playback/framing.ts';
import { hiddenLayerFrame, validateProject } from '../src/features/projects/performance.ts';
import { COSTUME_LOOKS, EFFECTS } from '../src/registries/showcaseRegistry.ts';

const palettes = [
  [[1, 6], [2, 7], [3, 8], [4, 9]],
  [[1, 12], [2, 9], [3, 10], [4, 5]],
  [[2, 11], [3, 12], [6, 13], [7, 14]],
];
const camera = { target: [1, 0, 16], pitch_rad: 0, yaw_rad: 0, ortho_height_voxels: 40 };
const meta = {
  camera, bundleId: 'demo', loadGeneration: 3, actorId: 'robot',
  clips: COSTUME_LOOKS.map((look, i) => ({ id: look.clip, durationMs: [1200, 1100, 1800][i] })),
  sockets: ['head_top', 'hand_r', 'back'].map(id => ({
    id, activePartId: id === 'head_top' ? 'crown' : null, explicit: false,
    options: COSTUME_LOOKS.flatMap(look => look.equipment[id] ? [{ id: look.equipment[id] }] : []),
  })),
  sceneStats: { bricks: 1 }, resolvedParams: [
    { id: 'a', source: 'host_override', value: 0.25 },
    { id: 'b', source: 'action_track', value: 0.75 },
    { id: 'c', source: 'default', value: 0.6 },
  ],
};
meta.actors = [{ id: meta.actorId, clips: meta.clips }];
const scene = {
  camera, actor: 'robot', clip: 'working', time: 0, params: {}, layers: {}, equipment: {},
  night: 0, upscale: 1, secondary: false,
  transition: { p1x: 0, p1y: 0.5, p2x: 0.5, p2y: 1, duration_ms: 480, subframe_smooth: false, clip_morph: false, arc_strength: 0.5 },
  style: { transparent_bg: false, sprite_lighting: 0.6, dof_strength: 0, parallax_strength: 0 },
  surface: { outline: null, lod_bias: 1, use_compute_skin: false },
};
const primary = {
  id: 'robot', bytes: new Uint8Array([86, 88, 67, 49, 6, 0]), category: '3d-voxel', label: 'Keeper', notice: 'MIT', upscale: 1,
};
const target = { ...primary, id: 'new', label: 'Runner' };
const effect = id => {
  const { color, duration } = EFFECTS.find(e => e.id === id);
  return makeEffect({ effect: id, color, duration, target: target.id }, meta, EMPTY_STORYBOARD);
};
const project = { title: '副本', primary, scene, board: effect('evolve'), targets: [target] };

test('scrubbing a phase-shifted drawing uses its first reachable scene time', () => {
  const focused = { ...meta, actors: [{ id: meta.actorId, phaseMs: 150 }] };
  const at = (loopMode, ms) => drawingSceneTime(focused, { durationMs: 500, loopMode }, ms);
  assert.equal(at('Loop', 275), 125);
  assert.equal(at('Loop', 75), 425);
  assert.equal(at('PingPong', 75), 775);
  assert.equal(at('Once', 75), 0);
});

test('project clocks reject unsafe or unplayable values before export', async () => {
  for (const [timeMs, scale] of [[-1, 1], [2 ** 53, 1], [0, 0], [0, -7]]) {
    const timeline = { timeMs, scale, tour: false };
    await assert.rejects(packProject({ ...project, scene: { ...scene, timeline } }, 'local'), /time|speed/);
  }
});

test('standalone exports bind the selected actor until the morph, preserving explicit and broadcast targets', () => {
  const clip = actor_id => ({ time_ms: 0, event: { kind: 'play_clip', actor_id, clip_id: 'idle' } });
  const morph = project.board.events.find(c => c.event.kind === 'cross_form_morph');
  const events = [clip(''), clip('*'), clip('first'), morph, { ...clip(''), time_ms: morph.time_ms + 500 }];
  const portable = standaloneEvents(events, 'second');
  assert.deepEqual(portable.map(c => c.event.actor_id), ['second', '*', 'first', undefined, '']);
  assert.equal(events[0].event.actor_id, '');
  assert.equal(eventPacket(portable[4].event, 'destination').actor_id, 'destination');
});

// Freeze the baseline archive layout independently of packProject and current
// defaults. This exercises the archive reader. The CLI separately decodes real VXC bytes.
test('opens the baseline project layout and preserves the selected actor and drawing', async () => {
  const json = value => strToU8(JSON.stringify(value));
  const hash = data => createHash('sha256').update(data).digest('hex');
  const asset = new Uint8Array([86, 88, 67, 49, 6, 0]);
  const board = json({ id: 'idle', title: 'Idle', fps: 30, duration_ms: 2400, aspect: 'square1x1',
    transparent_bg: false, events: [] });
  const drawing = json({ cast: { id: 'duet' }, documents: { base: { source: { schema_version: 5 }, policy: {} } } });
  const manifest = {
    kind: 'voxlet-studio', version: 3, title: 'Couriers', storyboardSha256: hash(board),
    sources: [{ id: 'source-0', path: 'assets/0.vxc', sha256: hash(asset),
      drawing: { path: 'sources/0.json', sha256: hash(drawing) },
      label: 'Letter', category: '2.5d-layer', notice: 'MIT', upscale: 1, localOnly: false }],
    scene: {
      actor: 'pip', actors: {
        alba: { clip: 'idle', time: 120, params: {}, layers: {}, equipment: {} },
        pip: { clip: 'express', time: 40, params: {}, layers: {}, equipment: { hat: null } },
      },
      camera: { target: [1, 0, 16], pitch_rad: 0, yaw_rad: 0, ortho_height_voxels: 40 },
      night: 0, upscale: 1, secondary: false, fitFrame: false,
      transition: { p1x: 0, p1y: 0, p2x: 1, p2y: 1, duration_ms: 480, subframe_smooth: false, clip_morph: false, arc_strength: 0.5 },
      style: { transparent_bg: false, sprite_lighting: 0.6, dof_strength: 0, parallax_strength: 0 },
      surface: { outline: null, lod_bias: 1, use_compute_skin: false },
    },
  };
  const archive = zipSync({
    'project.json': json(manifest), 'storyboard.json': board,
    'assets/0.vxc': asset, 'sources/0.json': drawing,
  }, { level: 0 });
  const opened = await unpackProject(new Blob([archive]));
  assert.equal(opened.scene.actor, 'pip');
  assert.equal(opened.scene.clip, 'express');
  assert.equal(opened.scene.equipment.hat, null);
  assert.equal(opened.scene.actors.alba.time, 120);
  assert.equal(opened.primary.hasParallax, true);
  assert.deepEqual(opened.primary.drawing, JSON.parse(strFromU8(drawing)));
});

test('a single-actor project can gain a second actor without overwriting the original or accepting partial casts', async () => {
  const original = await packProject(project, 'local');
  const next = await unpackProject(original);
  next.scene.actors = {
    companion: { clip: null, time: 0, params: { tilt: 0.25 }, equipment: { hat: null },
      layers: { head: { dx: 4, dy: 0, angle: 0, scale: 1, hidden: false } } },
  };
  const copy = await packProject(next, 'local');
  const files = unzipSync(new Uint8Array(await copy.arrayBuffer()));
  const manifest = JSON.parse(strFromU8(files['project.json']));
  assert.equal(manifest.version, 3);
  assert.equal(manifest.scene.actors.robot.clip, 'working');
  assert.equal(manifest.scene.clip, undefined);
  assert.equal((await unpackProject(original)).scene.actors, undefined);
  const restored = await unpackProject(copy);
  assert.equal(restored.scene.actors.companion.layers.head.hidden, false);
  assert.deepEqual(restored.scene.actors.companion.equipment, { hat: null });
  assert.deepEqual(restored.scene.actors.companion.params, { tilt: 0.25 });
  for (const change of [
    m => { m.version = 1; },
    m => { delete m.scene.actors.robot; },
    m => { m.scene.actors.companion.layers.head.frame = -1; },
    m => { m.scene.actors['*'] = m.scene.actors.robot; },
  ]) {
    const draft = structuredClone(manifest);
    change(draft);
    const bad = { ...files, 'project.json': strToU8(JSON.stringify(draft)) };
    await assert.rejects(unpackProject(new Blob([zipSync(bad, { level: 0 })])), /version|actor|frame/);
  }
  next.scene.actors.robot = next.scene.actors.companion;
  await assert.rejects(packProject(next, 'local'), /actor binding/);
});

test('material changes preserve authored pairs, reject invalid slots and confirm only the selected actor', () => {
  const slots = Array.from({ length: 18 }, (_, i) => ({ index: i + 1, used: i !== 17 }));
  const palette = { slots, defaults: [[1, 3], [2, 4]], overrides: [] };
  const changed = changePair(palette, 1, 18);
  assert.deepEqual(changed, [[2, 4], [1, 18]]);
  assert.deepEqual(changePair({ ...palette, overrides: changed }, 1, 3), []);
  assert.deepEqual(changePair(palette, 2, 2), [[1, 3], [2, 2]]);
  assert.equal(samePalette(changed, [[1, 18], [2, 4]]), true);
  for (const remap of palettes) checkPalette(slots, remap);
  for (const invalid of [[[18, 1]], [[1, 20]], [[1, 1], [1, 2]], [...palettes[0], [5, 6]]])
    assert.throws(() => checkPalette(slots, invalid));
  const subject = { ...meta, materialPalette: palette };
  let current = subject;
  const packets = [];
  const stage = { getInspectionMeta: () => current, sendPacket: p => {
    packets.push(p);
    current = { ...current, materialPalette: { ...palette, overrides: p.remap } };
  } };
  assert.throws(() => replacePalette(stage, { ...subject, actorId: 'other' }, changed), /changed/);
  assert.deepEqual(replacePalette(stage, subject, changed), []);
  assert.deepEqual(packets, [{ cmd: 'setActorPalette', actor_id: 'robot', remap: changed }]);
  assert.deepEqual(replacePalette(stage, subject, []), changed);
  stage.sendPacket = () => {};
  assert.throws(() => replacePalette(stage, subject, changed), /not applied/);
});

test('project reopens four material pairs, validates the asset and still accepts an older uncolored project', async () => {
  const slots = Array.from({ length: 18 }, (_, i) => ({ index: i + 1, used: true }));
  const overrides = palettes[0];
  const colored = { ...meta, materialPalette: { slots, defaults: [], overrides } };
  const captured = captureScene({
    getInspectionMeta: () => colored, getLiveLayers: () => [],
    getPlaybackTelemetry: () => ({ ...meta, clockClipId: 'working', paused: false }),
  }, colored, scene);
  const reopened = await unpackProject(await packProject({ ...project, scene: captured }, 'share'));
  assert.deepEqual(reopened.scene.palette, overrides);
  assertApplied(reopened.scene, colored);
  assert.throws(() => assertApplied(reopened.scene, meta), /Material/);
  assert.throws(() => scenePackets(reopened.scene, meta), /material/);
  const uncolored = { ...colored, materialPalette: { ...colored.materialPalette, overrides: [] } };
  assert.deepEqual(scenePackets(reopened.scene, uncolored).find(p => p.cmd === 'setActorPalette')?.remap, overrides);
  const legacy = await unpackProject(await packProject(project, 'share'));
  assert.equal(legacy.scene.palette, undefined);
  assert.deepEqual(scenePackets(legacy.scene, colored).find(p => p.cmd === 'setActorPalette')?.remap, []);
  assert.ok(!scenePackets(legacy.scene, meta).some(p => p.cmd === 'setActorPalette'));
});

test('inherited defaults, explicit detach and explicit default are three different socket states', () => {
  assert.deepEqual(readEquipment(meta), {});
  assert.deepEqual(readOverrides(meta), { a: 0.25 });
  assert.equal(equipmentPackets(meta, { head_top: 'crown' }).length, 1);
  const detached = structuredClone(meta);
  Object.assign(detached.sockets[0], { explicit: true, activePartId: null });
  assert.deepEqual(readEquipment(detached), { head_top: null });
  assert.equal(equipmentPackets(detached, {})[0].cmd, 'clearSocketPart');
  assert.deepEqual(equipmentPackets(meta, { head_top: null })[0], {
    cmd: 'setSocketPart', actor_id: 'robot', socket_id: 'head_top', part_id: null,
  });
});

test('unknown bindings fail before writes, partial responses roll back and stale actors never receive rollback', () => {
  let state = meta;
  const writes = [];
  const stage = { getInspectionMeta: () => state, sendPackets: packets => {
    writes.push(packets);
    state = structuredClone(state);
    Object.assign(state.sockets[0], { explicit: true, activePartId: 'crown' });
  } };
  assert.throws(() => replaceEquipment(stage, meta, { head_top: null, unknown: 'hat' }), /unknown/);
  assert.throws(() => replaceEquipment(stage, meta, { head_top: 'unsupported' }), /unsupported/);
  assert.throws(() => replaceEquipment(stage, { ...meta, loadGeneration: 1 }, {}), /changed/);
  assert.equal(writes.length, 0);
  assert.throws(() => replaceEquipment(stage, meta, COSTUME_LOOKS[1].equipment), /not applied/);
  assert.equal(writes.length, 2);
  assert.equal(writes[1][0].cmd, 'clearSocketPart');
  state = meta;
  stage.sendPackets = packets => { writes.push(packets); state = { ...state, actorId: 'other' }; };
  assert.throws(() => replaceEquipment(stage, meta, COSTUME_LOOKS[0].equipment), /changed/);
  assert.equal(writes.length, 3);
});

test('local color reads one pose and keeps the seek clock separate from the sampled drawing', () => {
  const clock = { actorId: 'robot', loadGeneration: 3, clockClipId: 'working', paused: true,
    clipClockMs: 0, sampledTimeMs: 1200, requestedTimeMs: 2400.9 };
  let reads = 0;
  const stage = {
    getInspectionMeta: () => meta, getLiveLayers: () => [],
    getPlaybackTelemetry: () => { reads++; return clock; },
  };
  const held = captureView(stage, meta, scene);
  assert.equal(reads, 1);
  assert.equal(held.cursorTime, 1200);
  assert.equal(held.scene.time, 2400);
  assert.equal(scenePackets(held.scene, meta).find(p => p.cmd === 'seekActorTimeMs').time_ms, 2400);
  Object.assign(clock, { sampledTimeMs: 900, requestedTimeMs: 1500, clipClockMs: 300 });
  const returning = captureView(stage, meta, scene);
  assert.equal(returning.cursorTime, 900);
  assert.equal(returning.scene.time, 1500);
  clock.paused = false;
  const playing = captureView(stage, meta, scene);
  assert.equal(playing.cursorTime, 900);
  assert.equal(playing.scene.time, 0);
});

test('capture pins only paused time, never promotes animated layers or track values to overrides', () => {
  const telemetry = { actorId: 'robot', loadGeneration: 3, clockClipId: 'working', clipClockMs: 123.9, paused: true };
  const stage = {
    getInspectionMeta: () => meta, getPlaybackTelemetry: () => telemetry,
    getLiveLayers: () => [{ part: 'arm', dx: 4, dy: 0, angle: 0, scale: 1, frame: 6, frameOverride: null, hiddenOverride: false }],
  };
  const captured = captureScene(stage, meta, scene);
  assert.equal(captured.layers.arm.frame, undefined);
  assert.equal(captured.layers.arm.hidden, false);
  assert.equal(captured.time, 123);
  assert.deepEqual(captured.params, { a: 0.25 });
  assert.equal(scenePackets(captured, meta).filter(p => p.cmd === 'setAgentParam').length, 1);
  telemetry.paused = false;
  assert.equal(captureScene(stage, meta, scene).time, 0);
  telemetry.loadGeneration = 2;
  assert.throws(() => captureScene(stage, meta, scene));
});

test('templates produce independent editable cues, stable same-tick order and portable targeting', () => {
  const roles = effect('roles');
  assert.equal(roles.events.length, 15);
  assert.deepEqual(roles.events.filter(c => c.event.kind === 'play_clip').map(c => c.time_ms), [0, 1200, 2300]);
  assert.deepEqual(roles.events.slice(0, 5).map(c => c.event.kind),
    ['set_socket_part', 'set_socket_part', 'set_socket_part', 'play_clip', 'spawn_particle_burst']);
  assert.equal(supportsRoles({ ...meta, clips: [] }), false);
  assert.equal(supportsRoles({ ...meta, sockets: [] }), false);
  const burst = effect('sparks');
  assert.deepEqual(burst.events[0].event.origin, [1, -10, 16]);
  const combined = appendEffect(roles, burst, 500);
  combined.events[0].event.part_id = 'personal';
  assert.equal(roles.events[0].event.part_id, null);
  assert.equal(burst.events[0].time_ms, 0);
  assert.equal(combined.events[5].time_ms, 500);
  assert.equal(effect('fountain').events.at(-1).event.enabled, false);
  assert.equal(effect('reform').events.at(-1).event.amount, 0);
  const single = transparentPass(project, project.board.events.findIndex(c => c.event.kind === 'spawn_particle_burst'));
  assert.equal(single.board.events.length, 1);
  assert.equal(single.board.events[0].time_ms, 0);
  assert.equal(single.board.transparent_bg, true);
  assert.equal(project.board.transparent_bg, false);
});

test('invalid cue paths, forged commands, non-finite data and missing frame channels are checked before dispatch', () => {
  const parse = event => parseStoryboard({ events: [{ time_ms: 10, event }] }).events[0].event;
  for (const e of [{ kind: 'unknown' }, { kind: 'night_blend', value: Infinity },
    { kind: 'spawn_particle_burst', ...sparkParams(), count: 10, color_rgba: [0, 4, 0] },
    { kind: 'set_particle_emitter', ...sparkParams(), rate: 50, enabled: 'true' }]) {
    assert.throws(() => parse(e), /#1/);
  }
  const raw = { kind: 'spawn_particle_burst', ...sparkParams(), count: 12, cmd: 'seekTimeMs', time_ms: 99 };
  assert.equal(eventPacket(parse(raw), 'a').cmd, 'spawnParticleBurst');
  assert.ok(!('time_ms' in parse(raw)));
  assert.throws(() => parseStoryboard({ fps: 61, events: [] }));
  assert.throws(() => resolveAsset([primary, { ...primary, id: 'second' }], primary.label), /Ambiguous/);
  assert.throws(() => resolveAsset([primary], 'https://invalid.example/asset.vxc'), /Missing/);
});

test('all packet cues translate while morph remains an asset operation', () => {
  const actors = { actor_id: '' };
  const cues = [
    { kind: 'play_clip', ...actors, clip_id: 'idle' }, { kind: 'camera_preset', id: 'top' },
    { kind: 'night_blend', value: 1 }, { kind: 'pixel_upscale', upscale: 2 },
    { kind: 'agent_state', ...actors, state: 'thinking' }, { kind: 'speech_bubble', ...actors, duration_ms: 1000, text: 'hi' },
    { kind: 'trigger_shatter' }, { kind: 'trigger_implode' }, { kind: 'set_shatter', amount: 0.7 },
    { kind: 'set_socket_part', ...actors, socket_id: 'back' },
    { kind: 'spawn_particle_burst', ...sparkParams(), count: 6 },
    { kind: 'set_particle_emitter', ...sparkParams(), enabled: true, rate: 12 },
    { kind: 'set_render_style', transparent_bg: false }, { kind: 'set_emotion', ...actors, emotion: 'love', intensity: 1 },
    { kind: 'play_actor_particles', ...actors, motion: 'eclipse', duration_ms: 9000 },
  ];
  const board = parseStoryboard({ events: cues.map(event => ({ time_ms: 0, event })) });
  const packets = board.events.map(c => eventPacket(c.event, 'hero'));
  assert.equal(new Set(packets.map(p => p.cmd)).size, 15);
  assert.equal(packets[0].actor_id, 'hero');
  assert.equal(packets[9].part_id, null);
  assert.equal(packets[12].parallax_strength, 0);
  assert.deepEqual(packets.at(-1), { cmd: 'playActorParticles', actor_id: 'hero', motion: 'eclipse', duration_ms: 9000 });
});

test('actor particle cues validate the preset and duration before dispatch', () => {
  const cue = { kind: 'play_actor_particles', actor_id: '*', motion: 'transit', duration_ms: 8000 };
  const read = opts => parseStoryboard({ events: [{ time_ms: 0, event: { ...cue, ...opts } }] }).events[0].event;
  assert.equal(eventPacket(read({}), 'hero').actor_id, '*');
  assert.throws(() => read({ motion: 'unknown' }), /motion/);
  assert.throws(() => read({ duration_ms: 0 }), /duration_ms/);
  assert.throws(() => read({ duration_ms: 0.25 }), /duration_ms/);
});

test('integer frame times preserve a 760 ms clip and do not drift at 30 fps', () => {
  const frames = sampleTimes(760, 20);
  assert.equal(frames.length, 16);
  assert.deepEqual(frames.at(-1), { time: 750, duration: 10 });
  assert.equal(frames.reduce((n, f) => n + f.duration, 0), 760);
  assert.deepEqual(sampleTimes(1010, 30).filter((_, i) => i < 4 || i === 30).map(f => f.time), [0, 33, 66, 100, 1000]);
});

test('a cue between samples runs once, before its next sample, with zero-time evaluation for each group', () => {
  const calls = [];
  const events = [0, 75, 75, 100].map((time_ms, i) => ({ time_ms, i }));
  const render = playbackClock(events, dt => calls.push(dt), item => calls.push('cue' + item.i));
  for (const time of [0, 0, 50, 100, 100]) render(time);
  assert.deepEqual(calls, ['cue0', 0, 50, 25, 'cue1', 'cue2', 0, 25, 'cue3', 0]);
  assert.throws(() => render(99));
});

test('25 and 50 fps advance the old state up to the hit before scheduling its delayed appearance', () => {
  for (const fps of [25, 50]) for (const delay of [0, 960]) {
    let time = 0;
    let remaining = null;
    const hits = [];
    const render = playbackClock([{ time_ms: 2560 + delay }], dt => {
      time += dt;
      if (remaining != null) remaining -= dt;
    }, () => { hits.push(time); remaining = 1840; });
    const shown = sampleTimes(5700, fps).find(frame => {
      render(frame.time);
      return remaining != null && remaining <= 0;
    });
    assert.equal(shown.time, 4400 + delay);
    assert.deepEqual(hits, [2560 + delay]);
  }
});

test('resolves a registered target once, refuses a direct URL and aborts stale imports', async () => {
  const local = { ...target, bundleBytes: primary.bytes, bundleUrl: 'blob:test' };
  const sequence = structuredClone(project.board);
  sequence.events[0].event.target_bundle_path = 'blob:test';
  const controller = new AbortController();
  const captured = await collectProject('Test', scene, primary, sequence, [local], controller.signal);
  assert.equal(captured.board.events[0].event.target_bundle_path, target.id);
  assert.equal(captured.targets[0].bytes, primary.bytes);
  assert.ok(!('bundleUrl' in captured.targets[0]));
  await assert.rejects(collectProject('Test', scene, primary, sequence, [], controller.signal), /#1/);
  controller.abort();
  await assert.rejects(collectProject('Test', scene, primary, sequence, [local], controller.signal), /aborted/);
});

test('self-contained project keeps explicit empty slots and only unique binaries, no URLs', async () => {
  const input = structuredClone(project);
  input.scene.equipment = { hand_r: null, back: 'wings' };
  input.scene.layers = { torso: { dx: 4, dy: 1, scale: 1, angle: 0, hidden: false } };
  input.primary.bundleUrl = 'blob:never-save-me';
  const archive = await packProject(input, 'share');
  const files = unzipSync(new Uint8Array(await archive.arrayBuffer()));
  assert.deepEqual(Object.keys(files).sort(), ['assets/0.vxc', 'project.json', 'storyboard.json']);
  assert.doesNotMatch(strFromU8(files['project.json']), /blob:/);
  const restored = await unpackProject(archive);
  assert.equal(restored.title, input.title);
  assert.deepEqual(restored.scene.equipment, input.scene.equipment);
  assert.equal(restored.scene.layers.torso.hidden, false);
  assert.equal(restored.primary.bytes, restored.targets[0].bytes);
  assert.equal(restored.board.events[0].event.target_bundle_path, restored.targets[0].id);
  assert.equal(input.board.events[0].event.target_bundle_path, target.id);
});

test('Studio reopens both sprite types as 2D while preserving parallax and scene settings', async () => {
  const input = structuredClone(project);
  input.primary = sourceOf({ ...primary, category: '2d-sprite', hasParallax: true }, primary.bytes);
  input.targets[0].category = '2d-sprite';
  input.scene.style.parallax_strength = 0.18;
  input.scene.fitFrame = false;
  const archive = await packProject(input, 'local');
  const files = unzipSync(new Uint8Array(await archive.arrayBuffer()));
  const manifest = JSON.parse(strFromU8(files['project.json']));
  assert.deepEqual(manifest.sources.map(source => source.category), ['2.5d-layer', '2d-sprite']);
  const restored = await unpackProject(archive);
  assert.equal(restored.primary.category, '2d-sprite');
  assert.equal(restored.primary.hasParallax, true);
  assert.equal(restored.targets[0].category, '2d-sprite');
  assert.equal(restored.targets[0].hasParallax, false);
  assert.equal(restored.scene.style.parallax_strength, 0.18);
  assert.equal(restored.scene.fitFrame, false);
});

test('preserves local-only provenance through reopening and blocks sharing any restricted dependency', async () => {
  const restricted = { ...project, targets: [{ ...target, localOnly: true }] };
  await assert.rejects(packProject(restricted, 'share'), /Local only/);
  const local = await unpackProject(await packProject(restricted, 'local'));
  await assert.rejects(packProject(local, 'share'), /Local only/);
});

test('project archive rejects unexpected names, unsupported versions, altered data and missing dependencies', async () => {
  const raw = new Uint8Array(await (await packProject(project, 'share')).arrayBuffer());
  const corrupt = async (change, error) => {
    const files = unzipSync(raw);
    const info = JSON.parse(strFromU8(files['project.json']));
    change(files, info);
    files['project.json'] = strToU8(JSON.stringify(info));
    await assert.rejects(unpackProject(new Blob([zipSync(files, { level: 0 })])), error);
  };
  await corrupt(f => { f['../outside'] = new Uint8Array(); }, /Invalid ZIP/);
  await corrupt((_, m) => { m.version = 5; }, /version/);
  await corrupt((_, m) => { m.sources[0].path = 'https://invalid.example/a.vxc'; }, /Invalid source/);
  await corrupt((_, m) => { m.sources[1].id = m.sources[0].id; }, /Invalid source/);
  await corrupt((_, m) => { m.scene.actors.robot.layers = []; }, /layers/);
  for (const palette of [null, [[0, 1]], [[1, 256]], [[1, 2], [1, 3]], [[1, 2, 3]], [[1, 1.5]]])
    await corrupt((_, m) => { m.scene.actors.robot.palette = palette; }, /material/);
  await corrupt((_, m) => { m.scene.camera.target[0] = null; }, /target/);
  await corrupt(f => { f['assets/0.vxc'][4]++; }, /checksum/);
  await corrupt(f => { delete f['assets/0.vxc']; }, /Invalid source/);
  await corrupt(f => { f['storyboard.json'][2]++; }, /checksum/);
  await assert.rejects(unpackProject(new Blob([raw.slice(0, 40)])));
});

test('preflight checks decoded actors, clips, socket bindings and overlapping morphs and frees its inspector', () => {
  let closed = 0;
  const mod = { WasmVoxletEngine: { createHeadless: () => ({
    loadVxc() {}, sendPacket() {}, getInspectionMetaJson: () => JSON.stringify(meta),
    free: () => { closed++; },
  }) } };
  const verify = board => validateProject(mod, { ...project, board });
  const extra = (event, time_ms) => ({ ...project.board, events: [...project.board.events, { event, time_ms }] });
  verify(project.board);
  for (const event of [
    { kind: 'set_socket_part', actor_id: 'robot', socket_id: 'tail', part_id: null },
    { kind: 'play_clip', actor_id: 'robot', clip_id: 'missing' },
    { kind: 'set_emotion', actor_id: 'ghost', emotion: 'love', intensity: 1 },
    { kind: 'camera_preset', id: 'missing' },
  ]) assert.throws(() => verify(extra(event, 1300)), /#3/);
  assert.throws(() => verify(extra(project.board.events[0].event, 850)), /Overlapping/);
  assert.throws(() => verify(extra({ kind: 'play_clip', actor_id: '', clip_id: 'working' }, 850)), /1200 ms/);
  assert.equal(closed, 7);
});

test('a saved effect fills the example controls without regenerating its edited cues', () => {
  const board = effect('evolve');
  board.events.at(-1).event.color_rgba = [7, 8, 9, 255];
  board.events.at(-1).event.count = 246;
  board.duration_ms = 3200;
  const saved = structuredClone(board);
  assert.deepEqual(effectDefaults(board, 'another'), {
    effect: 'evolve', color: '#070809', duration: 3200, target: target.id,
  });
  assert.deepEqual(board, saved);
  assert.equal(effectDefaults(effect('roles'), 'imported').effect, 'roles');
  assert.throws(() => makeEffect({ effect: 'reform', color: '#ff80ff', duration: 500 }, meta, board), /2800/);
});

test('reuse rebinds the primary actor and particle coordinates without changing the subject, attachment or destination', () => {
  const next = { ...project, primary: { ...primary, id: 'fox' }, board: { ...EMPTY_STORYBOARD, aspect: 'portrait9x16' },
    scene: { ...scene, actor: 'fox-body', camera: { ...camera, target: [3, 7, 10], ortho_height_voxels: 80 } } };
  const roles = effect('roles');
  const source = { ...project, board: appendEffect(roles, project.board, 4100) };
  const original = structuredClone(source);
  const copied = reuseBoard(source, next);
  assert.equal(copied.events[0].event.actor_id, 'fox-body');
  assert.equal(copied.events[2].event.part_id, 'jetpack');
  assert.deepEqual(copied.events[4].event.origin, [3, -13, 10]);
  assert.equal(copied.events[4].event.size, roles.events[4].event.size * 2);
  assert.equal(copied.events[4].event.lifetime_sec, roles.events[4].event.lifetime_sec);
  assert.equal(copied.aspect, 'portrait9x16');
  assert.equal(copied.events.at(-2).event.target_bundle_path, target.id);
  assert.deepEqual(copied.events.at(-1), source.board.events.at(-1));
  assert.deepEqual(source, original);
  assert.throws(() => reuseBoard({ ...project, board: EMPTY_STORYBOARD }, next), /No cues/);
});

test('track sources never pass as explicit numeric overrides and f32 round-trips survive JSON', () => {
  const params = [{ id: 'a', source: 'host_override', value: 0.1 }];
  const saved = { ...scene, params: { a: 0.1 } };
  assert.doesNotThrow(() => assertApplied(saved, { ...meta, resolvedParams: params }));
  assert.throws(() => assertApplied(saved, { ...meta, resolvedParams: [{ ...params[0], source: 'action_track' }] }), /a/);
  assert.throws(() => parseStoryboard({ events: [{ time_ms: 20, event: { kind: 'trigger_shatter' } }], duration_ms: 20 }), /time_ms/);
  assert.throws(() => parseStoryboard({ events: [{ time_ms: 0, event: {
    kind: 'set_render_style', transparent_bg: true, dof_strength: 2,
  } }] }), /dof_strength/);
});

test('the lookbook uses registered options and can address all 27 outfits without touching the actor', () => {
  const looks = lookbookChoices(COSTUME_LOOKS);
  assert.equal(looks.length, 27);
  assert.equal(new Set(looks.map(x => JSON.stringify(x))).size, 27);
  assert.deepEqual(looks[0], { head_top: null, hand_r: null, back: null });
  assert.deepEqual(lookbookChoices(COSTUME_LOOKS.slice(1)), []);
  for (const look of looks) assert.equal(equipmentPackets(meta, look).length, 3);
  for (const look of COSTUME_LOOKS) assert.ok(looks.some(row => JSON.stringify(row) === JSON.stringify(look.equipment)));
  assert.deepEqual(readEquipment(meta), {});
  assert.throws(() => equipmentPackets(meta, { missing: null }), error =>
    problemText(error, 'zh').includes('没有挂点「missing」'));
  const legacy = { ...meta, sockets: [{ ...meta.sockets[0], explicit: undefined }] };
  assert.deepEqual(readEquipment(legacy), {});
  assert.throws(() => equipmentPackets(legacy, {}), /runtime/);
});

test('applying during a glide uses the selected preset and a manual move uses the visible camera', () => {
  const moving = { ...meta, cameraGoal: { ...camera, ortho_height_voxels: 120 } };
  const make = input => makeEffect({ effect: 'sparks', duration: 1450, color: '#ff4c87' }, input, EMPTY_STORYBOARD);
  assert.equal(make(moving).events[0].event.speed, 120 * 0.99 / 1.45);
  assert.equal(make(meta).events[0].event.speed, 40 * 0.99 / 1.45);
  assert.deepEqual(make(moving).events[0].event.color_rgba, [255, 76, 135, 255]);
});

test('retiming particles preserves their travel and the fountain hands off its origin without extra timers', () => {
  for (const effect of ['sparks', 'fountain']) {
    const make = duration => makeEffect({ effect, duration, color: '#ffaa44' }, meta, EMPTY_STORYBOARD).events;
    const a = make(1000);
    const b = make(2000);
    assert.equal(b.length, a.length);
    if (effect === 'fountain') {
      assert.ok(a[0].event.origin[0] < camera.target[0] && a[12].event.origin[0] > camera.target[0]);
      assert.equal(a.at(-1).event.enabled, false);
    }
    a.forEach(({ event: e, time_ms }, i) => {
      assert.equal(b[i].time_ms, time_ms * 2);
      assert.deepEqual(b[i].event.origin, e.origin);
      assert.equal(b[i].event.speed, e.speed / 2);
      assert.equal(b[i].event.gravity, e.gravity / 4);
      assert.equal(b[i].event.lifetime_sec, e.lifetime_sec * 2);
    });
  }
});

test('PNG review separates edge contact, unexplained empty frames and a standalone burst tail', () => {
  const rgba = new Uint8ClampedArray(4 * 16);
  assert.equal(frameAlpha(rgba, 4, () => false), 'review_empty');
  assert.equal(frameAlpha(rgba, 4, () => true), 'expected_empty');
  rgba[4 * 5 + 3] = 255;
  assert.equal(frameAlpha(rgba, 4, () => false), 'visible');
  for (const pixel of [0, 2, 3, 4, 7, 11, 12, 13, 15]) {
    rgba[4 * pixel + 3] = 1;
    assert.equal(frameAlpha(rgba, 4, () => false), 'touching_edge');
    rgba[4 * pixel + 3] = 0;
  }
  const shot = transparentPass(project, 1, { ...camera, ortho_height_voxels: 103 });
  assert.equal(shot.scene.camera.ortho_height_voxels, 103);
  const samples = sampleTimes(shot.board.duration_ms, shot.board.fps);
  assert.equal(samples.filter(s => s.time >= shot.board.events[0].event.lifetime_sec * 1000).length, 2);
});

test('hidden layer hints are based on every actor at the sampled pose, only for layer-only scenes', () => {
  const getLiveLayersJson = id => JSON.stringify([{ hidden: id === 'a' }, { hidden: true }]);
  const scene = { sceneStats: { actors: 1, chunks: 0, bricks: 0, surfels: 0 },
    actors: [{ id: 'a', layerCanvas: [100, 100] }] };
  assert.equal(hiddenLayerFrame({ getLiveLayersJson }, scene), true);
  assert.equal(hiddenLayerFrame({}, scene), false);
  assert.equal(hiddenLayerFrame({ getLiveLayersJson: () => '[]' }, scene), false);
  assert.equal(hiddenLayerFrame({ getLiveLayersJson }, { ...scene, sceneStats: { ...scene.sceneStats, bricks: 1 } }), false);
  scene.actors.push({ id: 'b', layerCanvas: [100, 100] });
  scene.sceneStats.actors++;
  assert.equal(hiddenLayerFrame({ getLiveLayersJson }, scene), false);
});

test('twin trails converge and keep their screen placement, depth and timing across camera rotations', () => {
  const board = effect('orbit');
  const old = framing(camera);
  assert.equal(board.events.length, 101);
  assert.deepEqual(board.events[0].event.color_rgba, [66, 230, 255, 255]);
  assert.equal(board.events.at(-1).time_ms, 1898);
  assert.ok(board.events.at(-1).event.origin[2] > camera.target[2]);
  const tilted = { yaw_rad: 1.35, pitch_rad: 0.6, target: [-10, 7, 89], ortho_height_voxels: 92 };
  const dest = { ...project, scene: { ...scene, camera: tilted } };
  const after = reuseBoard({ ...project, board }, dest);
  const next = framing(tilted);
  board.events.forEach((cue, i) => {
    assert.equal(cue.time_ms, after.events[i].time_ms);
    const a = old.project(cue.event.origin);
    const b = next.project(after.events[i].event.origin);
    for (const axis of [0, 1, 2]) assert.ok(Math.abs(a[axis] - b[axis]) < 1e-8);
  });
});

test('a standalone particle track keeps time boundaries, camera and quiet gaps without hiding unknown blanks', () => {
  assert.equal(canExportTrack(project.board), false);
  assert.throws(() => transparentPass(project, 'track'), /fixed camera/);
  const full = effect('roles');
  const layer = transparentPass({ ...project, board: full, targets: [] }, 'track');
  assert.equal(layer.scene.camera, project.scene.camera);
  assert.equal(layer.board.duration_ms, full.duration_ms);
  assert.equal(layer.board.transparent_bg, true);
  assert.equal(full.transparent_bg, false);
  assert.deepEqual(layer.board.events, full.events);
  for (const time of [0, 500, 1200, 1400, 2300]) assert.equal(outsideParticleLifetime(full, time), false);
  for (const time of [700, 1900, 3300]) assert.equal(outsideParticleLifetime(full, time), true);
  const fountain = effect('fountain');
  assert.equal(canExportTrack(fountain), true);
  assert.equal(outsideParticleLifetime(fountain, 0), true);
  assert.equal(outsideParticleLifetime(fountain, 50), false);
  assert.equal(outsideParticleLifetime(fountain, 1250), false);
  assert.equal(outsideParticleLifetime(fountain, 2450), true);
});

test('changing a morph rescales just its dependent cues and keeps manual timing, clips and colors', () => {
  const original = appendEffect(effect('evolve'), effect('evolve'), 2400);
  original.events.splice(1, 0, { time_ms: 1200, event: { kind: 'play_clip', actor_id: 'robot', clip_id: 'celebrate' } });
  const saved = structuredClone(original);
  const next = { ...meta, actorId: 'bird', camera: { ...camera, target: [22, 18, 8], ortho_height_voxels: 80 } };
  const change = changeDestination(original, 0, 'bird-bundle', meta, next);
  assert.equal(change.events[0].event.target_bundle_path, 'bird-bundle');
  assert.equal(change.events[1].event.actor_id, 'bird');
  assert.equal(change.events[1].event.clip_id, 'celebrate');
  assert.deepEqual(change.events[2].event.origin, [22, -2, 8]);
  assert.equal(change.events[2].event.speed, original.events[2].event.speed * 2);
  assert.deepEqual(change.events[2].event.color_rgba, original.events[2].event.color_rgba);
  assert.deepEqual(change.events.slice(3), original.events.slice(3));
  assert.deepEqual(original, saved);
  const repaired = changeDestination(original, 0, 'bird-bundle', null, next);
  assert.deepEqual(repaired.events.slice(1), original.events.slice(1));
});

test('appending after a morph binds to its destination and follows a same-time camera cut', () => {
  const destination = { ...target, bytes: new Uint8Array([2]) };
  const nextCamera = { ...camera, target: [3, 7, 10], ortho_height_voxels: 80 };
  const cut = { ...nextCamera, ortho_height_voxels: 60 };
  const next = { ...meta, actorId: 'dragon', actors: [{ ...meta.actors[0], id: 'dragon' }],
    camera: nextCamera, cameraPresets: [{ id: 'close' }] };
  let inspected;
  const mod = { WasmVoxletEngine: { createHeadless: () => ({
    loadVxc: bytes => { inspected = bytes === destination.bytes ? next : meta; },
    getInspectionMetaJson: () => JSON.stringify(inspected),
    sendPacket: packet => {
      if (JSON.parse(packet).cmd === 'selectPreset') inspected = { ...inspected, cameraGoal: cut };
    },
  }) } };
  const board = { ...project.board, events: [...project.board.events,
    { time_ms: 1800, event: { kind: 'camera_preset', id: 'close' } }] };
  const active = { ...project, board, targets: [destination] };
  const at = time => validateProject(mod, active, time).binding;
  assert.equal(at(299).id, primary.id);
  assert.equal(at(300).id, target.id);
  assert.deepEqual(at(1799).camera, nextCamera);
  const placement = at(1800);
  assert.deepEqual(placement.camera, cut);
  assert.equal(placement.meta.actorId, 'dragon');
  const copied = reuseBoard({ ...project, board: effect('roles') }, active,
    { id: placement.id, actor: placement.meta.actorId, camera: placement.camera });
  assert.equal(copied.events[0].event.actor_id, 'dragon');
  assert.deepEqual(copied.events[4].event.origin, [3, -8, 10]);
  const combined = appendEffect(board, copied, 1800);
  assert.equal(combined.events[board.events.length - 1].event.kind, 'camera_preset');
  assert.equal(combined.events[board.events.length].time_ms, 1800);
  assert.doesNotThrow(() => validateProject(mod, { ...active, board: combined }));
  assert.throws(() => validateProject(mod, { ...active, board: appendEffect(board, copied, 450) }), /1200 ms/);
  const chained = appendEffect(board, effect('orbit'), board.duration_ms);
  assert.equal(chained.events.length, board.events.length + 101);
  assert.equal(chained.duration_ms, 5000);
});

test('an editable particle excerpt travels without names, source images, sockets or a morph', () => {
  const board = { ...appendEffect(project.board, effect('orbit'), 2400), title: 'private' };
  const cameras = new Map(board.events.map((_, i) => [i, camera]));
  const piece = particleSegment(board, cameras, 2400, 5000);
  assert.equal(piece.events.length, 101);
  assert.equal(piece.duration_ms, 2600);
  assert.equal(piece.events[0].time_ms, 0);
  const serialized = JSON.stringify(piece);
  assert.doesNotMatch(serialized, /private|actor_id|target_bundle_path|asset|socket_id/);
  const exact = reuseParticleEffect(JSON.parse(serialized), board, camera);
  assert.deepEqual(exact.events, effect('orbit').events);
  const shifted = { ...camera, target: [7, 9, 0], yaw_rad: 1.7, ortho_height_voxels: 80 };
  const other = reuseParticleEffect(piece, EMPTY_STORYBOARD, shifted);
  for (const [index, item] of other.events.entries()) {
    const original = piece.events[index].event;
    assert.equal(item.event.size, original.size * 2);
    const pos = framing(shifted).project(item.event.origin);
    const expected = framing(camera).project(original.origin);
    assert.ok(pos.every((value, i) => Math.abs(value - expected[i]) < 1e-6));
  }
  const fromRobot = particleSegment(effect('roles'), cameras, 1200, 2300);
  assert.equal(fromRobot.events.length, 1);
  assert.equal(fromRobot.events[0].time_ms, 0);
  assert.throws(() => particleSegment(board, cameras, 1199, 1200), /No particles/);
  assert.throws(() => particleSegment(board, cameras, 0, 5001), /range/);
  for (const edit of [{ version: 9 }, { events: project.board.events }, { events: [] }, { camera: null }]) {
    assert.throws(() => reuseParticleEffect({ ...piece, ...edit }, board, shifted));
  }
});

test('a cut carries a running emitter, adds a stop and refuses ambiguous multi-camera output', () => {
  const board = effect('fountain');
  const cameras = new Map(board.events.map((_, i) => [i, camera]));
  const piece = particleSegment(board, cameras, 175, 265);
  assert.deepEqual(piece.events.map(c => c.time_ms), [0, 25, 75, 89]);
  assert.deepEqual(piece.events[0].event, board.events[3].event);
  assert.equal(piece.events.at(-1).event.enabled, false);
  assert.doesNotThrow(() => reuseParticleEffect(piece, board, camera));
  assert.throws(() => reuseParticleEffect({ ...piece, events: piece.events.slice(0, -1) }, board, camera));
  const stillOn = particleSegment(board, cameras, 155, 180);
  assert.deepEqual(stillOn.events.map(c => c.event.enabled), [true, false]);
  assert.throws(() => particleSegment(board, cameras, 1350, 2000), /No particles/);
  const cut = structuredClone(board);
  cut.events.splice(2, 0, { time_ms: 75, event: { kind: 'camera_preset', id: 'close' } });
  assert.throws(() => particleSegment(cut, cameras, 0, 300), /one shot/);
});

test('two effects cannot replace the same live emitter, but bursts and end-aligned effects can overlap', () => {
  const original = effect('fountain');
  const saved = structuredClone(original);
  assert.throws(() => appendEffect(original, original, 235), /Emitter in use at 235/);
  assert.throws(() => appendEffect(original, original, 0), /Emitter in use at 0/);
  const release = original.events.at(-1).time_ms;
  assert.doesNotThrow(() => appendEffect(original, original, release));
  assert.doesNotThrow(() => appendEffect(original, effect('sparks'), 0));
  assert.deepEqual(original, saved);
});

test('editable source documents are pinned separately from shared binaries and cannot be silently dropped', async () => {
  const copy = structuredClone(project);
  copy.primary.drawing = { cast: { id: 'a' }, documents: { base: { source: { schema_version: 5 }, policy: { visual_review: true } } } };
  copy.targets[0].drawing = { cast: { id: 'b' }, documents: { base: { source: { schema_version: 5 }, policy: {} } } };
  const blob = await packProject(copy, 'local');
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const files = unzipSync(bytes);
  const manifest = JSON.parse(strFromU8(files['project.json']));
  assert.equal(manifest.version, 3);
  assert.equal(manifest.sources[0].path, manifest.sources[1].path);
  assert.deepEqual(manifest.sources.map(s => s.drawing.path), ['sources/0.json', 'sources/1.json']);
  const restored = await unpackProject(blob);
  assert.deepEqual(restored.primary.drawing, copy.primary.drawing);
  assert.deepEqual(restored.targets[0].drawing, copy.targets[0].drawing);
  for (const corrupt of [
    (f, m) => { m.version = 1; },
    (f, m) => { m.version = 2; },
    (f, m) => { m.sources[1].drawing = m.sources[0].drawing; },
    f => { delete f['sources/1.json']; },
    f => { f['sources/0.json'][5]++; },
    f => { f['sources/2.json'] = f['sources/0.json']; },
  ]) {
    const altered = unzipSync(bytes);
    const draft = structuredClone(manifest);
    corrupt(altered, draft);
    altered['project.json'] = strToU8(JSON.stringify(draft));
    await assert.rejects(unpackProject(new Blob([zipSync(altered, { level: 0 })])), /checksum|Unexpected|Unsupported project version/);
  }
  copy.primary.drawing.documents.base.source.schema_version = 4;
  await assert.rejects(packProject(copy, 'share'), /Unsupported editable source/);
  const oldScene = structuredClone(project);
  oldScene.primary.bytes[4] = 5;
  await assert.rejects(packProject(oldScene, 'share'), /Unsupported scene format/);
});
