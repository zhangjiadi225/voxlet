import assert from 'node:assert/strict';
import test from 'node:test';
import { existsSync } from 'node:fs';
import { filterItems, playgroundItems, preparedAssets } from '../src/registries/playground.ts';
import { SHOWCASE_ITEMS, STUDIO_EXAMPLES } from '../src/registries/showcaseRegistry.ts';
import { STYLE_ASSETS } from '../src/registries/styleStudies.ts';

const url = path => '/voxlet/' + path;
const airmail = { en: 'Airmail', zh: '云端邮差', image: 'airmail.png' };
const browse = (assets, prepared = true) =>
  playgroundItems(assets, url, a => a.labelZh ?? a.label, airmail, prepared);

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
  assert.equal(study.category, '2d-sprite');
  assert.equal(study.notice, 'Non-commercial demonstration only');
  assert.equal(study.startClip, 'wave');
  const items = browse([river, study]);
  assert.equal(filterItems(items, ' 清明上河图   RIVER ')[0].action.asset, river);
  assert.equal(filterItems(items, '樱桃 CHERRY')[0].action.asset, study);
  assert.deepEqual(filterItems(items, '樱桃 清明上河图'), []);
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
  const items = browse(assets);
  assert.deepEqual(filterItems(items, '清明上河图').map(item => item.key), ['bianhe-particles']);
  assert.deepEqual(filterItems(items, '虹桥'), []);
});

test('editable drawings use their own preview and action even when the playback title matches', () => {
  const fox = { id: 'shanhai-jiuwei', label: 'Fox', dayImage: 'sprite.png', bundleUrl: 'fox.vxc',
    specBadge: '20f', shanhaiDrawing: 'jiuwei' };
  const items = browse([fox, { id: 'imported', bundleBytes: new Uint8Array(1) }]);
  assert.ok(!items.some(item => item.key === 'imported'));
  const [sprite, source] = filterItems(items, 'fox');
  assert.equal(sprite.action.asset, fox);
  assert.equal(source.image, '/voxlet/playground/source-jiuwei.png');
  assert.deepEqual(source.action, { type: 'drawing', source: 'jiuwei' });
  assert.equal(filterItems(browse([fox], false), 'fox recolor')[0].image, fox.dayImage);
  assert.deepEqual(filterItems(items, '云端邮差')[0].action, { type: 'drawing' });
});

test('registered storyboards, live controls and the video viewer stay available without generated bundles', () => {
  const covers = [...new Set(SHOWCASE_ITEMS.map(demo => demo.cover))];
  const video = { id: 'video', label: 'Comparison', specBadge: '60fps', videoCompare: {} };
  const items = browse([...covers.map(id => ({ id, label: id, specBadge: '', bundleUrl: id + '.vxc' })), video], false);
  assert.deepEqual(items.filter(i => i.group === 'storyboards').map(i => i.action.example), STUDIO_EXAMPLES);
  assert.deepEqual(items.filter(i => i.group === 'live').map(i => i.action.id),
    [...SHOWCASE_ITEMS.map(d => d.id), 'density', 'mesh']);
  assert.equal(filterItems(items, '视频对比')[0].action.asset, video);
  assert.equal(new Set(items.map(i => i.key)).size, items.length);
});

test('library styles share previews with the gallery and loading a scene does not duplicate a card', () => {
  assert.equal(STYLE_ASSETS.length, 10);
  assert.deepEqual(STYLE_ASSETS.filter(a => a.category === '3d-voxel').map(a => a.study.id),
    ['hibit-3d', 'isometric', 'particle', 'voxel']);
  const gallery = browse(STYLE_ASSETS.map(a => ({ ...a, bundleBytes: new Uint8Array(1) })), false);
  for (const asset of STYLE_ASSETS) {
    assert.equal(asset.bundleBytes, undefined);
    const matches = gallery.filter(item => item.key === asset.id);
    assert.equal(matches.length, 1);
    assert.equal(matches[0].image, asset.dayImage);
    assert.equal(matches[0].action.study, asset.study);
  }
  assert.deepEqual(filterItems(gallery, 'cod 检视').map(i => i.key), ['style-hibit-3d']);
  assert.deepEqual(filterItems(gallery, '粒子动画').map(i => i.key), ['style-particle']);
});

test('style choices have independent previews, bilingual discovery and no automatic application', () => {
  const styles = browse([], false).filter(i => i.group === 'styles');
  assert.equal(styles.length, 10);
  for (const item of styles) {
    assert.equal(item.action.type, 'style');
    assert.ok(item.image.endsWith('/' + item.action.study.id + '/preview.png'));
    assert.ok(existsSync(new URL(item.image)));
    assert.ok(item.action.study.interests.length);
    for (const name of item.title) assert.ok(filterItems(styles, name).includes(item));
  }
  assert.deepEqual(filterItems(styles, '粒子 动效').map(i => i.key), ['style-particle']);
  assert.deepEqual(filterItems(styles, 'places cozy').map(i => i.key), ['style-cozy']);
  assert.deepEqual(filterItems(styles, '清明上河图'), []);
});
