// node --test apps/studio/tests/storyboard.test.mjs
import assert from 'node:assert/strict';
import { readFileSync, statSync } from 'node:fs';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

// Resolve the real TS/TSX registries with Vite, without starting a listener or loading the app.
const vite = await createServer({
  root: fileURLToPath(new URL('../', import.meta.url)),
  configFile: false,
  server: { middlewareMode: true, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true },
});
after(() => vite.close());

const { EVENT_TYPES, buildDefaultEvent, isStoryboardEvent, lastStoryboardSampleMs, storyboardPacket } =
  await vite.ssrLoadModule('/src/features/timeline/storyboardEvents.ts');
const { BUILTIN_ASSETS, hasMorphBundle, loadFactoryAssets, resolveCameraPresets, SOURCE_PATHS } =
  await vite.ssrLoadModule('/src/registries/index.ts');

test('the playable catalog resolves each factory bundle once and links editable sources', async t => {
  const factory = new URL('../../../examples/factory/out/', import.meta.url);
  const report = JSON.parse(readFileSync(new URL('factory-report.json', factory)));
  t.mock.method(globalThis, 'fetch', async url => {
    assert.equal(url, '/factory/factory-report.json');
    return Response.json(report);
  });
  const assets = await loadFactoryAssets();
  const playable = [...BUILTIN_ASSETS, ...assets].filter(hasMorphBundle);
  assert.equal(playable.length, 21);
  assert.equal(new Set(playable.map(a => a.bundleUrl)).size, playable.length);
  const linked = playable.map(a => a.sourcePath).filter(Boolean);
  assert.equal(linked.length, 12);
  for (const path of linked) assert.ok(SOURCE_PATHS.includes(path), path);
  for (const asset of assets) {
    const job = report.jobs.find(j => 'factory-' + j.id === asset.id);
    assert.ok(job.check_ok);
    assert.equal(asset.bundleUrl, '/factory/bundles/' + job.id + '.vxc');
    assert.equal(statSync(new URL('bundles/' + job.id + '.vxc', factory)).size, job.vxc_bytes);
  }
});

test('last trigger time is the last whole millisecond sampled by the chosen export rate', () => {
  assert.equal(lastStoryboardSampleMs(4000, 30), 3966);
  assert.equal(lastStoryboardSampleMs(4000, 24), 3958);
  assert.equal(lastStoryboardSampleMs(4000, 60), 3983);
  assert.equal(lastStoryboardSampleMs(4001, 30), 4000);
  assert.equal(lastStoryboardSampleMs(500, 1), 0);
  for (const fps of [1, 12, 24, 25, 30, 60]) {
    for (const duration of [500, 501, 1000, 3499, 4000, 4001, 60000]) {
      let lastFrame = 0;
      while ((lastFrame + 1) * 1000 / fps < duration) lastFrame++;
      const sample = lastFrame * 1000 / fps;
      const limit = lastStoryboardSampleMs(duration, fps);
      assert.ok(limit <= sample && sample < limit + 1);
    }
  }
});

test('late events in older or shortened storyboards remain valid and round-trip unchanged', () => {
  const cue = { time_ms: 4000, event: { kind: 'trigger_shatter' } };
  for (const duration of [4000, 2000]) {
    assert.ok(cue.time_ms > lastStoryboardSampleMs(duration, 30));
    assert.ok(isStoryboardEvent(cue));
  }
  assert.deepEqual(JSON.parse(JSON.stringify(cue)), { time_ms: 4000, event: { kind: 'trigger_shatter' } });
});

test('Turntable defaults to its front camera and exposes all angles after inspection', () => {
  const turntable = BUILTIN_ASSETS.find(asset => asset.id === 'voxbot-turntable-stage');
  assert.ok(turntable);
  const scene = JSON.parse(readFileSync(new URL(
    '../../../examples/scenes/voxbot-turntable-stage/scene.json', import.meta.url
  )));
  const presets = resolveCameraPresets(turntable).map(p => p.id);
  assert.equal(presets[0], scene.camera_presets[0].id);
  assert.deepEqual(buildDefaultEvent('camera_preset', turntable.actorId, [], presets, [], []),
    { kind: 'camera_preset', id: 'sprite_overview' });
  const actual = scene.camera_presets.map(({ id, name }) => ({ id, label: name }));
  assert.deepEqual(resolveCameraPresets(turntable, { cameraPresets: actual }), actual);
  assert.deepEqual(resolveCameraPresets(turntable, { cameraPresets: [] }), []);
  assert.equal(buildDefaultEvent('camera_preset', turntable.actorId, [], [], [], []), null);
});

