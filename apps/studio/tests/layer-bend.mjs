import assert from 'node:assert/strict';
import { test } from 'node:test';
import { unzipSync, zipSync } from 'fflate';
import {
  applyScene, captureScene, isMaskSource, mergeLayerOverride, restoreScene,
} from '../src/playback/scene.ts';
import { EMPTY_STORYBOARD } from '../src/playback/storyboard.ts';
import { packProject, unpackProject } from '../src/features/projects/archive.ts';
import { hiddenLayerFrame, validateProject } from '../src/features/projects/performance.ts';

const VXC_V6 = new Uint8Array([86, 88, 67, 49, 6, 0, 0, 0]);
const CAMERA = { target: [0, 0, 0], yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 40 };
const SETTINGS = {
  night: 0,
  upscale: 1,
  secondary: false,
  fitFrame: false,
  transition: {
    p1x: 0.22, p1y: 1, p2x: 0.36, p2y: 1, duration_ms: 480,
    arc_strength: 0.42, subframe_smooth: false, clip_morph: true,
  },
  style: { transparent_bg: false, parallax_strength: 0, sprite_lighting: 0.5, dof_strength: 0 },
  surface: { outline: null, lod_bias: 1, use_compute_skin: false },
};

const baseLayer = (part, extra = {}) => ({
  part,
  parent: null,
  pivot: [8, 8],
  frames: 1,
  frame: 0,
  hidden: false,
  dx: 0,
  dy: 0,
  angle: 0,
  scale: 1,
  frameOverride: null,
  hiddenOverride: null,
  ...extra,
});

function makeScene(overrides = {}) {
  return {
    ...SETTINGS,
    camera: CAMERA,
    actor: 'hero',
    clip: null,
    time: 0,
    equipment: {},
    palette: [],
    params: {},
    layers: {},
    ...overrides,
  };
}

function makeProject(scene) {
  return {
    title: 'Bend Test',
    scene,
    board: EMPTY_STORYBOARD,
    primary: {
      id: 'hero-src',
      bytes: VXC_V6,
      category: '2d-sprite',
      hasParallax: false,
      label: 'Hero',
      notice: 'MIT',
      upscale: 1,
      localOnly: false,
    },
    targets: [],
  };
}

async function decodeManifest(blob) {
  const files = unzipSync(new Uint8Array(await blob.arrayBuffer()));
  return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(files['project.json']));
}

async function tamperManifest(blob, rewrite) {
  const files = unzipSync(new Uint8Array(await blob.arrayBuffer()));
  const text = new TextDecoder('utf-8', { fatal: true }).decode(files['project.json']);
  files['project.json'] = new TextEncoder().encode(rewrite(text));
  return new Blob([zipSync(files, { level: 0 })], { type: 'application/zip' });
}

test('isMaskSource and mergeLayerOverride protect mask sources and preserve or clear bend', () => {
  const layers = [
    baseLayer('face', { maskOnly: true }),
    baseLayer('eye', { mask: 'face', dx: 2, dy: -1, angle: 15, scale: 1.2, bend: [3, -2.5] }),
    baseLayer('hair'),
  ];

  assert.equal(isMaskSource(layers, 'face'), true);
  assert.equal(isMaskSource(layers, 'eye'), false);
  assert.equal(isMaskSource(layers, 'hair'), false);
  assert.equal(isMaskSource(layers, ''), false);

  // Editing unrelated transforms preserves existing bend and leaves animated channels unpinned.
  const moved = mergeLayerOverride(layers[1], { dx: 5 }, layers);
  assert.deepEqual(moved, {
    dx: 5, dy: -1, angle: 15, scale: 1.2, frame: undefined, hidden: undefined, bend: [3, -2.5],
  });

  // Explicit undefined and [0, 0] clear bend while keeping other offsets and omitting the key.
  const clearedUndefined = mergeLayerOverride(layers[1], { bend: undefined }, layers);
  assert.equal(Object.hasOwn(clearedUndefined, 'bend'), false);
  assert.equal(clearedUndefined.dx, 2);

  const clearedZero = mergeLayerOverride(layers[1], { bend: [0, 0] }, layers);
  assert.equal(Object.hasOwn(clearedZero, 'bend'), false);
  assert.equal(clearedZero.dy, -1);

  // Unbent layers do not gain a bend property.
  const plainEdit = mergeLayerOverride(layers[2], { angle: 10 }, layers);
  assert.equal(Object.hasOwn(plainEdit, 'bend'), false);

  // Mask sources cannot be bent (even to [0, 0]), but allow non-bend edits.
  assert.throws(() => mergeLayerOverride(layers[0], { bend: [1, 0] }, layers), /mask source/);
  assert.throws(() => mergeLayerOverride(layers[0], { bend: [0, 0] }, layers), /mask source/);
  const maskMove = mergeLayerOverride(layers[0], { dx: 1 }, layers);
  assert.equal(maskMove.dx, 1);
  assert.equal(Object.hasOwn(maskMove, 'bend'), false);

  // Non-finite bend values are rejected.
  assert.throws(() => mergeLayerOverride(layers[2], { bend: [NaN, 0] }, layers), /finite/);
  assert.throws(() => mergeLayerOverride(layers[2], { bend: [0, Infinity] }, layers), /finite/);
});

