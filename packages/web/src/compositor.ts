import type { WasmVoxletModule } from '@voxlet/protocol';
import { loadBundledVoxletWasm } from './wasmLoader.js';

export interface VoxletQuad {
  /** Registered particle layer. Omit for a white primitive. */
  texture?: number;
  /** Top-left UV, width and height as fractions of the source. */
  uv?: readonly [number, number, number, number];
  color?: number;
  alpha?: number;
  blend?: 'over' | 'behind' | 'in' | 'out';
  angle?: number;
  nearest?: boolean;
  pixelate?: readonly [number, number];
  gradient?: {
    axis: 'u' | 'v' | 'radial';
    middle: number; middleAlpha?: number; stop: number; end: number; endAlpha?: number;
  };
  /** Sample the texture's red channel as a per-cell start time. */
  mask?: { time: number; duration: number; invert?: boolean; precision?: 16 };
}

export type VoxletCompositor = Awaited<ReturnType<typeof createVoxletCompositor>>;
type Grid = { width: number; height: number; rgba: Uint8Array };
const blend = { over: 0, behind: 1, in: 2, out: 3 };
const axis = { v: 1, radial: 2, u: 3 };
const stride = 32;

/** Draw ordered render targets, masks and particle grids. A frame can be
 * submitted more than once, e.g. to take a colour sample before erosion. */
export async function createVoxletCompositor(canvas: HTMLCanvasElement, wasm?: WasmVoxletModule) {
  const module = wasm ?? await loadBundledVoxletWasm();
  await module.default?.();
  if (!module.WasmVoxletCompositor) throw Error('Missing native compositor');
  const native = await module.WasmVoxletCompositor.createOnCanvas(canvas);
  let width = canvas.width, height = canvas.height, used = 0, closed = false;
  let data = new Float32Array(32 * stride);
  function tint(i: number, color: number, alpha: number) {
    data[i] = (color >> 16 & 255) / 255;
    data[i+1] = (color >> 8 & 255) / 255;
    data[i+2] = (color & 255) / 255;
    data[i+3] = Math.max(0, Math.min(1, alpha));
  }
  function idOf(id: number) {
    if (!Number.isInteger(id) || id < 1 || id > 0xffffff) throw Error('Invalid layer ID');
    return id;
  }
  return {
    frame(w: number, h: number) {
      if (!(w > 0 && h > 0) || closed) throw Error('Invalid composition frame');
      used = 0;
      width = w;
      height = h;
    },
    /** Capture a live surface before presenting the next frame, or a
     * premultiplied RGBA grid. Reuse the same ID when a layer changes. */
    upload(id: number, source: HTMLCanvasElement | Grid) {
      if ('rgba' in source) native.uploadGrid(idOf(id), source.width, source.height, source.rgba);
      else native.capture(idOf(id), source);
    },
    remove(id: number) { native.remove(idOf(id)); },
    quad(x: number, y: number, w: number, h: number, o: VoxletQuad = {}) {
      if (!w || !h) return;
      if (used === data.length) {
        const next = new Float32Array(used * 2);
        next.set(data);
        data = next;
      }
      const i = used, g = o.gradient, mask = o.mask;
      data[i] = x/width; data[i+1] = y/height;
      data[i+2] = w/width; data[i+3] = h/height;
      data[i+4] = o.uv?.[0] ?? 0; data[i+5] = o.uv?.[1] ?? 0;
      data[i+6] = o.uv?.[2] ?? 1; data[i+7] = o.uv?.[3] ?? 1;
      tint(i+8, o.color ?? 0xffffff, o.alpha ?? 1);
      data[i+12] = o.texture ? idOf(o.texture) : 0;
      data[i+13] = blend[o.blend ?? 'over'];
      data[i+14] = o.angle ?? 0; data[i+15] = width/height;
      data[i+16] = o.nearest ? 1 : 0; data[i+17] = g ? axis[g.axis] : 0;
      data[i+18] = g?.stop ?? 0.5;
      data[i+19] = o.pixelate?.[0] ?? 0;
      if (g) {
        tint(i+20, g.middle, g.middleAlpha ?? 1);
        tint(i+24, g.end, g.endAlpha ?? 1);
      }
      data[i+28] = mask ? (mask.invert ? 2 : 1) + (mask.precision === 16 ? 2 : 0) : 0;
      data[i+29] = mask?.time ?? 0;
      data[i+30] = mask?.duration ?? 0;
      data[i+31] = o.pixelate?.[1] ?? 0;
      used += stride;
    },
    draw() {
      return !!canvas.width && !!canvas.height && native.draw(canvas.width, canvas.height, data.subarray(0, used));
    },
    free() {
      if (!closed) native.free();
      closed = true;
    },
  };
}
