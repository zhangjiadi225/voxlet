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

  private readonly tag: number;

  /** Optional light-layer feather in whole percentages, independent of the underlying scene. */
  constructor(readonly width: number, readonly height: number, readonly blend: 'over' | 'screen' = 'over',
    feather?: readonly [horizontal: number, top: number, bottom: number]) {
    if (!(width > 0 && height > 0 && Number.isFinite(width) && Number.isFinite(height))) {
      throw new RangeError('Expected positive finite viewport dimensions');
    }
    if (feather && (blend !== 'screen' || !feather.every(n => Number.isInteger(n) && n >= 0 && n <= 50))) {
      throw new RangeError('Screen edge widths must be whole percentages between 0 and 50');
    }
    // 5 bits for blend and shape plus three 6-bit widths fit exactly in f32.
    this.tag = (blend === 'screen' ? 16 : 0) + (feather ?
      (feather[0] << 5) + (feather[1] << 11) + (feather[2] << 17) : 0);
  }

  clear() {
    this.used = 0;
  }

  get count() {
    return this.used / stride;
  }

  ellipse(x: number, y: number, rx: number, ry: number, style: VoxletEllipseStyle) {
    this.shape(x, y, rx, ry, style, 0, style.rotation ?? 0);
  }

  rect(x: number, y: number, width: number, height: number, style: VoxletEffectStyle) {
    this.shape(x, y, width / 2, height / 2, style, 1, style.rotation ?? 0);
  }

  segment(x0: number, y0: number, x1: number, y1: number, width: number, style: VoxletEffectStyle) {
    const dx = x1 - x0, dy = y1 - y0;
    this.shape((x0 + x1) / 2, (y0 + y1) / 2, Math.hypot(dx, dy) / 2,
      width / 2, style, 1, Math.atan2(dy, dx));
  }

  /** Radiant core with a wide coloured penumbra. */
  glow(x: number, y: number, rx: number, ry: number, style: VoxletEffectStyle) {
    this.shape(x, y, rx, ry, style, 4, style.rotation ?? 0);
  }

  /** Four-point specular streak, measured from its centre to the tips. */
  flare(x: number, y: number, rx: number, ry: number, style: VoxletEffectStyle) {
    this.shape(x, y, rx, ry, style, 5, style.rotation ?? 0);
  }

  /** Solid four-point star, with a valley at 35% of the diagonal radius. */
  star(x: number, y: number, rx: number, ry: number, style: VoxletEffectStyle) {
    this.shape(x, y, rx, ry, style, 7, style.rotation ?? 0);
  }

  /** Outline with an independent stroke width, even for very flat ellipses. */
  ring(x: number, y: number, rx: number, ry: number, width: number, style: Omit<VoxletEllipseStyle, 'inner' | 'falloff'>) {
    if (!(width > 0 && rx > 0 && ry > 0)) return;
    const half = width / 2;
    this.shape(x, y, rx + half, ry + half,
      { ...style, falloff: half / (ry + half), inner: half / (rx + half) }, 8, style.rotation ?? 0);
  }

  /** A tapered light starting at (x,y), fading out towards its wide end. */
  cone(x: number, y: number, length: number, halfWidth: number, style: VoxletEffectStyle) {
    const a = style.rotation ?? 0;
    this.shape(x + Math.cos(a) * length / 2, y + Math.sin(a) * length / 2,
      length / 2, halfWidth, style, 6, a);
  }

  private shape(x: number, y: number, a: number, b: number, style: VoxletEllipseStyle, kind: number, angle: number) {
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
      kind + this.tag, falloff, start, sweep,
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
