import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { restoreSource } from '../../../scripts/authoring/layer-source.mjs';
import { authorEntity } from '@voxlet/web/runtime';
import { catalog } from '../src/landscape/catalog.ts';
import { fragmentStep } from '../src/landscape/geometry.ts';
import { sceneSources, windowSources } from './scene-sources.mjs';

const local = process.env.VOXLET_WASM_DIR;
const wasm = await import(local ? pathToFileURL(resolve(local, 'voxlet_ffi.js')).href : '#voxlet-engine');
const binary = local ? resolve(local, 'voxlet_ffi_bg.wasm') : new URL(import.meta.resolve('#voxlet-binary'));
wasm.initSync({ module: readFileSync(binary) });

function scene(t, name) {
  const engine = wasm.WasmVoxletEngine.createHeadless();
  t.after(() => engine.free());
  const folder = name === 'greeting' ? '../assets/' : '../public/art/';
  engine.loadVxc(readFileSync(new URL(folder + name + '.vxc', import.meta.url)));
  return { engine, ...JSON.parse(engine.getInspectionMetaJson()) };
}

test('the website compiler rebuilds an archived window layer without original artwork', t => {
  const { source: manifest } = windowSources().find(part => part.source.entity_id === 'ledge');
  const source = restoreSource(scene(t, 'welcome').engine, manifest);
  const { files } = authorEntity(wasm, {
    op: 'scene', sources: { ledge: source },
    cast: {
      id: 'study', assets: { ledge: { directory: 'ledge', rep: 'stage' } },
      actors: { ledge: { asset: 'ledge', action: 'directed' } },
    },
  });
  const engine = wasm.WasmVoxletEngine.createHeadless();
  t.after(() => engine.free());
  engine.loadVxc(files.get('scene.vxc'));
  assert.deepEqual(JSON.parse(engine.getInspectionMetaJson()).actors[0].layerCanvas,
    source.representations.stage.canvas);
});

test('the independent greeting and the island set load with their original controls', t => {
  const portrait = scene(t, 'greeting');
  assert.equal(portrait.cameraPresets[0].id, 'portrait');
  assert.ok(portrait.actors[0].clips.some(clip => clip.id === 'wave'));
  const world = scene(t, 'landscape');
  assert.equal(world.cameraPresets[0].id, 'landscape');
  assert.equal(world.actors.length, 59);
});

const outputs = new Map();
sceneSources('/not-a-public-directory').generateBundle.call({
  emitFile: file => outputs.set(file.fileName, file.source),
});

test('visitors get the launch particles for every native island, without a raster atlas', t => {
  assert.deepEqual([...outputs.keys()].sort(), ['art/fragments.json', 'art/instances.json', 'mark.svg']);
  const { actors } = scene(t, 'landscape');
  const fragments = JSON.parse(outputs.get('art/fragments.json'));
  assert.deepEqual(Object.keys(fragments), catalog.map(asset => asset.id));
  for (const asset of catalog) {
    const actor = actors.find(item => item.id === asset.id);
    const points = actor.surfaces.reduce((count, s) => count + s.pointCount, 0);
    assert.equal(fragments[asset.id].length, Math.ceil(points / fragmentStep(asset)), asset.id);
    for (const [x, y, rgb, threshold, shade] of fragments[asset.id]) {
      assert.ok(Number.isFinite(x) && Number.isFinite(y));
      assert.ok(Number.isInteger(rgb) && rgb >= 0 && rgb <= 0xffffff);
      assert.ok(Number.isInteger(threshold) && threshold >= 0 && threshold <= 255);
      assert.equal(typeof shade, 'boolean');
    }
  }
});

test('all visitor instances and editable layers match the live stage', t => {
  const { engine, actors } = scene(t, 'welcome');
  const all = windowSources();
  const instances = Object.values(JSON.parse(outputs.get('art/instances.json')));
  assert.equal(instances.length, 643);
  assert.equal(new Set(instances.map(item => item.asset)).size, 72);
  assert.deepEqual(instances.map(({ id, depth }) => 'c' + String((360 - depth) / 2).padStart(4, '0') + '_' + id),
    actors.map(actor => actor.id));
  assert.equal(all.length, 63);
  let previous = -1;
  for (const { source } of all) {
    const i = actors.findIndex(actor => actor.id.slice(6) === source.entity_id);
    assert.ok(i > previous, source.entity_id);
    previous = i;
    const rep = source.representations.stage;
    const [layer] = JSON.parse(engine.getLiveLayersJson(actors[i].id));
    assert.deepEqual(actors[i].layerCanvas, rep.canvas);
    assert.deepEqual(layer.pivot, rep.live.layers[0].pivot);
    assert.equal(layer.frames, rep.live.layers[0].frames.length);
    assert.equal(rep.live.actor, actors[i].id);
    for (const [index, key] of rep.live.layers[0].frames.entries()) {
      assert.deepEqual(rep.live.tiles[key], { size: rep.canvas });
      const pixels = engine.getLayerFrameRgba(rep.live.actor, layer.part, index);
      assert.equal(pixels.length, rep.canvas[0] * rep.canvas[1] * 4);
    }
    assert.equal(engine.getLayerFrameRgba(rep.live.actor, layer.part, layer.frames).length, 0);
  }
});

test('stand and stride are articulated particle models with a visible lantern', t => {
  for (const name of ['stand', 'stride']) {
    const { engine, actors, bundleId } = scene(t, 'courier-' + name);
    assert.equal(bundleId, 'study_' + name);
    const [actor] = actors;
    assert.equal(actor.id, 'keeper');
    assert.equal(actor.hasCard, false);
    const wick = actor.surfaces.find(part => part.rootBoneId === 'wick');
    assert.ok(wick.pointCount > 0);
    engine.stepObserved(0);
    const pose = JSON.parse(engine.getActorPoseJson(actor.id, wick.id));
    assert.ok(pose.bones.some(bone => bone.id === 'wick'));
  }
});

test('all seven courier actions retain the live rig and its wick', t => {
  const { engine, actors, camera } = scene(t, 'after-rain');
  const actor = actors.find(item => item.id === 'walker');
  const wick = actor.surfaces.find(part => part.rootBoneId === 'wick');
  assert.equal(actor.hasCard, false);
  const poses = new Set();
  for (const clip of ['rest', 'start', 'run', 'stop', 'land', 'probe', 'glance']) {
    assert.ok(actor.clips.some(item => item.id === clip));
    engine.sendPacket(JSON.stringify({ cmd: 'seekActorTimeMs', actor_id: actor.id, clip_id: clip, time_ms: 180 }));
    engine.stepObserved(0);
    const pose = JSON.parse(engine.getActorPoseJson(actor.id, wick.id));
    const position = pose.bones.find(bone => bone.id === 'wick').world;
    assert.ok(Math.abs(position[0] - camera.target[0]) < camera.ortho_height_voxels / 2);
    if (['rest', 'start', 'run', 'stop'].includes(clip)) poses.add(position.join(','));
  }
  assert.equal(poses.size, 4);
});
