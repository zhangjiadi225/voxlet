import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { readScene, writeLibrary } from '../scripts/featured/library.mjs';
import { sharedScenes, spiritScene, spirits } from '../src/registries/featured/bestiary.ts';
import { resolveAsset } from '../src/features/projects/sources.ts';
import { LibraryCache } from '../src/features/projects/libraryCache.ts';

test('all spirits share the shore and common motion, the ensemble reuses each solo performance', async () => {
  const dir = fileURLToPath(new URL('../art/featured/shared/', import.meta.url));
  const scenes = new Map();
  const referenced = new Set();
  for (const id of sharedScenes) {
    const { bytes, manifest } = await readScene(dir, id);
    assert.equal(bytes.byteLength, manifest.size);
    const names = manifest.files.map(([name]) => name);
    for (const name of names) referenced.add(name);
    scenes.set(id, names);
  }
  const shared = (a, b) => scenes.get(a).filter(n => scenes.get(b).includes(n));
  const roles = files => files.map(n => n.split('-')[0]).sort();
  const solos = spirits.map(s => spiritScene(s.id));
  const common = scenes.get('qingqiu').filter(n => solos.every(id => scenes.get(id).includes(n)));
  assert.deepEqual(roles(common), ['geometry', 'motion']);
  for (const id of solos) {
    assert.deepEqual(roles(shared(id, 'qingqiu-lake')), ['motion'], id);
  }
  assert.deepEqual(roles(shared('qingqiu', 'regalia')), ['geometry', 'morph']);
  assert.deepEqual(new Set(readdirSync(join(dir, 'parts'))), referenced);
});

test('an action-only edit changes the motion file and keeps the entire prototype', async t => {
  const dir = mkdtempSync(join(tmpdir(), 'voxlet-parts-'));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  const build = async key => {
    const bytes = Buffer.concat([Buffer.of(1,2),Buffer.alloc(601,5),Buffer.of(key)]);
    await writeLibrary(dir, [{id:'a',bytes, storage:[['geometry',2,601],['motion',603,1]]}]);
    const restored = await readScene(dir,'a');
    assert.ok(bytes.equals(restored.bytes));
    return restored.manifest.files.map(([name]) => name);
  };
  const before = await build(1), after = await build(2);
  assert.deepEqual(before.slice(0,2),after.slice(0,2));
  assert.notEqual(before[2],after[2]);
});

test('projects still resolve and retain scenes addressed by their old standalone URL', () => {
  const asset = { id: 'fox', bundleUrl: 'sub/fox.vxc.json' };
  assert.equal(resolveAsset([asset], 'sub/fox.vxc'), asset);
  assert.equal(resolveAsset([asset], asset.bundleUrl), asset);
  const cache = new LibraryCache();
  cache.downloads.set(asset.id, { bytes: new Uint8Array(99) });
  const board = {events:[{event:{kind:'cross_form_morph',target_bundle_path:'sub/fox.vxc'}}]};
  assert.equal(cache.trim([asset],'a',[board],1).bytes,99);
});
