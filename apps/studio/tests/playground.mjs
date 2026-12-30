import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { matchesAsset, preparedAssets } from '../src/registries/playground.ts';
import { activeStudies, STYLE_ASSETS } from '../src/registries/styleStudies.ts';
import { resolveAsset } from '../src/features/projects/sources.ts';

const url = path => '/voxlet/' + path;
const search = (assets, text) => assets.filter(asset => matchesAsset(asset, text));

test('style variations are reproducible local edits of the existing three studies', () => {
  const studies = STYLE_ASSETS.map(a => a.study).filter(s => s.variation);
  assert.deepEqual(studies.map(s => s.id), ['anime', 'isometric', 'particle']);
  for (const { id, variation } of studies) {
    const original = JSON.parse(readFileSync(new URL('../../../examples/styles/' + id + '/entity.json', import.meta.url)));
    const before = structuredClone(original);
    const after = variation.apply(original);
    assert.deepEqual(original, before);
    assert.deepEqual(variation.apply(original), after);
    assert.equal(variation.frameMs % 50, 0);
    assert.ok(variation.frameMs < after.actions.idle.beats_ms.at(-1));
    assert.deepEqual(after.parts, original.parts);
    if (id === 'anime') {
      const { front } = after.representations;
      const old = original.representations.front;
      assert.deepEqual(after.actions, original.actions);
      for (const [key, color] of Object.entries(old.palette)) assert.equal(front.palette[key], color);
      for (const [i, layer] of front.layers.entries()) {
        if (layer.part !== 'streamers') assert.deepEqual(layer, old.layers[i]);
        else for (const [j, frame] of layer.frames.entries()) {
          const tokens = rows => rows.flatMap(row => row.match(/../g));
          const prev = tokens(old.layers[i].frames[j]);
          const next = tokens(frame);
          assert.ok(next.some(k => k.startsWith('s')));
          assert.deepEqual(next.map(k => k === '..'), prev.map(k => k === '..'));
          assert.ok(next.every(k => k === '..' || front.palette[k]));
        }
      }
    } else if (id === 'isometric') {
      const old = original.representations.solid.nodes;
      const nodes = after.representations.solid.nodes;
      assert.deepEqual(after.actions, original.actions);
      for (const key in old) if (key !== 'bell_tower') assert.deepEqual(nodes[key], old[key]);
      const patches = nodes.bell_tower.patches;
      assert.equal(Object.keys(patches).filter(k => k.startsWith('loft_')).length, 70);
      assert.deepEqual(patches.deck, old.bell_tower.patches.deck);
      assert.ok(patches.loft_ridge_209.center[2] > patches.ridge_209.center[2]);
      assert.ok(Math.abs(patches.spire.center[2] - patches.loft_ridge_209.center[2] - 1.65) < 1e-6);
    } else {
      const { angles_deg, beats_ms } = after.actions.idle;
      assert.deepEqual(after.representations, original.representations);
      assert.deepEqual(after.actions.idle.param_tracks, original.actions.idle.param_tracks);
      assert.equal(angles_deg.east[beats_ms.indexOf(3500)], 14);
      for (const [i, ms] of beats_ms.entries()) {
        assert.equal(angles_deg.west[i] + angles_deg.east[i], 0);
        if (ms < 3500 || ms > 4480) assert.equal(angles_deg.east[i], original.actions.idle.angles_deg.east[i]);
      }
    }
  }
});

