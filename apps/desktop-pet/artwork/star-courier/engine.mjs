// Optional second take from the existing desktop WebGPU runtime. Reuse
// the same clip times, camera, outside travel, title track and lighting.
// One original drawing unit maps to (384 - 2) / 1005 in this .vxc.
import init, { WasmVoxletEngine } from './voxlet_ffi.js';
export async function live(width, height) {
  await init({ module_or_path: new URL('./voxlet_ffi_bg.wasm', import.meta.url) });
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const host = await WasmVoxletEngine.createOnCanvas(canvas, 1);
  const send = (value) => host.sendPacket(JSON.stringify(value));
  host.loadVxc(new Uint8Array(await (await fetch('./study.vxc')).arrayBuffer()));
  host.resize(width, height);
  host.setRawSurfelColor(true);
  send({
    cmd: 'setRenderStyle',
    transparent_bg: true,
    sprite_lighting: 0,
    parallax_strength: 0,
    dof_strength: 0,
  });
  send({ cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true });
  const unit = 382 / 1005;
  return {
    canvas,
    draw(b, time, tilt) {
      send({
        cmd: 'setCamera',
        target: [0, -254.5 * unit, (b.center + 3) * unit],
        yaw_rad: 0,
        pitch_rad: tilt,
        ortho_height_voxels: b.height * unit,
      });
      send({
        cmd: 'setActorTransform',
        actor_id: 'baked_mesh',
        position: [b.x * unit, 0, 0],
        yaw: 0,
        scale: 1,
        duration_ms: 0,
      });
      send({
        cmd: 'seekActorTimeMs',
        actor_id: 'baked_mesh',
        clip_id: '0' + (b.cue + 1),
        time_ms: Math.round(time * 1000),
      });
      const { frame } = JSON.parse(host.stepObserved(0));
      if (!frame) throw Error('Voxlet did not submit a frame.');
    },
  };
}
