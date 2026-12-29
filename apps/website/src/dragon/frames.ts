import { duration, type Clip } from './timing';

export const columns = 13, extent = 68, origin = [39, 63];

// The exporter and the player use the same table. The faster running
// clip gets more samples per second than the breathing loop.
const counts = { start: 23, run: 24, stop: 23, rest: 11, land: 15, probe: 39, glance: 24 } as const;
const ranges = {} as Record<Clip, number>;
export const exposures: { clip: Clip; ms: number }[] = [];
for (const clip of Object.keys(counts) as Clip[]) {
  ranges[clip] = exposures.length;
  const count = counts[clip];
  for (let i = 0; i < count; i++) {
    exposures.push({ clip, ms: Math.round(duration[clip] * i / count) });
  }
}

export function exposureIndex(clip: Clip, ms: number) {
  const n = counts[clip];
  return ranges[clip] + Math.min(n - 1, Math.round(ms * n / duration[clip]));
}

export function drawExposure(c: CanvasRenderingContext2D, sheet: HTMLImageElement, x: number, ground: number,
  scale: number, k: number) {
  if (!sheet.naturalWidth) return;
  const side = sheet.naturalWidth / columns;
  c.drawImage(sheet, k % columns * side, Math.floor(k / columns) * side, side, side,
    x - scale * origin[0], ground - scale * origin[1], scale * extent, scale * extent);
}
