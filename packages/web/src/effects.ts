import {
  encodeVoxletCommand, type VoxletEffectCommand, type WasmVoxletEngineInstance,
} from '@voxlet/protocol';

/** Submit before stepping. The native renderer validates, evaluates and retires the tracks.
 * Reusing an ID replaces the whole clip only after every binding and budget check succeeds. */
export function sendEffectCommand(
  engine: Pick<WasmVoxletEngineInstance, 'sendEffectCommand'>,
  command: VoxletEffectCommand,
): void {
  if (!engine.sendEffectCommand) throw new Error('This Voxlet runtime does not support effect tracks');
  engine.sendEffectCommand(encodeVoxletCommand(command));
}

export interface VoxletEffectStyle {
  /** Packed 0xRRGGBB colour. */
  color: number;
  alpha?: number;
  /** Normalized linear scene depth, from front (0) to back (1). No depth writes. */
  depth?: number;
  /** Angular origin in radians, increasing clockwise. */
  rotation?: number;
  /** Zero gives a solid shape. Positive values fade out towards the edge. */
  falloff?: number;
}

export interface VoxletEllipseStyle extends VoxletEffectStyle {
  /** Inner radius as a fraction of the outer radius. */
  inner?: number;
  start?: number;
  sweep?: number;
}

const stride = 16;
const tau = 2 * Math.PI;

/** One ordered draw per view. Coordinates are logical pixels in the caller's viewport.
 * Reuse the batch, calling clear() before each replacement and submit() before stepping.
 * The host owns effect identities and lifetimes and can reconstruct them from input. */
export class VoxletEffects {
  private storage = new Float32Array(stride * 64);
  private used = 0;

  constructor(readonly width: number, readonly height: number) {
    if (!(width > 0 && height > 0 && Number.isFinite(width) && Number.isFinite(height))) {
      throw new RangeError('Expected positive finite viewport dimensions');
    }
  }

  clear() {
    this.used = 0;
  }

  get count() {
    return this.used / stride;
  }

  ellipse(x: number, y: number, rx: number, ry: number, style: VoxletEllipseStyle) {
    this.shape(x, y, rx, ry, style, false, style.rotation ?? 0);
  }

  rect(x: number, y: number, width: number, height: number, style: VoxletEffectStyle) {
    this.shape(x, y, width / 2, height / 2, style, true, style.rotation ?? 0);
  }

  segment(x0: number, y0: number, x1: number, y1: number, width: number, style: VoxletEffectStyle) {
    const dx = x1 - x0, dy = y1 - y0;
    this.shape((x0 + x1) / 2, (y0 + y1) / 2, Math.hypot(dx, dy) / 2,
      width / 2, style, true, Math.atan2(dy, dx));
  }

  private shape(x: number, y: number, a: number, b: number, style: VoxletEllipseStyle, box: boolean, angle: number) {
    const { color, alpha = 1, depth = 0, inner = 0, start = 0, sweep = tau, falloff = 0 } = style;
    if (alpha <= 0 || a <= 0 || b <= 0 || inner >= 1 || sweep <= 0) return;
    if (this.used === this.storage.length) {
      const next = new Float32Array(this.used * 2);
      next.set(this.storage);
      this.storage = next;
    }
    const c = Math.cos(angle), s = Math.sin(angle);
    this.storage.set([
      x / this.width, y / this.height, a * c / this.width, a * s / this.height,
      -b * s / this.width, b * c / this.height, depth, Math.max(inner, 0),
      ((color >> 16) & 255) / 255, ((color >> 8) & 255) / 255, (color & 255) / 255, Math.min(alpha, 1),
      box ? 1 : 0, falloff, start, sweep,
    ], this.used);
    this.used += stride;
  }

  /** Borrowed view. Consume it before the next call to clear(). */
  packed(): Float32Array {
    return this.storage.subarray(0, this.used);
  }

  submit(engine: WasmVoxletEngineInstance) {
    if (!engine.setViewEffects) throw new Error('This Voxlet runtime does not support view effects');
    engine.setViewEffects(this.packed());
  }
}
