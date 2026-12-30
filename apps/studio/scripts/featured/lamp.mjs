// Re-sample after replacing starbridge.vxc. Run from the repo root with
// node apps/studio/scripts/featured/lamp.mjs after preparing Studio WASM.
// Keep this offline. Requesting the full skinned pose every frame also
// measures all 300k points, even though we only need the bulb.
import { readFileSync, writeFileSync } from 'node:fs';
import * as wasm from '../../wasm/voxlet_ffi.js';

const read = name => readFileSync(new URL(name, import.meta.url));
wasm.initSync({module: read('../../wasm/voxlet_ffi_bg.wasm')});
const engine = wasm.WasmVoxletEngine.createHeadless();
engine.loadVxc(new Uint8Array(read('../../../desktop-pet/src/art/visitor/starbridge.vxc')));
const { actorId, clips } = JSON.parse(engine.getInspectionMetaJson());
const paths = {};

for (const id of ['idle','glance','fly','celebrate','lantern','jump']) {
  const {durationMs} = clips.find(clip => clip.id === id);
  const frames = Math.ceil(durationMs/50);
  const track = [];
  for(let i=0;i<=frames;i++) {
    engine.sendPacket(JSON.stringify({cmd:'seekActorTimeMs',actor_id:actorId,clip_id:id,time_ms:Math.round(i*durationMs/frames)}));
    engine.stepDeterministic(0);
    const pose = JSON.parse(engine.getActorPoseJson(actorId,''));
    const socket = pose.bones.find(b=>b.id==='lamp').world;
    // Two landmarks on the same brass rod, from top to bottom.
    const axis = pose.samples[96].world.map((v,k)=>v-pose.samples[65].world[k]);
    const length = Math.hypot(...axis);
    if (Math.abs(length-12.5)>1.7 || (i===0 && axis[2]>-10)) throw Error('Check lantern landmarks');
    track.push(socket.map((v,k)=>Math.round(v+52*axis[k]/length)));
  }
  paths[id] = { durationMs, track };
}
engine.free();
writeFileSync(new URL('../../art/featured/lamp.json',import.meta.url),JSON.stringify(paths)+'\n');
