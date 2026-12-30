import assert from 'node:assert/strict';
import { setImmediate } from 'node:timers/promises';
import { test } from 'node:test';
import { mountLayer } from '../src/art/layer.ts';
import { parseColor } from '../src/art/pixels.ts';

function frames(t) {
  const queued = new Map();
  let id = 0;
  globalThis.requestAnimationFrame = (fn) => { queued.set(++id, fn); return id; };
  globalThis.cancelAnimationFrame = (key) => queued.delete(key);
  t.after(() => {
    delete globalThis.requestAnimationFrame;
    delete globalThis.cancelAnimationFrame;
  });
  return {
    get size() { return queued.size; },
    next(now = performance.now()) {
      const callbacks = [...queued.values()];
      queued.clear();
      for (const fn of callbacks) fn(now);
    },
  };
}

test('a paused visitor retries each skipped stage without ticking until both layers present', async t => {
  const raf = frames(t);
  let ready = false, stage = false, attempts = 0, released = 0;
  const seen = [], elapsed = [];
  const session = mountLayer({}, async () => ({
    draw: () => ++attempts > 1,
    free: () => { ++released; },
  }), ({ phase }) => seen.push(phase));
  session.start((layer, _now, dt) => {
    if (!ready) return;
    elapsed.push(dt);
    return stage && layer.draw();
  }, () => null);
  await setImmediate();
  assert.equal(session.phase, 'loading');
  assert.equal(raf.size, 0, 'wait for onSourceLoaded');
  ready = true;
  session.refresh();
  assert.equal(raf.size, 1, 'no model frame');
  assert.equal(session.phase, 'loading');
  stage = true;
  raf.next();
  assert.equal(raf.size, 1, 'no accents frame');
  assert.equal(session.phase, 'loading');
  raf.next();
  assert.equal(raf.size, 0, 'hold the displayed frame');
  assert.deepEqual(seen, ['ready']);
  assert.deepEqual(elapsed, [0, 0, 0]);
  ready = false;
  session.suspend();
  assert.equal(session.phase, 'loading');
  session.refresh();
  assert.equal(raf.size, 0);
  ready = true;
  session.refresh();
  assert.deepEqual(seen, ['ready', 'loading', 'ready']);
  session.dispose();
  assert.notEqual(session.phase, 'ready');
  assert.equal(released, 1);
});

test('a cancelled creation releases its own canvas before the next owner binds', async t => {
  const raf = frames(t);
  const canvas = {}, events = [];
  let resolve;
  const first = mountLayer(canvas, () => new Promise(done => {
    events.push('pending');
    resolve = done;
  }), () => assert.fail('stale phase'));
  await setImmediate();
  first.dispose();
  const second = mountLayer(canvas, async () => {
    events.push('mount');
    return { draw: () => true, free: () => events.push('free') };
  }, ({ phase }) => events.push(phase));
  second.start(layer => layer.draw(), () => 16);
  await setImmediate();
  assert.deepEqual(events, ['pending']);
  resolve({ free: () => events.push('released stale') });
  await setImmediate();
  assert.deepEqual(events, ['pending', 'released stale', 'mount', 'ready']);
  assert.equal(raf.size, 1);
  second.dispose();
  assert.equal(raf.size, 0);
  assert.equal(events.at(-1), 'free');
});

test('invalid scene colors fail inside the render loop and dispose exactly once', async t => {
  const raf = frames(t);
  let freed = 0;
  const states = [];
  const view = mountLayer({}, async () => ({
    draw: () => assert.fail('invalid input reached the GPU'),
    free: () => { freed++; },
  }), state => states.push(state));
  view.start(layer => {
    parseColor('#00aa11zz');
    return layer.draw();
  }, () => 16);
  await setImmediate();
  assert.deepEqual(states, [{ phase: 'failed', reason: 'Unsupported color: #00aa11zz' }]);
  assert.equal(view.phase, 'failed');
  assert.equal(raf.size, 0);
  view.refresh();
  view.dispose();
  assert.equal(freed, 1);
});

test('a failed source cannot revive on late layer creation or leave retries on a new mount', async t => {
  const raf = frames(t);
  const canvas = {};
  let resolve, freed = 0;
  const states = [];
  const first = mountLayer(canvas, () => new Promise(done => { resolve = done; }), state => states.push(state));
  first.start(() => true, () => null);
  await setImmediate();
  first.fail('source failure');
  resolve({ free: () => { freed++; } });
  await setImmediate();
  first.dispose();
  assert.equal(freed, 1);
  assert.deepEqual(states, [{ phase: 'failed', reason: 'source failure' }]);
  const next = mountLayer(canvas, async () => ({ draw: () => false, free: () => { freed++; } }), state => states.push(state));
  next.start(layer => layer.draw(), () => null);
  await setImmediate();
  assert.equal(next.phase, 'loading');
  assert.equal(raf.size, 1);
  next.dispose();
  assert.equal(raf.size, 0);
  assert.equal(freed, 2);
});
