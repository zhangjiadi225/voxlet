import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sendEffectCommand, weatherTrack } from '../dist/runtime.js';

test('a storm and timed foot splash share a single native play command', () => {
  const rain = weatherTrack('rain', { at: { world: [-20, -9, 26] }, field: { seed: 42 } });
  const splash = weatherTrack('splash', { at: { actor: 'runner', bone: 'foot' }, delayMs: 450 });
  const tracks = [rain, splash, weatherTrack('snow', { at: { world: [-20, -9, 20] } })];
  const engine = { sendEffectCommand: raw => sent.push(JSON.parse(raw)) };
  const sent = [];
  sendEffectCommand(engine, { op: 'play', id: 'storm', startMs: 100, tracks });
  assert.deepEqual(sent, [{ op: 'play', id: 'storm', startMs: 100, tracks }]);
  assert.ok(rain.effect.velocity[2] < tracks[2].effect.velocity[2] && tracks[2].effect.velocity[2] < 0);
  assert.equal(rain.effect.source.kind, 'plane');
  assert.equal(rain.effect.seed, 42);
  assert.equal(rain.effect.flow, true);
  assert.equal(splash.effect.flow, false);
  assert.equal(splash.effect.cycles, 1);
  assert.ok(splash.effect.velocity[2] > 0 && splash.effect.acceleration[2] < 0);
});

test('surface emission, rig sockets and appearance overrides survive the native bridge', () => {
  const at = { actor: 'heater', socket: 'vent', offset: [0, 0, 2] };
  const fire = weatherTrack('fire', {
    at, durationMs: 1600, color: 0x76ddff, alpha: 0.4, depth: 0,
    field: { source: { kind: 'model', asset: 'burner' }, seed: 0, count: 300, endColor: 0x2233ff },
  });
  const smoke = weatherTrack('smoke', { at, delayMs: 120, field: { wind: [4, 1, 0] } });
  const ash = weatherTrack('ash', { at, field: { cycles: 3, source: { kind: 'point' } } });
  const tracks = [fire, smoke, ash];
  const engine = { sendEffectCommand: raw => assert.deepEqual(JSON.parse(raw).tracks, tracks) };
  sendEffectCommand(engine, { op: 'play', id: 'heater', startMs: 0, tracks });
  assert.equal(fire.color, 0x76ddff);
  assert.equal(fire.alpha, 0.4);
  assert.equal(fire.depth, 0);
  assert.equal(fire.effect.seed, 0);
  assert.equal(fire.effect.count, 300);
  assert.equal(fire.effect.cycles, 2);
  assert.deepEqual(fire.effect.source, { kind: 'model', asset: 'burner' });
  assert.deepEqual(smoke.effect.wind, [4, 1, 0]);
  assert.ok(smoke.effect.endSize > smoke.effect.size);
  assert.equal(ash.effect.cycles, 3);
  assert.equal(ash.effect.source.kind, 'point');
  for (const track of tracks) {
    assert.equal(track.effect.kind, 'field');
    assert.equal(track.effect.flow, true);
    assert.ok(track.effect.velocity[2] > 0);
    assert.deepEqual(track.at, at);
  }
});

test('presets are repeatable and cannot mutate each other', () => {
  const at = { world: [0, 0, 24] };
  const first = weatherTrack('snow', { at });
  const second = weatherTrack('snow', { at });
  first.effect.source.u[0] = 1;
  first.effect.velocity[2] = 1;
  assert.deepEqual(second, weatherTrack('snow', { at }));
  assert.notDeepEqual(first, second);
});
