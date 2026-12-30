import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import * as wasm from '../../wasm/voxlet_ffi.js';
import { prepareStudy } from '../../src/features/recolor/drawing.ts';
import { island } from '../../src/registries/featured/island.ts';
import { sanctuary } from '../../scripts/featured/models/island.mjs';
import { yardRig } from '../../scripts/featured/models/night/rail.mjs';
import { winch, skyTraffic } from '../../scripts/featured/models/night/winch.mjs';
import { sculpture } from '../../scripts/featured/models/surface.mjs';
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
test('each evolution is reversible on a shared stage and preserves every neighbour', async () => {
  const {source,cast,extra}=sanctuary();
  const sources={base:markers(source)};
  for (const {id} of island) {
    const pet=extra[id]();
    assert.equal(pet.params[id].default_value,0);
    sources[id]=markers(pet);
  }
  const {bytes}=await prepareStudy(wasm,sources,cast);
  await play(bytes,'idle',(engine,send)=>{
    const head=id=>joint(JSON.parse(engine.getActorPoseJson(id,'')),id+'_head');
    engine.stepDeterministic(2400);
    const base=island.map(p=>head(p.id));
    for (const [index,{id}] of island.entries()) {
      const set=value=>{
        send({cmd:'setAgentParam',actor_id:id,name:id,value});
        engine.stepDeterministic(0);
      };
      set(1);
      assert.ok(head(id)[2]>base[index][2]+1,id);
      island.forEach((p,i)=>{if(i!==index)assert.deepEqual(head(p.id),base[i]);});
      set(0);
      assert.deepEqual(head(id),base[index]);
    }
  });
});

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
