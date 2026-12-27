// Run after the @voxlet/web TypeScript build. These tests use no DOM or GPU.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { StageSource } from '../dist/stageSource.js';

const spawn = {
  cmd: 'spawnActor', actor_id: 'instance', template_id: 'source', position: [1, 2, 3], yaw: 0,
};
const play = { cmd: 'playActorSequence', actor_id: 'instance', clips: ['intro', 'idle'] };
const paused = { cmd: 'setPaused', paused: true };
const state = { cmd: 'setAgentState', actor_id: '*', state: 'thinking' };

test('each source receives its pause setting and its own ordered commands after installation', async () => {
  const first = new StageSource(new Uint8Array([1]));
  const second = new StageSource(new Uint8Array([2]));
  const sent = [];
  for (const source of [first, second]) {
    assert.equal(source.ready, false);
    assert.equal(source.defer(spawn), true);
    assert.equal(source.defer(play), true);
    await source.load(bytes => {
      assert.equal(source.ready, false);
      sent.push(bytes[0], ...source.finish(true));
    });
    assert.equal(source.ready, true);
    assert.equal(source.defer(spawn), false);
    // Changing only surface sampling keeps both the scene and its current cursor.
    await source.load(bytes => assert.equal(bytes, undefined));
  }
  assert.deepEqual(sent, [1, paused, spawn, play, 2, paused, spawn, play]);
});

test('failed selection cannot expose the previous scene and clears its deferred commands', async t => {
  const previous = new StageSource(new Uint8Array([1]));
  let active = null;
  await previous.load(bytes => {
    active = bytes;
    previous.finish(true);
  });
  t.mock.method(globalThis, 'fetch', async () => ({ ok: false, status: 404 }));
  for (const input of ['missing.vxc', new Uint8Array([0])]) {
    const next = new StageSource(input);
    next.defer(spawn);
    await assert.rejects(next.load(() => { throw new Error('decode failed'); }), /404|decode failed/);
    assert.equal(active[0], 1);
    assert.equal(next.ready, false);
    assert.equal(next.defer(play), false);
    // A subsequent direct import is independent of the failed request.
    assert.deepEqual(next.finish(true, true), [paused]);
    assert.equal(next.ready, true);
  }
});

test('a replaced request cannot install data or send commands to a direct import', async t => {
  let complete;
  let signal;
  t.mock.method(globalThis, 'fetch', (_url, options) => {
    signal = options.signal;
    return new Promise(resolve => { complete = resolve; });
  });
  for (const action of ['unmount', 'replace', 'direct']) {
    const empty = new StageSource(null);
    empty.defer(state);
    const source = new StageSource('slow.vxc');
    empty.reset(source);
    let installed = false;
    const request = source.load(() => { installed = true; });
    source.defer(play, true);
    if (action === 'direct') {
      assert.deepEqual(source.finish(true, true), [paused]);
    } else if (action === 'replace') {
      const next = new StageSource(new Uint8Array([2]));
      source.reset(next);
      assert.deepEqual(next.finish(true), [paused]);
    } else {
      source.reset();
    }
    assert.equal(signal.aborted, true);
    complete({ ok: true, arrayBuffer: async () => new ArrayBuffer(1) });
    assert.equal(await request, false);
    assert.equal(installed, false);
    assert.equal(source.ready, action === 'direct');
  }
});

test('a stage without a URL can prepare commands for its first manual scene', async () => {
  const source = new StageSource(null);
  assert.equal(await source.load(bytes => assert.equal(bytes, undefined)), false);
  assert.equal(source.ready, false);
  source.defer(spawn, true);
  source.defer(play, true);
  const resume = { cmd: 'setPaused', paused: false };
  source.defer(resume);
  assert.deepEqual(source.finish(true, true), [paused, spawn, play, resume]);
  assert.deepEqual(source.finish(true, true), [paused]);
});

test('the first selected scene inherits imperative commands once and receives only current props', async t => {
  t.mock.method(globalThis, 'fetch', async () => ({
    ok: true, arrayBuffer: async () => new Uint8Array([1]).buffer,
  }));
  for (const input of ['first.vxc', new Uint8Array([1])]) {
    const empty = new StageSource(null);
    empty.defer(spawn, true);
    empty.defer(state);
    empty.defer(play, true);
    const first = new StageSource(input);
    empty.reset(first);
    first.defer(spawn, true);
    const sent = [];
    assert.equal(await first.load(bytes => {
      assert.equal(bytes[0], 1);
      sent.push(...first.finish(true));
    }), true);
    assert.deepEqual(sent, [paused, state, spawn]);
    assert.deepEqual(empty.finish(true, true), [paused]);
  }
});

test('a failed first selection discards inherited commands before retry', async () => {
  const empty = new StageSource(null);
  empty.defer(state);
  const first = new StageSource(new Uint8Array([1]));
  empty.reset(first);
  await assert.rejects(first.load(() => { throw new Error('bad bundle'); }), /bad bundle/);
  const sent = [];
  assert.equal(await first.load(() => sent.push(...first.finish(true))), true);
  assert.deepEqual(sent, [paused]);
});

test('retry restores current prop commands exactly once and drops failed imperative edits', async () => {
  const source = new StageSource(new Uint8Array([1]));
  source.defer(state);
  source.defer(spawn, true);
  source.defer(play, true);
  await assert.rejects(source.load(() => { throw new Error('invalid budget'); }), /invalid budget/);
  const sent = [];
  const retry = (first, batch) => source.load(bytes => {
    if (bytes) sent.push(...source.finish(true));
  }, first, batch);
  await retry(spawn, [play]);
  await retry(spawn, [play]);
  assert.deepEqual(sent, [paused, spawn, play]);

  const changed = new StageSource(new Uint8Array([2]));
  changed.defer(play, true);
  await assert.rejects(changed.load(() => { throw new Error('bad URL'); }), /bad URL/);
  await changed.load(() => sent.push(...changed.finish(true)), null, [state]);
  assert.deepEqual(sent, [paused, spawn, play, paused, state]);
});

test('a corrected sampling setting restores presentation without reinstalling the scene', async () => {
  const source = new StageSource(new Uint8Array([1]));
  source.defer(state);
  const sent = [];
  await source.load(() => sent.push(...source.finish(true)));
  await assert.rejects(source.load(() => { throw new Error('invalid budget'); }), /invalid budget/);
  assert.equal(source.ready, true);
  assert.equal(await source.load(bytes => assert.equal(bytes, undefined)), true);
  assert.deepEqual(sent, [paused, state]);
});
