import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createLakeBackdrop, lakeCanvas } from '../src/features/exporter/lake.ts';
import { createPerformance } from '../src/features/projects/performance.ts';
import { duskGrid, lakeArt, lakeBase, lakeFrame, lakeSampling, lakeScene, lakeThumbnail } from '../src/registries/featured/lake.ts';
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
  assert.match(lakeScene, /playground\/featured-lake\.vxc$/);
  assert.ok(lakeThumbnail.includes(lakeArt));
  for (const { id } of spirits) {
    const look = featuredPresentation('shanhai-' + id);
    assert.equal(look.background, lakeBase);
    assert.equal(look.lake, true);
    assert.equal(featuredPresentation('import-3', 'shanhai_' + id + '-stage'), look);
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

// Exercise the SDK's compositor and frame submission, substituting only the native bindings.
function nativeLake(t, { frames = [], draws = [], onCreate } = {}) {
  const before = { document: globalThis.document, fetch: globalThis.fetch };
  t.after(() => Object.assign(globalThis, before));
  const calls = {
    captures: [], grids: [], quads: [], packets: [], steps: [], frees: [], sampling: [], urls: [],
  };
  globalThis.fetch = async url => {
    calls.urls.push(url);
    return new Response(new Uint8Array([86, 88, 67, 49]));
  };
  globalThis.document = { createElement: () => ({ width: 0, height: 0, remove() {} }) };
  function engine(kind) {
    return {
      getInspectionMetaJson: () => JSON.stringify({
        bundleId: 'shanhai_jiuwei-stage', actorId: 'hero', clips: [], sockets: [],
      }),
      loadVxc() {}, resize() {},
      setSurfelSampling(...args) { calls.sampling.push(args); },
      sendPacket(packet) { calls.packets.push(JSON.parse(packet)); },
      stepObserved(dt) {
        calls.steps.push(dt);
        return JSON.stringify({ frame: (frames.shift() ?? true) ? {} : null, events: [] });
      },
      stepDeterministic(dt) { calls.steps.push(dt); },
      free() { calls.frees.push(kind); },
    };
  }
  const wasm = {
    WasmVoxletEngine: {
      createHeadless: () => engine('headless'),
      async createOnCanvas() { onCreate?.(); return engine('engine'); },
    },
    WasmVoxletCompositor: {
      async createOnCanvas() {
        return {
          capture(id, source) { calls.captures.push([id, source.width, source.height]); },
          uploadGrid(...grid) { calls.grids.push(grid); },
          draw(w, h, data) {
            // Native quad stride and positions are in normalized canvas coordinates.
            calls.quads.push(Array.from({ length: data.length / 32 }, (_, i) => {
              const q = data.subarray(i * 32);
              return {
                layer: q[12], alpha: q[11], nearest: !!q[16],
                bounds: [...q.subarray(0, 4)].map((v, j) => Math.round(v * (j % 2 ? h : w))),
              };
            }));
            return draws.shift() ?? true;
          },
          free() { calls.frees.push('compositor'); },
        };
      },
    },
  };
  return { wasm, calls };
}

const square = { width: 720, height: 720 };

test('square stills center a fitted wide sprite unchanged and dim a single native lake capture', async t => {
  const { wasm, calls } = nativeLake(t, { frames: [false, true] });
  const output = await lakeCanvas(square, wasm);
  const frame = { width: 720, height: 405 };
  assert.deepEqual(calls.urls, [lakeScene]);
  assert.deepEqual(calls.steps, [0, 0]);
  assert.deepEqual(calls.frees, ['engine']);
  assert.deepEqual(calls.sampling, [[lakeSampling.detail, lakeSampling.particleBudget]]);
  assert.deepEqual(calls.packets.at(-1), { cmd: 'setCamera', ...qingqiuCamera });
  assert.deepEqual(calls.grids, [[2, duskGrid.width, duskGrid.height, duskGrid.rgba]]);
  assert.equal(output.draw(frame, .75), output.canvas);
  assert.deepEqual(calls.quads[0], [
    { layer: 0, alpha: 1, nearest: false, bounds: [0, 0, 720, 720] },
    { layer: 1, alpha: 1, nearest: false, bounds: [-280, 0, 1280, 720] },
    { layer: 2, alpha: .25, nearest: false, bounds: [0, 0, 720, 720] },
    { layer: 3, alpha: 1, nearest: true, bounds: [0, 158, 720, 405] },
  ]);
  output.draw(square);
  assert.deepEqual(calls.quads[1].map(q => q.layer), [3]);
  output.draw(square, 1);
  assert.deepEqual(calls.quads[2].map(q => q.layer), [0, 1, 3]);
  assert.deepEqual(calls.captures, [[1, ...lakeFrame], [3, 720, 405], [3, 720, 720], [3, 720, 720]]);
  output.close();
  output.close();
  assert.deepEqual(calls.frees, ['engine', 'compositor']);
  assert.throws(() => output.draw(frame, .75), /closed/);
});

test('an export retries the same composition once and rejects blank or stale frames', async t => {
  const { wasm, calls } = nativeLake(t, { draws: [false, true, false, false] });
  const output = await lakeCanvas(square, wasm);
  assert.equal(output.draw(square, 1), output.canvas);
  assert.deepEqual(calls.quads[0], calls.quads[1]);
  assert.throws(() => output.draw(square, .4), /present lake export/);
  assert.throws(() => output.draw({ width: 0, height: 405 }, .75), /foreground dimensions/);
  assert.equal(calls.quads.length, 4);
  assert.equal(calls.captures.length, 3);
  output.close();
});

test('the live backdrop reports a skipped draw and reuses its plate across resizes', async t => {
  const { wasm, calls } = nativeLake(t, { draws: [false, false, true] });
  const canvas = {};
  const renderer = await createLakeBackdrop(canvas, wasm);
  assert.equal(renderer.draw(320, 180, 1), false);
  assert.equal(renderer.draw(640, 360, .5), true);
  assert.deepEqual(canvas, { width: 640, height: 360 });
  assert.deepEqual(calls.captures, [[1, ...lakeFrame]]);
  assert.deepEqual(calls.quads.at(-1).map(q => q.layer), [0, 1, 2]);
  renderer.close();
});

test('skipped lake input frees both native resources without capturing an empty plate', async t => {
  const { wasm, calls } = nativeLake(t, { frames: [false, false] });
  await assert.rejects(lakeCanvas(square, wasm), /lake composition input/);
  assert.deepEqual(calls.captures, []);
  assert.deepEqual(calls.frees, ['engine', 'compositor']);
});

test('cancellation during engine creation discards late resources exactly once', async t => {
  const controller = new AbortController();
  const { wasm, calls } = nativeLake(t, { onCreate: () => controller.abort() });
  await assert.rejects(lakeCanvas(square, wasm, controller.signal), { name: 'AbortError' });
  assert.deepEqual(calls.captures, []);
  assert.deepEqual(calls.frees, ['compositor', 'engine']);
});

test('a copied sprite project retries skipped foreground at zero delta and dispatches night cues once', async t => {
  const { wasm, calls } = nativeLake(t, { frames: [true, true, false, true, true, false, false] });
  const project = {
    primary: { id: 'copy', bytes: new Uint8Array() }, targets: [],
    scene: {
      actor: 'hero', time: 0, night: .25, upscale: 1, camera: qingqiuCamera,
      params: {}, equipment: {}, layers: {}, style: { transparent_bg: false }, surface: {}, transition: {},
    },
    board: { duration_ms: 200, transparent_bg: false, events: [
      { time_ms: 40, event: { kind: 'night_blend', value: .75 } },
    ] },
  };
  const player = await createPerformance(wasm, project, square, new AbortController().signal);
  player.render(0);
  player.render(40);
  assert.deepEqual(calls.steps, [0, 0, 40, 0, 0]);
  assert.deepEqual(calls.quads.map(frame => frame[2].alpha), [.75, .25]);
  assert.equal(calls.packets.filter(p => p.cmd === 'setNightBlend' && p.value === .75).length, 1);
  assert.throws(() => player.render(80), /lake composition input/);
  assert.equal(calls.captures.length, 3);
  player.close();
  const transparent = await createPerformance(wasm, {
    ...project, board: { ...project.board, transparent_bg: true },
  }, square, new AbortController().signal);
  transparent.render(0);
  assert.deepEqual(calls.urls, [lakeScene]);
  assert.equal(calls.quads.length, 2);
  transparent.close();
});
