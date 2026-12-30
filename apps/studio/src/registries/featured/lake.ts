import { assetUrl } from '../../shared/assetUrl.ts';
import { qingqiuCamera } from './qingqiu.ts';

// Native scene and framing for the live lake backdrop and opaque exports.
export const lakeScene = assetUrl('playground/featured-lake.vxc');
export const lakeCamera = qingqiuCamera;
export const lakeFrame = [960, 540] as const;
export const lakeSampling = { detail: 'full', particleBudget: 1_500_000 } as const;
export const lakeBaseColor = 0x011b2c;
export const lakeBase = '#011b2c';

export const duskStops = [
  [0, '#40296852'], [.36, '#ee806650'], [.5, '#ffd5966e'], [.58, '#b4658529'], [.95, '#b4658500'],
] as const;

// UI library thumbnail icon only. Never used for the viewport or exports.
export const lakeArt = assetUrl('playground/featured-lake.png');
export const dusk = 'linear-gradient(' + duskStops.map(([y, color]) => color + ' ' + Math.round(y * 100) + '%').join(', ') + ')';
export const lakeThumbnail = `${dusk}, ${lakeBase} url("${lakeArt}") center / cover no-repeat`;

export interface DuskRampGrid {
  width: 1;
  height: number;
  rgba: Uint8Array;
  uv: readonly [number, number, number, number];
}

function parsePremulStop(hex: string): [number, number, number, number] {
  const r = parseInt(hex.slice(1, 3), 16);
  const g = parseInt(hex.slice(3, 5), 16);
  const b = parseInt(hex.slice(5, 7), 16);
  const a = hex.length >= 9 ? parseInt(hex.slice(7, 9), 16) : 255;
  const k = a / 255;
  return [r * k, g * k, b * k, a];
}

function clampByte(value: number, max = 255): number {
  return Math.max(0, Math.min(max, Math.round(value)));
}

/** Precompute the exact five-stop dusk ramp as a 1D premultiplied RGBA8 grid.
 * With 101 rows, all hundredth stops (0, 0.36, 0.50, 0.58, 0.95) land on texel centers. */
export function buildDuskRamp(steps = 101): DuskRampGrid {
  const height = Math.max(2, Math.round(steps));
  const stops = duskStops.map(([offset, color]) => [offset, ...parsePremulStop(color)] as const);
  const rgba = new Uint8Array(height * 4);
  let i = 0;
  for (let row = 0; row < height; row++) {
    const y = row / (height - 1);
    while (i + 1 < stops.length && y > stops[i + 1][0]) i++;
    const a = stops[i];
    const b = stops[Math.min(i + 1, stops.length - 1)];
    const span = b[0] - a[0];
    const t = span > 0 ? Math.max(0, Math.min(1, (y - a[0]) / span)) : 0;
    const outA = clampByte(a[4] + (b[4] - a[4]) * t);
    const base = row * 4;
    rgba[base] = clampByte(a[1] + (b[1] - a[1]) * t, outA);
    rgba[base + 1] = clampByte(a[2] + (b[2] - a[2]) * t, outA);
    rgba[base + 2] = clampByte(a[3] + (b[3] - a[3]) * t, outA);
    rgba[base + 3] = outA;
  }
  return { width: 1, height, rgba, uv: [0.5, 0.5 / height, 0, (height - 1) / height] };
}

export const duskGrid = buildDuskRamp();

export function lakeCover(width: number, height: number, frame: readonly [number, number] = lakeFrame) {
  const scale = Math.max(width / frame[0], height / frame[1]);
  const w = frame[0] * scale;
  const h = frame[1] * scale;
  return { x: (width - w) / 2, y: (height - h) / 2, width: w, height: h };
}
