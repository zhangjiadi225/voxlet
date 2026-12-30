import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import * as wasm from '../../wasm/voxlet_ffi.js';
import { prepareStudy } from '../../src/features/recolor/drawing.ts';
import { yardRig } from '../../scripts/featured/models/night/rail.mjs';
import { winch, skyTraffic } from '../../scripts/featured/models/night/winch.mjs';
import { sculpture } from '../../scripts/featured/models/surface.mjs';
import { cub } from '../../scripts/featured/models/qingqiu/cub.mjs';
import { guardian } from '../../scripts/featured/models/qingqiu/guardian.mjs';
import { qingqiuCamera } from '../../src/registries/featured/qingqiu.ts';
import { portCamera, rail } from '../../src/registries/featured/nightport.ts';
import { dispatch } from '../../src/features/playground/direction/world.ts';
import { morpho } from '../../scripts/featured/morpho.mjs';
import { MOTION_IDS } from '../../src/registries/particleMotions.ts';

const read = path => readFileSync(new URL(path, import.meta.url));
wasm.initSync({ module: read('../../wasm/voxlet_ffi_bg.wasm') });

async function play(bytes, clip_id, visit) {
  const engine = wasm.WasmVoxletEngine.createHeadless();
  try {
    engine.loadVxc(bytes);
    const actor_id = JSON.parse(engine.getInspectionMetaJson()).actorId;
    const send = packet => engine.sendPacket(JSON.stringify({ actor_id, ...packet }));
    const pose = time_ms => {
      send({ cmd: 'seekActorTimeMs', clip_id, time_ms });
      engine.stepDeterministic(0);
      return JSON.parse(engine.getActorPoseJson(actor_id, ''));
    };
    visit(engine, send, pose);
  } finally {
    engine.free();
  }
}

// Only skeletal motion matters here. One small patch per joint keeps the
// authoring test independent of generated files, GPU or external decoders.
function markers(source) {
  const {solid}=source.representations;
  delete solid.morph_targets;
  for(const [key,driver] of Object.entries(source.drivers)) {
    if(driver.target.kind==='morph_weight') delete source.drivers[key];
  }
  for(const part of Object.values(solid.nodes)) {
    part.patches = { marker: { center:[0,0,0], material:{rgb:[255,192,64]}, spacing:.14,
      shape:{kind:'box',size:[.2,.2,.2]} } };
  }
  return source;
}
const joint = (p,name) => p.bones.find(b=>b.id===name).world;
test('the lift moves counterweights in opposition while the train and taxis remain independent', async () => {
  const base=sculpture('city','city',portCamera,rail.duration);
  const yard=sculpture('yard','yard',portCamera,rail.duration);
  base.joint('canal');
  winch(base);
  skyTraffic(base);
  yardRig(yard);
  // Static markers omit the shop light and fan tracks.
  delete yard.source.actions.idle.representation_tracks;
  const {cast}=base;
  cast.assets.yard={directory:'yard',rep:'solid'};
  cast.actors.yard={asset:'yard',action:'idle'};
  const {bytes}=await prepareStudy(wasm,{base:markers(base.source),yard:markers(yard.source)},cast);
  await play(bytes,'idle',(engine,send)=>{
    const sample=(t,time=1700)=>{
      dispatch({sendPacket:send},'subject',t);
      send({cmd:'seekTimeMs',time_ms:time});
      engine.stepDeterministic(0);
      const read=id=>JSON.parse(engine.getActorPoseJson(id,''));
      const tower=read('subject'),bridge=read('yard');
      return {pin:joint(tower,'bolt_-1_33'),weight:joint(tower,'weight_1'),pod:joint(tower,'pod_1'),
        market:joint(bridge,'market'),car:joint(bridge,'car_0')};
    };
    const rest=sample(.1),unlocked=sample(5.8),raised=sample(9.06),crossing=sample(10.8);
    assert.notDeepEqual(unlocked.pin,rest.pin);
    assert.deepEqual(unlocked.market,rest.market);
    assert.equal(raised.market[2]-rest.market[2],27);
    assert.equal(raised.weight[2]-rest.weight[2],-27);
    assert.deepEqual(raised.market,crossing.market);
    assert.notDeepEqual(raised.car,crossing.car);
    assert.deepEqual(rest.pod,crossing.pod);
    assert.notDeepEqual(crossing.pod,sample(10.8,3900).pod);
    const parked=sample(18);
    for(const key of ['market','weight','pin'])assert.deepEqual(parked[key],rest[key]);
  });
});