test('captureScene keeps bend-only layers and preserves multi-actor bend', () => {
  const singleMeta = {
    actorId: 'hero', bundleId: 'b', loadGeneration: 1, clips: [], camera: CAMERA, actors: [{ id: 'hero' }],
  };
  const captured = captureScene({
    getInspectionMeta: () => singleMeta,
    getPlaybackTelemetry: () => null,
    getLiveLayers: () => [
      baseLayer('bent', { bend: [2.5, -1.25] }),
      baseLayer('plain'),
      baseLayer('zero', { bend: [0, 0] }),
      baseLayer('shifted', { dx: 4 }),
    ],
  }, singleMeta, SETTINGS);

  assert.deepEqual(captured.layers.bent.bend, [2.5, -1.25]);
  assert.equal(Object.hasOwn(captured.layers, 'plain'), false);
  assert.equal(Object.hasOwn(captured.layers, 'zero'), false);
  assert.equal(Object.hasOwn(captured.layers.shifted, 'bend'), false);

  const castMeta = {
    actorId: 'left', bundleId: 'duet', loadGeneration: 4, clips: [], camera: CAMERA,
    actors: [{ id: 'left' }, { id: 'right' }],
  };
  const cast = captureScene({
    getInspectionMeta: () => castMeta,
    getActorOverrides: () => ({
      loadGeneration: 4,
      actors: [
        {
          actorId: 'left', clipId: null, timeMs: 0, equipment: {}, palette: [], params: {},
          layers: { sleeve: { dx: 0, dy: 0, angle: 0, scale: 1, bend: [1.5, 0] } },
        },
        {
          actorId: 'right', clipId: null, timeMs: 0, equipment: {}, palette: [], params: {},
          layers: { cuff: { dx: 0, dy: 0, angle: 0, scale: 1, bend: [-2, 3] } },
        },
      ],
    }),
  }, castMeta, SETTINGS);

  assert.deepEqual(cast.layers.sleeve.bend, [1.5, 0]);
  assert.deepEqual(cast.actors.right.layers.cuff.bend, [-2, 3]);
});

