import assert from 'node:assert/strict';
import test from 'node:test';
import { existsSync } from 'node:fs';
import { filterItems, playgroundItems, preparedAssets } from '../src/registries/playground.ts';
import { SHOWCASE_ITEMS, STUDIO_EXAMPLES } from '../src/registries/showcaseRegistry.ts';

const url = path => '/voxlet/' + path;
const airmail = { en: 'Airmail', zh: '云端邮差', image: 'airmail.png' };
const browse = (assets, prepared = true) =>
  playgroundItems(assets, url, a => a.labelZh ?? a.label, airmail, prepared);

test('prepared entries retain the camera, authoring restrictions and the original asset when opened', () => {
  const [river, study] = preparedAssets([
    { id: 'bianhe-particles', en: 'Bian River', zh: '汴河行旅', group: 'scenes', localOnly: true,
      actor: 'dyer_0', preset: 'scroll', spec: '40 s · 32 surfaces', frame: [1220, 502], bytes: 4096 },
    { id: 'study-inspector-front', en: 'Beacon', zh: '巡检机器人', group: 'studies', localOnly: false,
      pixels: true, license: 'MIT', actor: 'hero_sprite', startClip: 'wave.r', spec: '64x52', bytes: 1024 },
  ], url);
  assert.equal(river.bundleUrl, '/voxlet/playground/bianhe-particles.vxc');
  assert.equal(river.defaultPreset, 'scroll');
  assert.deepEqual(river.frame, [1220, 502]);
  assert.equal(river.localOnly, true);
  assert.equal(study.category, '2d-sprite');
  assert.equal(study.notice, 'MIT');
  assert.equal(study.startClip, 'wave.r');
  const items = browse([river, study]);
  assert.equal(filterItems(items, ' 虹桥   RIVER ')[0].action.asset, river);
  assert.equal(filterItems(items, '巡检 BEACON')[0].action.asset, study);
  assert.deepEqual(filterItems(items, '巡检 虹桥'), []);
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
