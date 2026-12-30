// Thin, screen-space light trails over the engine's depth-tested geometry.
// All coordinates are fractions of the image height about the frame centre.
import { VoxletEffects } from '@voxlet/web';

export const ice = 0x6be8ff, gold = 0xffbd54, white = 0xfffdf2;
export type Ink = number | string;
export const hex = (color: Ink) => typeof color === 'number' ? color : parseInt(color.slice(1), 16);
export const turn = Math.PI * 2;
export const clamp = (v: number) => Math.max(0, Math.min(1, v));
export const ramp = (v: number, a: number, b: number) => clamp((v - a) / (b - a));
export function ease(v: number, a: number, b: number) {
  const t = ramp(v, a, b);
  return t * t * (3 - 2 * t);
}
export const pulse = (t: number, at: number, span: number) => Math.exp(-(((t - at) / span) ** 2));
export function seed(i: number) {
  const n = Math.sin(i * 731.97 + 27.3) * 43758.5453;
  return n - Math.floor(n);
}

export function effectsFor(batch: VoxletEffects | undefined, width: number, height: number, id: string) {
  const aspect = width / height;
  if (batch && batch.width === aspect && batch.height === 1) {
    batch.clear();
    return batch;
  }
  return new VoxletEffects(aspect, 1, 'screen', id === 'anime' || id === 'isometric' ? [10, 9, 6] : undefined);
}

export function glow(fx: VoxletEffects, x: number, y: number, radius: number, color: Ink, alpha: number, ry = radius) {
  const a = clamp(alpha);
  if (!(a >= .01) || !(radius > 0) || !(ry > 0)) return;
  fx.glow(x + fx.width * .5, y + fx.height * .5, radius, ry, { color: hex(color), alpha: a });
}

export function flare(fx: VoxletEffects, x: number, y: number, size: number, color: Ink, power = 1) {
  const a = clamp(power);
  if (!(a >= .01) || !(size > 0)) return;
  const c = hex(color), cx = x + fx.width * .5, cy = y + fx.height * .5, r = Math.min(.44, size * .55);
  fx.glow(cx, cy, r, r, { color: c, alpha: a });
  fx.flare(cx, cy, size, Math.min(size * .75, .108) * .27, { color: c, alpha: a });
}

export function segment(fx: VoxletEffects, x0: number, y0: number, x1: number, y1: number, width: number, color: Ink, alpha: number) {
  const a = clamp(alpha);
  if (!(a > 0) || !(width > 0)) return;
  const cx = fx.width * .5, cy = fx.height * .5;
  fx.segment(x0 + cx, y0 + cy, x1 + cx, y1 + cy, width, { color: hex(color), alpha: a });
}

export function dot(fx: VoxletEffects, x: number, y: number, size: number, color: Ink, alpha: number) {
  const a = clamp(alpha);
  if (!(a > 0) || !(size > 0)) return;
  const half = size * .5;
  fx.rect(x + half + fx.width * .5, y + half + fx.height * .5, size, size, { color: hex(color), alpha: a });
}

export function ring(fx: VoxletEffects, x: number, y: number, rx: number, ry: number, width: number, color: Ink, alpha: number, rotation = 0, start = 0, sweep = turn) {
  const a = clamp(alpha);
  if (!(a > 0) || !(rx > 0) || !(ry > 0) || !(width > 0) || !(sweep > 0)) return;
  fx.ring(x + fx.width * .5, y + fx.height * .5, rx, ry, width, { color: hex(color), alpha: a, rotation, start, sweep });
}

export function beam(fx: VoxletEffects, x: number, y: number, length: number, halfWidth: number, rotation: number, color: Ink, alpha: number) {
  const a = clamp(alpha);
  if (!(a > 0) || !(length > 0) || !(halfWidth > 0)) return;
  fx.cone(x + fx.width * .5, y + fx.height * .5, length, halfWidth, { color: hex(color), alpha: a, rotation });
}
