import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LibraryCache } from '../src/features/projects/libraryCache.ts';

function study(id, bytes = 8) {
  return { id, label: 'label-' + id, study: {}, bundleBytes: new Uint8Array(bytes) };
}

test('trim the least recently selected studies without touching user bytes or the open scene', () => {
  const cache = new LibraryCache();
  const a = study('a'), b = study('b'), c = study('c');
  const imported = { id: 'import', bundleBytes: new Uint8Array(40) };
  cache.trim([a, b], 'a', [], 16);
  const { evicted, bytes } = cache.trim([a, b, c, imported], 'c', [], 16);
  assert.deepEqual([...evicted], ['b']);
  assert.equal(bytes, 16);
  assert.equal(cache.trim([a, c], 'c', [], 1).bytes, 8);
});

test('downloaded VXC and study bytes share a budget, and timeline references can exceed it', () => {
  const cache = new LibraryCache();
  cache.downloads.set('ship', { bytes: new Uint8Array(10) });
  cache.downloads.set('old', { bytes: new Uint8Array(12) });
  const board = { events: ['label-b', 'path/ship'].map(target_bundle_path => ({
    event: { kind: 'cross_form_morph', target_bundle_path },
  })) };
  const assets = [study('a'), study('b'), { id: 'ship', bundleUrl: 'path/ship' }];
  const result = cache.trim(assets, 'a', [board], 10);
  assert.equal(result.bytes, 26);
  assert.equal(result.evicted.size, 0);
  assert.deepEqual([...cache.downloads.keys()], ['ship']);
  assert.equal(cache.trim(assets, 'a', [], 10).bytes, 8);
});
