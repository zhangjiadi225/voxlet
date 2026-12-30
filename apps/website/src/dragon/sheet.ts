import { WasmVoxletEngine } from '@voxlet/web-full/wasm';
import { stepObserved, VoxletEffects, type VoxletHostPacket } from '@voxlet/web-full/runtime';
import { extent, origin, columns, exposures } from './frames';
import { lanternGlow } from './light';
import { walkX } from '../engine/source';

// Regenerate the fallback directly from the model being previewed. Use a
// separate target so the visible pose and camera stay untouched.
export async function renderStride(bytes: Uint8Array, actor: string, originX: number) {
  const cell = 384;
  const sheet = document.createElement('canvas');
  sheet.width = sheet.height = cell * columns;
  const ctx = sheet.getContext('2d')!;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = cell;
  const engine = await WasmVoxletEngine.createOnCanvas(canvas, 1);
  const send = (packet: VoxletHostPacket) => engine.sendPacket(JSON.stringify(packet));
  try {
    engine.loadVxc(bytes);
    engine.resize(cell, cell);
    send({ cmd: 'setRenderStyle', transparent_bg: true, sprite_lighting: 0, parallax_strength: 0, dof_strength: 0 });
    send({ cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true });
    const lights = new VoxletEffects(cell,cell);
    send({ cmd: 'setCamera', yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: extent,
      target: [originX + extent / 2 - origin[0], 0, origin[1] - extent / 2] });
    for (const [i, { clip, ms }] of exposures.entries()) {
      await new Promise<number>(resolve => requestAnimationFrame(resolve));
      send({ cmd: 'seekActorTimeMs', actor_id: actor, clip_id: clip, time_ms: ms });
      lights.clear();
      const result = stepObserved(engine, 0, data => {
        lanternGlow(data, lights, actor, cell / extent, .66);
        return lights;
      });
      if (!result.frame) throw Error('Missing exposure ' + i);
      ctx.drawImage(canvas, (i%columns)*cell, Math.floor(i/columns)*cell);
    }
    const blob = await new Promise<Blob|null>(resolve => sheet.toBlob(resolve,'image/webp',.95));
    if (!blob || blob.type !== 'image/webp') throw Error('WebP export unavailable');
    return blob;
  } finally {
    engine.free();
  }
}

// The standalone motion study keeps its existing download button.
export async function exportStride(bytes: Uint8Array) {
  const blob = await renderStride(bytes, 'walker', walkX);
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = 'stride.webp';
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}
