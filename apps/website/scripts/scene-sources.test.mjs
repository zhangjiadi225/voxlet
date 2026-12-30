import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { initSync, WasmVoxletEngine } from '@voxlet/web-full/wasm';
import { sceneSources, windowSources } from './scene-sources.mjs';

const binary = new URL(import.meta.resolve('@voxlet/web-full/wasm/voxlet_ffi_bg.wasm'));
initSync({ module: readFileSync(binary) });

function scene(t, name) {
  const engine = WasmVoxletEngine.createHeadless();
  t.after(() => engine.free());
  engine.loadVxc(readFileSync(new URL('../public/art/' + name + '.vxc', import.meta.url)));
  return { engine, ...JSON.parse(engine.getInspectionMetaJson()) };
}

test('visitor cels and director-only reverse angle match the live scene', t => {
  const { engine, actors } = scene(t, 'welcome');
  const all = windowSources(true);
  const files = [];
  sceneSources('/not-a-public-directory').generateBundle.call({ emitFile: file => files.push(file) });
  assert.deepEqual(files.map(file => file.fileName), ['art/window.json']);
  const visible = JSON.parse(files[0].source);
  assert.equal(visible.length, 39);
  assert.equal(all.length, 47);
  assert.deepEqual(visible, all.filter(part => part.section !== '望向远方'));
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
    for (const key of rep.live.layers[0].frames) assert.ok(rep.live.tiles[key].png);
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

test('motion preview uses the same four animated street clips and wick', t => {
  const { engine, actors, camera } = scene(t, 'after-rain');
  const actor = actors.find(item => item.id === 'walker');
  const wick = actor.surfaces.find(part => part.rootBoneId === 'wick');
  const poses = new Set();
  for (const clip of ['rest', 'start', 'run', 'stop']) {
    assert.ok(actor.clips.some(item => item.id === clip));
    engine.sendPacket(JSON.stringify({ cmd: 'seekActorTimeMs', actor_id: actor.id, clip_id: clip, time_ms: 180 }));
    engine.stepObserved(0);
    const pose = JSON.parse(engine.getActorPoseJson(actor.id, wick.id));
    const position = pose.bones.find(bone => bone.id === 'wick').world;
    assert.ok(Math.abs(position[0] - camera.target[0]) < camera.ortho_height_voxels / 2);
    poses.add(position.join(','));
  }
  assert.equal(poses.size, 4);
});
