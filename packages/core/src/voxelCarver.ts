import type { PaletteSlots, SemanticColorSlot, VoxelViews } from './types.js';

export interface CarvedVoxelData {
  slices: string[][];
  occupancy: boolean[][][];
  voxelCount: number;
}

export interface BakedAtlasData {
  atlasRgba: Uint8Array;
  flatRgba: Uint8Array;
  sliceWidth: number;
  sliceHeight: number;
  sliceCount: number;
}

const SLICE_DIM = 16;
const MAX_ATLAS_CACHE = 32;
const atlasCache = new Map<string, BakedAtlasData>();

export function normalizeGridRows(rows: string[]): string[][] {
  const out: string[][] = [];
  for (let y = 0; y < SLICE_DIM; y++) {
    const row = (rows[y] ?? '').padEnd(SLICE_DIM, '.').slice(0, SLICE_DIM);
    out.push(row.split(''));
  }
  return out;
}

/**
 * 4-view orthographic intersection carving (front, back, side, top) -> 16 horizontal slices.
 */
export function carveVoxelStack(views: VoxelViews): CarvedVoxelData {
  const front = normalizeGridRows(views.front);
  const back = normalizeGridRows(views.back);
  const side = normalizeGridRows(views.side);
  const top = normalizeGridRows(views.top);

  const occupancy: boolean[][][] = Array.from({ length: SLICE_DIM }, () =>
    Array.from({ length: SLICE_DIM }, () => Array<boolean>(SLICE_DIM).fill(false))
  );

  let voxelCount = 0;
  for (let z = 0; z < SLICE_DIM; z++) {
    const r = 15 - z;
    for (let y = 0; y < SLICE_DIM; y++) {
      for (let x = 0; x < SLICE_DIM; x++) {
        const solid =
          front[r][x] !== '.' &&
          back[r][15 - x] !== '.' &&
          side[r][y] !== '.' &&
          top[y][x] !== '.';
        occupancy[z][y][x] = solid;
        if (solid) voxelCount++;
      }
    }
  }

  const slices: string[][] = [];
  for (let z = 0; z < SLICE_DIM; z++) {
    const r = 15 - z;
    const grid = Array.from({ length: SLICE_DIM }, () => Array<string>(SLICE_DIM).fill('.'));
    for (let y = 0; y < SLICE_DIM; y++) {
      for (let x = 0; x < SLICE_DIM; x++) {
        if (!occupancy[z][y][x]) continue;
        const fc = front[r][x];
        const bc = back[r][15 - x];
        const sc = side[r][y];
        const tc = top[y][x];
        const expFront = y === 15 || !occupancy[z][y + 1][x];
        const expBack = y === 0 || !occupancy[z][y - 1][x];
        const expTop = z === 15 || !occupancy[z + 1][y][x];
        const expSide = x === 0 || x === 15 || !occupancy[z][y][x - 1] || !occupancy[z][y][x + 1];

        let col = fc;
        if (expFront && y >= 7) col = fc;
        else if (expBack && y <= 6) col = bc;
        else if (expTop) col = tc;
        else if (expSide) col = sc;
        grid[y][x] = col === '.' ? 'b' : col;
      }
    }
    slices.push(grid.map((row) => row.join('')));
  }

  return { slices, occupancy, voxelCount };
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '').trim();
  const full =
    clean.length === 3
      ? `${clean[0]}${clean[0]}${clean[1]}${clean[1]}${clean[2]}${clean[2]}`
      : clean.padEnd(6, '0').slice(0, 6);
  const num = parseInt(full, 16);
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

function writeSliceRowsToRgba(
  rows: string[],
  palette: PaletteSlots,
  factor: number,
  target: Uint8Array,
  byteOffset: number
): void {
  for (let y = 0; y < SLICE_DIM; y++) {
    const row = rows[y] ?? '................';
    for (let x = 0; x < SLICE_DIM; x++) {
      const ch = row[x] ?? '.';
      const idx = byteOffset + (y * SLICE_DIM + x) * 4;
      if (ch === '.') {
        target[idx] = 0;
        target[idx + 1] = 0;
        target[idx + 2] = 0;
        target[idx + 3] = 0;
        continue;
      }
      const hex = palette[ch as SemanticColorSlot] ?? palette.b;
      const [r, g, b] = hexToRgb(hex);
      const depth = ch === 'e' || ch === 'a' ? 1 : factor;
      target[idx] = Math.min(255, Math.max(0, Math.round(r * depth)));
      target[idx + 1] = Math.min(255, Math.max(0, Math.round(g * depth)));
      target[idx + 2] = Math.min(255, Math.max(0, Math.round(b * depth)));
      target[idx + 3] = 255;
    }
  }
}

export function bakeAtlasRgba(
  views: VoxelViews,
  palette: PaletteSlots,
  cacheKey?: string
): BakedAtlasData {
  if (cacheKey && atlasCache.has(cacheKey)) {
    const hit = atlasCache.get(cacheKey)!;
    atlasCache.delete(cacheKey);
    atlasCache.set(cacheKey, hit);
    return hit;
  }

  const carved = carveVoxelStack(views);
  const sliceBytes = SLICE_DIM * SLICE_DIM * 4;
  const atlasRgba = new Uint8Array(sliceBytes * SLICE_DIM);
  const flatRgba = new Uint8Array(sliceBytes);

  for (let z = 0; z < SLICE_DIM; z++) {
    const depthFactor = 0.83 + (z / 15) * 0.22;
    writeSliceRowsToRgba(carved.slices[z], palette, depthFactor, atlasRgba, z * sliceBytes);
  }
  const frontNormalized = normalizeGridRows(views.front).map((r) => r.join(''));
  writeSliceRowsToRgba(frontNormalized, palette, 1, flatRgba, 0);

  const baked: BakedAtlasData = {
    atlasRgba,
    flatRgba,
    sliceWidth: SLICE_DIM,
    sliceHeight: SLICE_DIM,
    sliceCount: SLICE_DIM,
  };

  if (cacheKey) {
    if (atlasCache.size >= MAX_ATLAS_CACHE) {
      const oldestKey = atlasCache.keys().next().value;
      if (oldestKey !== undefined) atlasCache.delete(oldestKey);
    }
    atlasCache.set(cacheKey, baked);
  }
  return baked;
}

export function clearAtlasCache(): void {
  atlasCache.clear();
}
