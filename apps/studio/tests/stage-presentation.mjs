import assert from 'node:assert/strict';
import { test } from 'node:test';
import { lakeCanvas } from '../src/features/exporter/lake.ts';
import { duskStops, lakeArt, lakeThumbnail } from '../src/registries/featured/lake.ts';
import { prepareStage, visitorCamera } from '../src/features/playground/stage.ts';
import { spirits } from '../src/registries/featured/bestiary.ts';
import { portCamera } from '../src/registries/featured/nightport.ts';
import { qingqiuCamera } from '../src/registries/featured/qingqiu.ts';
import { featuredPresentation, previewRenderStyle, rawArtwork } from '../src/registries/featured/presentation.ts';

const showroom = { target: [0, 0, 0], yaw_rad: .5, pitch_rad: .3, ortho_height_voxels: 80 };

function open(id, camera = showroom) {
  const packets = [];
  const stage = {
    getInspectionMeta: () => ({ actorId: 'actor', camera, clips: [] }),
    sendPacket: packet => packets.push(packet),
  };
  const result = prepareStage(stage, id);
  return { ...result, packet: cmd => packets.find(item => item.cmd === cmd) };
}

test('lake and every pair of spirits share the full-detail, unlit artwork and opening shot', () => {
  const lake = featuredPresentation('featured-qingqiu-lake');
  assert.match(lake.background, /#001323/);
  assert.deepEqual(lake.sampling, { detail: 'full', particleBudget: 1_500_000 });
  assert.ok(lake.raw);
  assert.equal(lake.camera, qingqiuCamera);
  assert.equal(open('qingqiu').camera, lake.camera);
  for (const { id } of spirits) {
    assert.equal(featuredPresentation(id === 'jiuwei' ? 'featured-qingqiu' : 'featured-qingqiu-' + id), lake);
  }
  const dress = featuredPresentation('featured-regalia');
  assert.equal(dress.background, lake.background);
  assert.equal(dress.camera, undefined);
  assert.equal(open('regalia').camera, showroom);
});

test('all ten sprite previews share the lake without borrowing the 3D camera or sampling', () => {
  for (const { id } of spirits) {
    const look = featuredPresentation('shanhai-' + id);
    assert.match(look.background, /playground\/featured-lake\.png/);
    assert.equal(featuredPresentation('import-3', 'shanhai_' + id + '-stage'), look);
    assert.ok(lakeThumbnail.endsWith(look.background));
    assert.equal(previewRenderStyle({ transparent_bg: false }, look).transparent_bg, true);
    assert.equal(look.raw, false);
    assert.equal(look.camera, undefined);
    assert.equal(look.sampling, undefined);
  }
  assert.equal(featuredPresentation('shanhai-unknown'), undefined);
});

test('city and courier follow the Playground shot while the butterfly and rifle retain lit shading', () => {
  const city = open('isometric', portCamera);
  assert.equal(city.camera, portCamera);
  assert.equal(city.packet('setNightBlend').value, featuredPresentation('featured-isometric').night);
  assert.equal(city.packet('setSurfelStyle').use_compute_skin, true);
  assert.equal(open('anime').camera, visitorCamera);
  assert.equal(featuredPresentation('featured-anime').camera, visitorCamera);
  assert.equal(featuredPresentation('featured-anime').sampling, undefined);
  for (const id of ['particle', 'hibit-3d']) {
    const look = featuredPresentation('featured-' + id);
    assert.equal(look.raw, false);
    assert.equal(look.sampling, undefined);
    assert.equal(open(id).packet('setCamera'), undefined);
  }
});

test('saved project IDs are disposable, legacy style studies retain their own rendering', () => {
  for (const id of ['wanling', 'qingqiu', 'vertical-city', 'starbridge-stage', 'regalia']) {
    assert.equal(rawArtwork('import-copy-0', id), true);
  }
  for (const id of ['study-particle', 'study-hibit-3d', 'study-anime', 'other']) {
    assert.equal(featuredPresentation('import-copy-0', id), undefined);
  }
  assert.equal(featuredPresentation('featured-qingqiu-unknown'), undefined);
  assert.equal(featuredPresentation('style-particle'), undefined);
  assert.equal(open('other').packet('setSurfelStyle'), undefined);
});

test('the editor backdrop leaves saved render settings and explicit transparency intact', () => {
  const look = featuredPresentation('featured-qingqiu-lake');
  const source = Object.freeze({ transparent_bg: false, parallax_strength: .8, dof_strength: .25, sprite_lighting: .65 });
  const transparent = { ...source, transparent_bg: true };
  assert.deepEqual(previewRenderStyle(source, look), transparent);
  assert.equal(previewRenderStyle(transparent, look), transparent);
  assert.equal(previewRenderStyle(source), source);
  assert.equal(source.transparent_bg, false);
});

test('square stills center a fitted wide sprite unchanged and dim the lake independently', async t => {
  const calls = [];
  const stops = [];
  const ctx = {
    drawImage(image, ...args) { calls.push([image.src, ...args]); },
    createLinearGradient() { return { addColorStop: (...args) => stops.push(args) }; },
    fillRect() { calls.push(['tint', this.globalAlpha]); },
    clearRect() { calls.push(['clear']); },
  };
  const before = { Image: globalThis.Image, document: globalThis.document };
  t.after(() => Object.assign(globalThis, before));
  globalThis.Image = class { naturalWidth = 1600; naturalHeight = 900; async decode() {} };
  globalThis.document = { createElement: () => ({ getContext: () => ctx }) };
  const output = await lakeCanvas({ width: 720, height: 720 });
  const frame = { src: 'cub', width: 720, height: 405 };
  assert.equal(output.draw(frame, .75), output.canvas);
  assert.deepEqual(stops, duskStops);
  assert.deepEqual(calls, [[lakeArt, -280, 0, 1280, 720], ['tint', .25], ['cub', 0, 158]]);
  assert.equal(ctx.globalAlpha, 1);
  calls.length = 0;
  output.draw({ src: 'full', width: 720, height: 720 });
  assert.deepEqual(calls, [['clear'], ['full', 0, 0]]);
});
