// Run after building @voxlet/protocol and @voxlet/web.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sendEffectCommand, VoxletEffects } from '../dist/effects.js';

test('native clips remain declarative across the bridge and never silently reset the clock', () => {
  const received = [];
  const engine = { sendEffectCommand(raw) { received.push(JSON.parse(raw)); } };
  const clip = {
    op: 'play', id: 'tether', startMs: 100,
    tracks: [{
      durationMs: 300, at: { actor: 'left' }, color: 0x202030, alpha: 0.35,
      effect: { kind: 'shadow', width: 6, height: 8, light: [0.5, 0.3, -1], groundZ: 0 },
    }, {
      durationMs: 300, at: { actor: 'left', socket: 'tip', offset: [2, 0, 0] }, color: 0x51adff,
      effect: { kind: 'beam', width: 2, glow: 6, to: { actor: 'right', offset: [0, 0, 6] } },
    }],
  };
  const resume = { op: 'clock', timeMs: null };
  sendEffectCommand(engine, clip);
  sendEffectCommand(engine, resume);
  for (const timeMs of [NaN, Infinity, Number.MAX_SAFE_INTEGER + 1, 2.5]) {
    assert.throws(() => sendEffectCommand(engine, { op: 'clock', timeMs }), RangeError);
  }
  const bad = structuredClone(clip);
  bad.tracks[1].effect.to.offset[2] = Infinity;
  assert.throws(() => sendEffectCommand(engine, bad), RangeError);
  assert.throws(() => sendEffectCommand({}, clip), /does not support/);
  assert.deepEqual(received, [clip, resume]);
});

test('one-draw primitives preserve normalized axes, alpha, depth and submission order', () => {
  const fx = new VoxletEffects(200, 100);
  fx.ellipse(100, 50, 50, 25, { color: 0xff0000, depth: 0.5, alpha: 0.25, inner: 0.25 });
  fx.segment(50, 20, 150, 20, 10, { color: 0x00ff00 });
  fx.rect(100, 50, 0, 10, { color: 0xffffff });
  const submissions = [];
  const engine = { setViewEffects(data) { submissions.push([...data]); } };
  fx.submit(engine);
  fx.clear();
  fx.submit(engine);
  assert.equal(fx.count, 0);
  assert.equal(submissions[0].length, 32);
  assert.deepEqual(submissions[0].slice(0, 12), [
    0.5, 0.5, 0.25, 0, -0, 0.25, 0.5, 0.25, 1, 0, 0, 0.25,
  ]);
  assert.deepEqual(submissions[0].slice(24, 29), [0, 1, 0, 1, 1]);
  assert.deepEqual(submissions[1], []);
  assert.throws(() => fx.submit({}), /does not support/);
  assert.throws(() => new VoxletEffects(0, 100), RangeError);
});

test('screen primitives keep the native blend bit and the cone starts at the requested point', () => {
  const fx = new VoxletEffects(200, 100, 'screen');
  const warm = { color: 0xff8000, alpha: 0.5 };
  fx.glow(100, 50, 10, 5, warm);
  fx.flare(100, 50, 10, 5, warm);
  fx.cone(50, 50, 100, 25, warm);
  const data = fx.packed();
  assert.deepEqual([data[12], data[28], data[44]], [20, 21, 22]);
  assert.deepEqual([...data.slice(32, 38)], [0.5, 0.5, 0.25, 0, -0, 0.25]);
  assert.equal(data[43], 0.5);
});

test('independent light mask, star and non-circular ring occupy one record per shape', () => {
  const fx = new VoxletEffects(500, 300, 'screen', [10, 9, 6]);
  const style = { color: 0xffc882 };
  fx.star(100, 20, 8, 8, style);
  fx.ring(120, 80, 20, 4, 2, style);
  const data = fx.packed();
  assert.equal(data.length, 32);
  assert.equal(data[12], (6 << 17) | (9 << 11) | (10 << 5) | 16 | 7);
  assert.equal(data[28], data[12] + 1);
  assert.equal(data[23], Math.fround(1 / 21));
  assert.equal(data[29], Math.fround(1 / 5));
  assert.throws(() => new VoxletEffects(1, 1, 'screen', [0, -1, 0]), RangeError);
});
