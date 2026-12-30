import { encodeVoxletPacket, type WasmVoxletModule } from '@voxlet/protocol';
import { stepObserved } from './frame.js';
import type { VoxletEffects } from './effects.js';
import { loadBundledVoxletWasm } from './wasmLoader.js';

/** Independent transparent stage for ordered grid spans and light particles.
 * The caller owns the clock and canvas size. No compiler, scene download or RAF. */
export async function createVoxletLayer(canvas: HTMLCanvasElement, wasm?: WasmVoxletModule) {
  const module = wasm ?? await loadBundledVoxletWasm();
  await module.default?.();
  const engine = await module.WasmVoxletEngine.createOnCanvas(canvas, 1);
  try {
    if (!engine.loadEmptyStage || !engine.setViewEffects) throw Error('Particle stage unavailable');
    engine.loadEmptyStage();
    engine.sendPacket(encodeVoxletPacket({
      cmd: 'setRenderStyle', transparent_bg: true, parallax_strength: 0, dof_strength: 0, sprite_lighting: 0,
    }));
  } catch (e) {
    engine.free?.();
    throw e;
  }
  let width = canvas.width, height = canvas.height, disposed = false;
  return {
    draw(batch: VoxletEffects) {
      if (disposed) throw Error('Particle stage disposed');
      if (!canvas.width || !canvas.height) return false;
      if (canvas.width !== width || canvas.height !== height) {
        engine.resize(canvas.width, canvas.height);
        width = canvas.width;
        height = canvas.height;
      }
      batch.submit(engine);
      return stepObserved(engine, 0).frame !== null;
    },
    free() {
      if (!disposed) engine.free?.();
      disposed = true;
    },
  };
}