test('morph targets require a URL or nonempty scene bytes', () => {
  const video = BUILTIN_ASSETS.find(asset => asset.category === 'video-particle');
  assert.ok(video);
  const imported = { id: 'import-1', bundleBytes: new Uint8Array([1]) };
  const bundled = { id: 'built-in', bundleUrl: '/scene.vxc' };
  const targets = [video, { id: 'preview' }, { bundleBytes: new Uint8Array() }, imported, bundled]
    .filter(hasMorphBundle);
  assert.deepEqual(targets, [imported, bundled]);
  assert.equal(buildDefaultEvent('cross_form_morph', 'actor', [], [], [], []), null);
  assert.equal(buildDefaultEvent('cross_form_morph', 'actor', [], [], [imported], []).target_bundle_path,
    imported.id);
});

const make = kind => buildDefaultEvent(
  kind, 'actor', ['wave'], ['hero'], [{ id: 'another', bundleUrl: '/another.vxc' }],
  [{ id: 'head', options: [{ id: 'cap' }] }]
);

test('all 15 editor events survive JSON round trips and map to their renderer commands', () => {
  const commands = {
    play_clip: 'playActorClip', camera_preset: 'selectPreset', night_blend: 'setNightBlend',
    agent_state: 'setAgentState', trigger_shatter: 'triggerShatter', trigger_implode: 'triggerImplode',
    set_shatter: 'setShatter', set_socket_part: 'setSocketPart', set_emotion: 'setEmotion',
    spawn_particle_burst: 'spawnParticleBurst', set_particle_emitter: 'setParticleEmitter',
    set_render_style: 'setRenderStyle',
  };
  const stageMethods = ['pixel_upscale', 'speech_bubble', 'cross_form_morph'];
  assert.deepEqual(Object.keys(EVENT_TYPES).sort(), [...Object.keys(commands), ...stageMethods].sort());
  for (const kind of Object.keys(EVENT_TYPES)) {
    const cue = { time_ms: 200, event: make(kind) };
    const decoded = JSON.parse(JSON.stringify(cue));
    assert.deepEqual(decoded, cue);
    assert.equal(isStoryboardEvent(decoded), true, kind);
    if (!stageMethods.includes(kind)) {
      const packet = storyboardPacket(decoded.event, 'fallback');
      assert.equal(packet.cmd, commands[kind], kind);
      assert.ok(!('kind' in packet));
    }
  }
});

test('optional parts, render style defaults and particle payloads follow the engine contract', () => {
  assert.equal(buildDefaultEvent('set_socket_part', 'actor', [], [], [], []), null);
  assert.deepEqual(storyboardPacket({ kind: 'set_socket_part', actor_id: '', socket_id: 'head' }, 'bot'),
    { cmd: 'setSocketPart', actor_id: 'bot', socket_id: 'head', part_id: null });
  assert.deepEqual(storyboardPacket({ kind: 'set_render_style', transparent_bg: true }, 'actor'),
    { cmd: 'setRenderStyle', transparent_bg: true, dof_strength: 0, parallax_strength: 0, sprite_lighting: 0 });
  const burst = { ...make('spawn_particle_burst'), count: 7, gravity: -8, color_rgba: [1, 2, 3, 4] };
  const { kind, ...payload } = burst;
  assert.deepEqual(storyboardPacket(burst, 'actor'), { ...payload, cmd: 'spawnParticleBurst' });
  const emitter = { ...make('set_particle_emitter'), enabled: false, rate: 0 };
  assert.equal(storyboardPacket(emitter, 'actor').enabled, false);
  assert.equal(storyboardPacket(emitter, 'actor').rate, 0);
  assert.deepEqual(storyboardPacket({ kind: 'set_emotion', actor_id: '*', emotion: 'love', intensity: 0.4 }, 'actor'),
    { cmd: 'setEmotion', actor_id: '*', emotion: 'love', intensity: 0.4 });
});

test('rejects malformed events before they reach a timeline lane or renderer', () => {
  const burst = make('spawn_particle_burst');
  for (const event of [
    null, { kind: 'unknown' }, { kind: 'speech_bubble', text: null },
    { ...burst, count: 1.5 }, { ...burst, origin: [1, 2] }, { ...burst, color_rgba: [256, 0, 0, 0] },
    { ...make('set_particle_emitter'), enabled: 'no' }, { ...make('set_render_style'), dof_strength: null },
    { ...make('set_emotion'), intensity: '1' }, { ...make('set_socket_part'), part_id: false },
  ]) {
    assert.equal(isStoryboardEvent({ time_ms: 0, event }), false);
  }
  assert.equal(isStoryboardEvent({ time_ms: -1, event: burst }), false);
});