test('prepared entries retain the camera, authoring restrictions and the original asset when opened', () => {
  const [river, study] = preparedAssets([
    { id: 'bianhe-particles', en: 'Bian River', zh: '汴河行旅', group: 'scenes', localOnly: true,
      actor: 'dyer_0', preset: 'scroll', spec: '40 s · 32 surfaces', frame: [1220, 502], bytes: 4096 },
    { id: 'study-cherry-companion-front', en: 'Cherry Companion', zh: '樱桃伙伴', group: 'studies', localOnly: true,
      pixels: true, license: 'Non-commercial demonstration only', actor: 'hero_sprite', startClip: 'wave', spec: '1254x1254', bytes: 1024 },
  ], url);
  assert.equal(river.bundleUrl, '/voxlet/playground/bianhe-particles.vxc');
  assert.equal(river.defaultPreset, 'scroll');
  assert.deepEqual(river.frame, [1220, 502]);
  assert.equal(river.localOnly, true);
  assert.equal(resolveAsset([river, study], river.bundleUrl), river);
  assert.equal(resolveAsset([river, study], study.label), study);
  assert.equal(study.category, '2d-sprite');
  assert.equal(study.notice, 'Non-commercial demonstration only');
  assert.equal(study.startClip, 'wave');
  const items = [river, study];
  assert.deepEqual(search(items, ' 清明上河图   RIVER '), [river]);
  assert.deepEqual(search(items, '樱桃 CHERRY'), [study]);
  assert.deepEqual(search(items, '樱桃 清明上河图'), []);
});

test('an older local index cannot restore removed scenes, loose parts or studies', () => {
  const records = [
    ...['bianhe-particles', 'bianhe-gallery', 'bianhe', 'qingming-rainbow-bridge', 'dock']
      .map(id => ({ id, group: 'scenes' })),
    { id: 'bianhe-part-bridge', group: 'parts' },
    ...['bust-solid', 'flex-shell', 'vessel-solid', 'voxbot-solid', 'voxbot-front', 'inspector-solid',
      'inspector-front', 'deepseek-whale-front', 'cherry-companion-front']
      .map(key => ({ id: 'study-' + key, group: 'studies' })),
  ].map(row => ({ ...row, en: row.id, zh: row.id, spec: 'preview', bytes: 1024 }));
  const assets = preparedAssets(records, url);
  assert.deepEqual(assets.map(a => a.id), ['bianhe-particles', 'study-cherry-companion-front']);
  assert.deepEqual(search(assets, '清明上河图').map(item => item.id), ['bianhe-particles']);
  assert.deepEqual(search(assets, '虹桥'), []);
});

test('archived studies remain addressable without duplicating the featured art in Materials', () => {
  assert.equal(STYLE_ASSETS.length, 10);
  assert.deepEqual(STYLE_ASSETS.filter(a => !activeStudies.includes(a)).map(a => a.id),
    ['style-hibit-3d', 'style-isometric', 'style-particle', 'style-voxel']);
  for (const asset of STYLE_ASSETS) {
    assert.equal(asset.bundleBytes, undefined);
    assert.equal(resolveAsset(STYLE_ASSETS, asset.id), asset);
    assert.equal(asset.dayImage, '/playground/styles/' + asset.study.id + '.png');
    assert.equal(asset.nightImage, asset.dayImage);
    const study = new URL('../../../examples/styles/' + asset.study.id + '/', import.meta.url);
    const cast = JSON.parse(readFileSync(new URL('cast.json', study)));
    assert.ok(cast.cameras.length);
    assert.ok(JSON.parse(readFileSync(new URL('entity.json', study))).representations[cast.assets.base.rep]);
  }
});

test('the single asset search supports Chinese, English and multiword keywords', () => {
  for (const asset of activeStudies) {
    for (const name of [...asset.study.title, ...asset.study.caption]) assert.ok(search(activeStudies, name).includes(asset));
  }
  assert.deepEqual(search(activeStudies, '角色 动效').map(i => i.id), ['style-anime']);
  assert.deepEqual(search(activeStudies, 'places cozy').map(i => i.id), ['style-cozy']);
  assert.deepEqual(search(activeStudies, '清明上河图'), []);
  assert.deepEqual(search(activeStudies, '展翅滑翔'), []);
  assert.ok(matchesAsset({id: 'shanhai-jiuwei', shanhaiDrawing: 'jiuwei'}, '山海经 九尾', '九尾小灵狐'));
  assert.ok(matchesAsset({id: 'featured-hibit-3d'}, '枪 检视'));
  assert.ok(matchesAsset({id: 'featured-particle'}, '蝴蝶 黑洞'));
});
