import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { assembleVoxletBundle, fetchVoxletBundle } from '../dist/bundle.js';
import { StageSource } from '../dist/stageSource.js';

const sha = data => createHash('sha256').update(data).digest('hex');
const geometry = Uint8Array.of(12, 13, 14), motion = Uint8Array.of(15);
const body = 'geometry-' + sha(geometry) + '.bin', track = 'motion-' + sha(motion) + '.bin';
const expected = Uint8Array.of(12, 15, 13, 14, 15);
const recipe = { size: expected.length, sha256: sha(expected),
  files: [[body, 3], [track, 1]], runs: [[0,0,1], [1,0,1], [0,1,2], [1,0,1]] };
const url = 'https://example.org/sub/f.vxc.json?version=2';

test('reconstructs a portable file and fetches each immutable part only once', async t => {
  const controller = new AbortController();
  const parts = [];
  t.mock.method(globalThis, 'fetch', async (src, options) => {
    assert.equal(options.signal, controller.signal);
    if (src === url) return Response.json(recipe);
    assert.equal(options.cache, 'force-cache');
    assert.equal(options.redirect, 'error');
    parts.push(String(src));
    return new Response(String(src).endsWith(body) ? geometry : motion);
  });
  assert.deepEqual(await fetchVoxletBundle(url, controller.signal), expected);
  assert.deepEqual(parts, [body, track].map(name => 'https://example.org/sub/parts/' + name));
});

test('invalid or oversized recipes cannot request arbitrary paths or allocate scene data', async () => {
  let requests = 0;
  for (const patch of [
    { files: [['../' + body, 3], [track, 1]] }, {files: [[body, 3], [body, 1]]},
    { size: 257 * 1024 * 1024 }, { runs: [[0, -1, 5]] }, {runs: [[0, 0, 9]]},
    { runs: [[0,0,2], [1,0,1]] }, { runs: [[0,0,3], [0,0,2]] }, { runs: [[5, 0, 1]] },
  ]) {
    await assert.rejects(assembleVoxletBundle({...recipe, ...patch}, async () => {requests++;}), /VXC/);
  }
  assert.equal(requests, 0);
  await assert.rejects(assembleVoxletBundle(recipe, async () => geometry), /length/);
  await assert.rejects(assembleVoxletBundle(recipe, async name =>
    name === track ? Uint8Array.of(22) : geometry), /checksum/);
});

test('replacing the selection while a shared file downloads cannot install stale data', async t => {
  const source = new StageSource(url);
  let notify;
  const fetching = new Promise(resolve => { notify = resolve; });
  t.mock.method(globalThis, 'fetch', async (src, {signal}) => {
    if (src === url) return Response.json(recipe);
    notify();
    return new Promise((_, reject) => signal.addEventListener('abort', () => reject(signal.reason)));
  });
  const pending = source.load(() => assert.fail('stale scene installed'));
  await fetching;
  source.reset();
  assert.equal(await pending, false);
  assert.equal(source.ready, false);
});