test('applyScene and restoreScene block old runtimes from dropping bend and confirm f32 round-trip', () => {
  const bentScene = makeScene({
    layers: {
      arm: { dx: 0, dy: 0, angle: 0, scale: 1, bend: [1.1, -2.3] },
    },
  });
  const secondaryBentScene = makeScene({
    actors: {
      sidekick: {
        clip: null, time: 0, equipment: {}, palette: [], params: {},
        layers: { scarf: { dx: 0, dy: 0, angle: 0, scale: 1, bend: [0.5, 1.5] } },
      },
    },
  });

  const makeStage = ({ caps, liveBend = [Math.fround(1.1), Math.fround(-2.3)], reject } = {}) => {
    let actorId = 'hero';
    const calls = [];
    return {
      calls,
      get actorId() { return actorId; },
      setInspectActor(id) { actorId = id; calls.push(['inspect', id]); },
      getInspectionMeta: () => ({
        actorId, bundleId: 'b', loadGeneration: 1, clips: [], camera: CAMERA,
        actors: [{ id: 'hero' }, { id: 'sidekick' }],
      }),
      sendPackets(packets) { calls.push(['packets', actorId, packets.length]); },
      setPixelUpscale(scale) { calls.push(['upscale', scale]); },
      stepDeterministic(dt) { calls.push(['step', dt]); },
      setLayerOverride(actor, part, edit) {
        calls.push(['layer', actor, part, edit]);
        if (reject) throw reject;
      },
      getLiveLayers: () => liveBend ? [baseLayer('arm', { bend: liveBend })] : [baseLayer('arm')],
      ...(caps !== undefined ? { getRuntimeCapabilities: () => caps } : {}),
    };
  };

  // Capable runtime accepts Math.fround-rounded f32 readback.
  const okStage = makeStage({ caps: { layerBend: true } });
  restoreScene(okStage, bentScene);
  assert.ok(okStage.calls.some(c => c[0] === 'step' && c[1] === 0));

  // Old runtimes (layerBend false, missing flag, or missing getRuntimeCapabilities) fail before mutating.
  for (const caps of [{ layerBend: false }, {}]) {
    for (const scene of [bentScene, secondaryBentScene]) {
      const oldApply = makeStage({ caps });
      assert.throws(() => applyScene(oldApply, scene), /runtime/);
      assert.equal(oldApply.calls.length, 0);

      const oldRestore = makeStage({ caps });
      assert.throws(() => restoreScene(oldRestore, scene), /runtime/);
      assert.equal(oldRestore.calls.length, 0);
    }
  }

  const noCaps = makeStage({ caps: undefined });
  assert.throws(() => applyScene(noCaps, bentScene), /runtime/);
  assert.throws(() => restoreScene(noCaps, bentScene), /runtime/);
  assert.equal(noCaps.calls.length, 0);
  const noLayers = makeStage({ caps: { layerBend: true } });
  delete noLayers.getLiveLayers;
  assert.throws(() => applyScene(noLayers, secondaryBentScene), /runtime/);
  assert.throws(() => restoreScene(noLayers, secondaryBentScene), /runtime/);
  assert.equal(noLayers.calls.length, 0);

  // Runtime that claims support yet drops bend during readback is rejected.
  const dropping = makeStage({ caps: { layerBend: true }, liveBend: null });
  assert.throws(() => applyScene(dropping, bentScene), /runtime/);

  // Backend rejection propagates cleanly and restores focused actor.
  const rejected = makeStage({ caps: { layerBend: true }, reject: Error('invalid bend or mask source on \'scarf\'') });
  assert.throws(() => applyScene(rejected, secondaryBentScene), /invalid bend/);
  assert.equal(rejected.actorId, 'hero');

  // Legacy unbent scenes remain accepted even without getRuntimeCapabilities or getLiveLayers.
  const legacyScene = makeScene({
    layers: { arm: { dx: 1, dy: 0, angle: 0, scale: 1 } },
  });
  const legacyCalls = [];
  restoreScene({
    setInspectActor() {},
    getInspectionMeta: () => ({ actorId: 'hero', bundleId: 'b', loadGeneration: 1, clips: [], camera: CAMERA }),
    sendPackets() {},
    setPixelUpscale(scale) { legacyCalls.push(scale); },
    setLayerOverride(actor, part, edit) { legacyCalls.push([actor, part, edit]); },
    stepDeterministic(dt) { legacyCalls.push(dt); },
  }, legacyScene);
  assert.deepEqual(legacyCalls, [1, ['hero', 'arm', { dx: 1, dy: 0, angle: 0, scale: 1 }], 0]);
});

test('project preflight requires bend support and the matching actor and part in engine readback', () => {
  const scene = makeScene({ actors: { sidekick: {
    clip: null, time: 0, equipment: {}, palette: [], params: {},
    layers: { scarf: { bend: [1.1, -2.3] } },
  } } });
  function check(overrides, input = scene) {
    let actorId = 'hero';
    const calls = [];
    const engine = {
      loadVxc() {},
      setInspectActor(id) { actorId = id; },
      getInspectionMetaJson: () => JSON.stringify({ actorId, bundleId: 'duet', clips: [] }),
      sendPacket() { calls.push('packet'); },
      setLayerOverrideJson(id, part) { calls.push([id, part]); },
      getRuntimeCapabilitiesJson: () => '{"layerBend":true}',
      getLiveLayersJson(id) {
        assert.equal(id, 'sidekick');
        assert.equal(actorId, id);
        return JSON.stringify([baseLayer('scarf', { bend: [Math.fround(1.1), Math.fround(-2.3)] })]);
      },
      free() { calls.push('free'); },
      ...overrides,
    };
    return { calls, run: () => validateProject({ WasmVoxletEngine: { createHeadless: () => engine } }, makeProject(input)) };
  }
  const good = check({});
  good.run();
  assert.deepEqual(good.calls.find(Array.isArray), ['sidekick', 'scarf']);
  assert.equal(good.calls.at(-1), 'free');
  for (const bridge of [
    { getRuntimeCapabilitiesJson: undefined },
    { getRuntimeCapabilitiesJson: () => '{"layerBend":false}' },
    { getLiveLayersJson: undefined },
  ]) {
    const old = check(bridge);
    assert.throws(old.run, /runtime/);
    assert.deepEqual(old.calls, ['free']);
    assert.doesNotThrow(check(bridge, makeScene({ layers: { sleeve: { dx: 2 } } })).run);
  }
  for (const json of ['[]', 'invalid', '[{"part":"other","bend":[1.1,-2.3]}]', '[{"part":"scarf","bend":[0,0]}]']) {
    const dropped = check({ getLiveLayersJson: () => json });
    assert.throws(dropped.run, /runtime/);
    assert.equal(dropped.calls.at(-1), 'free');
  }
});

