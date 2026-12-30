import assert from 'node:assert/strict';
import test from 'node:test';
import { STUDIO_EXAMPLES } from '../src/registries/showcaseRegistry.ts';
import { MOTION_IDS } from '../src/registries/particleMotions.ts';
import { makeBoard } from '../src/features/projects/boards.ts';
import { galleryEffects, reuseBoard } from '../src/features/projects/reuse.ts';
import { appendEffect } from '../src/features/projects/templates.ts';
import { EMPTY_STORYBOARD, framing, parseStoryboard } from '../src/playback/index.ts';

const camera = { target: [0, 0, 20], yaw_rad: 0, pitch_rad: .115, ortho_height_voxels: 102 };
const project = spec => makeBoard(spec, spec.zh, {
  actor: spec.actor ?? 'subject', camera, params: {}, clip: spec.clip ?? 'idle',
  style: { dof_strength: 0, parallax_strength: 0 }, transition: {},
});

test('five films have independent editable cuts and finish all eight native particle motions', () => {
  assert.equal(STUDIO_EXAMPLES.length, 5);
  assert.equal(new Set(STUDIO_EXAMPLES.map(s => s.subject)).size, 5);
  const motions = new Set();
  for (const spec of STUDIO_EXAMPLES) {
    assert.match(spec.subject, /^featured-/);
    assert.ok(spec.subject.startsWith('featured-'));
    const { scene, board } = project(spec);
    assert.equal(board.id, spec.id);
    assert.equal(board.duration_ms, spec.duration);
    assert.equal(board.title, spec.zh);
    assert.deepEqual(parseStoryboard(JSON.parse(JSON.stringify(board))), board);
    assert.ok(board.events.some(c => c.event.kind === 'camera_preset'));
    assert.ok(board.events.some(c => c.event.kind === 'spawn_particle_burst'));
    let emitter = false;
    let readyAt = 0;
    for (const { time_ms: at, event } of board.events) {
      if (event.kind === 'play_actor_particles') {
        assert.ok(at >= readyAt);
        assert.equal(event.actor_id, scene.actor);
        readyAt = at + event.duration_ms;
        motions.add(event.motion);
      }
      if (event.kind === 'set_particle_emitter') emitter = event.enabled;
    }
    assert.equal(emitter, false);
    assert.ok(readyAt <= board.duration_ms);
  }
  assert.deepEqual(motions, new Set(MOTION_IDS));
});

test('gallery remix projects each shot into one recipient view without imposing its clips or presets', () => {
  const work = project(STUDIO_EXAMPLES.find(s => s.id === 'lamplight'));
  const saved = structuredClone(work.board);
  const cameras = new Map();
  const lights = [];
  let view = work.scene.camera;
  for (const [i, { event }] of work.board.events.entries()) {
    if (event.kind === 'camera_preset') view = { ...camera, yaw_rad: i * .07, ortho_height_voxels: 380 + i };
    if (event.kind === 'set_particle_emitter' || event.kind === 'spawn_particle_burst') {
      cameras.set(i, view);
      lights.push(framing(view).project(event.origin));
    }
  }
  const current = { scene: { actor: 'owl', camera }, board: EMPTY_STORYBOARD };
  const board = galleryEffects(work, cameras);
  const copy = reuseBoard({ ...work, board }, current);
  assert.equal(copy.aspect, current.board.aspect);
  assert.equal(copy.transparent_bg, current.board.transparent_bg);
  for (const { event } of copy.events) {
    if (event.kind === 'play_actor_particles') assert.equal(event.actor_id, 'owl');
    else {
      assert.ok(['set_particle_emitter', 'spawn_particle_burst'].includes(event.kind));
      const projected = framing(camera).project(event.origin);
      assert.ok(lights.shift().every((v, i) => Math.abs(projected[i] - v) < 1e-6));
    }
  }
  assert.equal(lights.length, 0);
  const next = appendEffect(current.board, copy, 1800);
  assert.equal(next.events[0].time_ms, 1800 + copy.events[0].time_ms);
  assert.deepEqual(work.board, saved);
  assert.deepEqual(reuseBoard(work, current).events.map(c => c.event.kind), saved.events.map(c => c.event.kind));
});

test('the night canvas and its rotating enamel share the inspection clock', () => {
  const { scene, board } = project(STUDIO_EXAMPLES.find(s => s.id === 'stardust'));
  assert.equal(scene.time, scene.actors.vista.time);
  assert.equal(scene.time, scene.timeline.timeMs);
  // The sky swaps to daylight at 18.44 s in the source animation.
  assert.ok(scene.time >= 14036 && scene.time + board.duration_ms * scene.timeline.scale < 18440);
});