test('the courier can interrupt a flight, blend and return to idle with the lamp in hand', async () => {
  const lamp = JSON.parse(read('../../art/featured/lamp.json'));
  const bundle = read('../../../desktop-pet/src/art/visitor/starbridge.vxc');
  await play(new Uint8Array(bundle),'idle',(engine,send)=>{
    const clips = JSON.parse(engine.getInspectionMetaJson()).clips;
    for(const [id,track] of Object.entries(lamp)) {
      assert.equal(track.durationMs,clips.find(c=>c.id===id).durationMs);
    }
    send({cmd:'playActorSequence',clips:['fly','idle']});
    engine.stepDeterministic(2430);
    send({cmd:'playActorSequence',clips:['jump','idle']});
    engine.stepDeterministic(39);
    const t=JSON.parse(engine.getPlaybackTelemetryJson());
    assert.equal(t.clipId,'jump');
    assert.equal(t.transition.fromClipId,'fly');
    engine.stepDeterministic(1590);
    assert.equal(JSON.parse(engine.getPlaybackTelemetryJson()).clipId,'idle');
  });
});

test('the flight loop retains the shape and all eight particle phase overrides', async () => {
  const dir = '../../../../examples/styles/particle/';
  const original = JSON.parse(read(dir + 'entity.json'));
  const base = morpho(original, { width:54,height:24,data:Buffer.alloc(54*24*4,228) });
  const cast = JSON.parse(read(dir + 'cast.json'));
  const {bytes} = await prepareStudy(wasm,{base},cast);
  await play(bytes,'flight',(engine,send,pose)=>{
    assert.equal(pose(0).resolvedParams.find(p => p.id === 'pulse').value, 1);
    send({ cmd: 'setAgentParam', name: 'pulse', value: .5 });
    for (const ms of [0, 450, 1670]) {
      assert.equal(pose(ms).resolvedParams.find(p => p.id === 'pulse').value, .5);
    }
    assert.equal(MOTION_IDS.length, 8);
    for (const motion of MOTION_IDS) {
      send({ cmd: 'setActorParticles', motion, progress: .42 });
      engine.stepDeterministic(0);
      const effect = JSON.parse(engine.getPlaybackTelemetryJson()).actorParticles;
      assert.equal(effect.motion, motion);
      assert.ok(effect.held && Math.abs(effect.progress - .42) < .001);
    }
  });
});

test('fox joint chains and local controls survive sampling, overlays and reverse seeks', async () => {
  // Exercise the authoring path at lake density without depending on local artwork.
  const plate = { width: 1774, height: 887, data: Buffer.alloc(1774 * 887 * 4, 210), stride: 6 };
  const stage = sculpture('cub', 'Cub', qingqiuCamera);
  const base = cub(stage, plate);
  const adult = guardian(sculpture('guardian', 'Guardian', qingqiuCamera), plate);
  const { cast } = stage;
  cast.assets.guardian = { directory: 'guardian', rep: 'solid' };
  cast.actors.guardian = { asset: 'guardian', action: 'idle' };
  for (const [actor, count] of [[base, 3], [adult, 9]]) {
    const { nodes } = actor.representations.solid;
    for (let i = 0; i < count; i++) {
      assert.equal(nodes['curl_' + i].binding.kind, 'chain');
      assert.equal(actor.parts['tip_' + i].parent, 'curl_' + i);
      assert.deepEqual(nodes['tip_' + i].patches, {});
    }
  }
  const { bytes } = await prepareStudy(wasm, { base, guardian: adult }, cast);
  await play(bytes, 'idle', (engine, send) => {
    const sample = (time_ms, id = 'subject') => {
      send({ cmd: 'seekTimeMs', time_ms });
      engine.stepDeterministic(0);
      const pose = JSON.parse(engine.getActorPoseJson(id, ''));
      const joints = JSON.parse(engine.getActorJointsJson(id));
      assert.equal(joints.sampleId, pose.sampleId);
      assert.deepEqual(joints.resolvedParams, pose.resolvedParams);
      assert.deepEqual(joints.bones, pose.bones.map(({ id, world }) => ({ id, world })));
      return { bones: joints.bones, weights: Object.fromEntries(pose.morphWeights.map(m => [m.target, m.weight])) };
    };
    const rest = sample(0);
    assert.equal(rest.weights.wrist_touch, 0);
    const tap = sample(1820);
    assert.ok(tap.weights.wrist_touch > .5);
    assert.equal(tap.weights.flame_touch, tap.weights.wrist_touch);
    assert.ok(joint(tap, 'pad')[2] > joint(rest, 'pad')[2] + 1);
    assert.notDeepEqual(joint(tap, 'tip_0'), joint(rest, 'tip_0'));
    assert.equal(sample(2450, 'guardian').weights.eye_0_blink, 1);
    send({ cmd: 'setAgentParam', actor_id: 'subject', name: 'blink', value: 1 });
    const held = sample(1820);
    assert.deepEqual(held.bones, tap.bones);
    assert.deepEqual(held.weights, { ...tap.weights, eye_0_blink: 1, eye_1_blink: 1 });
    send({ cmd: 'clearAgentParam', actor_id: 'subject', name: 'blink' });
    assert.deepEqual(sample(1820), tap);
    assert.deepEqual(sample(8000), rest);
  });
});