test('a blank export frame requires valid masks and no visible drawing on any actor', () => {
  const blank = (...actors) => hiddenLayerFrame({
    getLiveLayersJson: id => JSON.stringify(actors[Number(id)]),
  }, {
    sceneStats: { actors: actors.length }, actors: actors.map((_, i) => ({ id: String(i), layerCanvas: [8, 8] })),
  });
  const source = baseLayer('mask', { maskOnly: true });
  const eye = baseLayer('eye', { mask: 'mask' });
  const closed = { ...eye, hidden: true };
  assert.equal(blank([source, closed]), true);
  assert.equal(blank([eye, { ...source, hidden: true }]), true);
  assert.equal(blank([eye, baseLayer('mask', { hidden: true })]), true);
  assert.equal(blank([source, eye]), false);
  assert.equal(blank([baseLayer('mask'), closed]), false);
  assert.equal(blank([source, closed], [source, eye]), false);
  for (const broken of [
    [closed], [source], [source, source, closed], [{ ...closed, mask: 'eye' }],
    [baseLayer('other', { hidden: true }), { ...source, mask: 'other' }, closed],
  ]) assert.equal(blank([source, closed], broken), false);
});

test('archive round-trips bend, preserves unbent legacy shape, and strictly rejects invalid bend', async () => {
  const bentScene = makeScene({
    layers: {
      arm: { dx: 1, dy: -2, angle: 5, scale: 1, bend: [3.5, -1.25] },
      plain: { dx: 2, dy: 0, angle: 0, scale: 1 },
    },
    actors: {
      sidekick: {
        clip: null, time: 0, equipment: {}, palette: [], params: {},
        layers: { scarf: { dx: 0, dy: 0, angle: 0, scale: 1, bend: [-0.5, 2] } },
      },
    },
  });
  const blob = await packProject(makeProject(bentScene), 'local');
  const manifest = await decodeManifest(blob);
  assert.deepEqual(manifest.scene.actors.hero.layers.arm.bend, [3.5, -1.25]);
  assert.equal(Object.hasOwn(manifest.scene.actors.hero.layers.plain, 'bend'), false);
  assert.deepEqual(manifest.scene.actors.sidekick.layers.scarf.bend, [-0.5, 2]);

  const reopened = await unpackProject(blob);
  assert.deepEqual(reopened.scene.layers.arm.bend, [3.5, -1.25]);
  assert.equal(Object.hasOwn(reopened.scene.layers.plain, 'bend'), false);
  assert.deepEqual(reopened.scene.actors.sidekick.layers.scarf.bend, [-0.5, 2]);

  // Legacy unbent project stays free of bend keys in both manifest JSON and unpacked objects.
  const unbentBlob = await packProject(makeProject(makeScene({
    layers: { arm: { dx: 1, dy: 2, angle: 0, scale: 1 } },
  })), 'local');
  const unbentManifest = await decodeManifest(unbentBlob);
  assert.equal(Object.hasOwn(unbentManifest.scene.actors.hero.layers.arm, 'bend'), false);
  const unbentReopened = await unpackProject(unbentBlob);
  assert.equal(Object.hasOwn(unbentReopened.scene.layers.arm, 'bend'), false);

  // A reset or a displacement that rounds to zero in the renderer needs no bend capability.
  for (const bend of [[0, -0], [0, Number.MIN_VALUE]]) {
    const reset = await packProject(makeProject(makeScene({
      layers: { arm: { dx: 1, dy: 2, angle: 0, scale: 1, bend } },
    })), 'local');
    assert.deepEqual((await decodeManifest(reset)).scene, unbentManifest.scene);
  }

  // Invalid bend values are rejected on packProject.
  const invalidValues = [
    null, [], [1], [1, 2, 3], [NaN, 0], [0, Infinity], [-Infinity, 0],
    [1e39, 0], ['1', 0], [0, null], { x: 1, y: 2 },
  ];
  for (const bad of invalidValues) {
    const badScene = makeScene({
      layers: { arm: { dx: 0, dy: 0, angle: 0, scale: 1, bend: bad } },
    });
    await assert.rejects(() => packProject(makeProject(badScene), 'local'), /bend/);
  }

  // Tampered project.json entries are strictly rejected on unpackProject (including JSON overflow).
  const rawReplacements = [
    'null', '[]', '[1]', '[1,2,3]', '[1e309,0]', '[0,-1e309]', '[1e39,0]', '["1",0]', '[0,null]', '{"x":1,"y":2}',
  ];
  for (const raw of rawReplacements) {
    const tampered = await tamperManifest(blob, text => text.replace('[3.5,-1.25]', raw));
    await assert.rejects(() => unpackProject(tampered), /bend/);
  }
});
