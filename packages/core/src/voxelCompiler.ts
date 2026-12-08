import type {
  ActorRigSpec,
  BakedVoxelStack,
  CharacterSpec,
  FlexiblePalette,
  MotionClip,
  VoxelDimensions,
  VoxelModelSpec,
  VoxelSource,
  VoxelViews,
} from './types.js';

export interface CompileVoxelOptions {
  palette?: FlexiblePalette;
  depthShading?: false | { min: number; max: number };
  cacheKey?: string;
}

export interface SpriteStackStripOptions {
  sliceWidth: number;
  sliceHeight: number;
  sliceCount?: number;
  direction?: 'vertical' | 'horizontal';
  bottomToTop?: boolean;
}

const MAX_COMPILED_CACHE = 64;
const compiledStackCache = new Map<string, BakedVoxelStack>();

function hexToRgba(hex: string): [number, number, number, number] {
  const clean = hex.replace('#', '').trim();
  if (clean.length === 8) {
    const num = parseInt(clean, 16);
    return [(num >>> 24) & 255, (num >>> 16) & 255, (num >>> 8) & 255, num & 255];
  }
  const full =
    clean.length === 3
      ? `${clean[0]}${clean[0]}${clean[1]}${clean[1]}${clean[2]}${clean[2]}`
      : clean.padEnd(6, '0').slice(0, 6);
  const num = parseInt(full, 16);
  if (Number.isNaN(num)) return [128, 128, 128, 255];
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255, 255];
}

function normalizeRows(rows: string[], width: number, height: number): string[][] {
  const out: string[][] = [];
  for (let y = 0; y < height; y++) {
    const row = (rows[y] ?? '').padEnd(width, '.').slice(0, width);
    out.push(row.split(''));
  }
  return out;
}

function inferOrthoDimensions(views: VoxelViews): VoxelDimensions {
  const frontH = views.front.length || 16;
  const frontW = views.front[0]?.length || 16;
  const topH = views.top.length || 16;
  const topW = views.top[0]?.length || frontW;
  const sideH = views.side.length || frontH;
  const sideW = views.side[0]?.length || topH;

  const width = Math.max(1, frontW, topW);
  const depth = Math.max(1, topH, sideW);
  const height = Math.max(1, frontH, sideH, views.back.length || 1);
  return { width, depth, height };
}

function computeDepthFactor(
  z: number,
  height: number,
  depthShading: false | { min: number; max: number }
): number {
  if (depthShading === false) return 1;
  if (height <= 1) return depthShading.max;
  const t = z / (height - 1);
  return depthShading.min + t * (depthShading.max - depthShading.min);
}

function writeIndexedSliceToRgba(
  rows: string[],
  width: number,
  depth: number,
  palette: FlexiblePalette,
  factor: number,
  emissiveSet: Set<string>
): Uint8Array {
  const out = new Uint8Array(width * depth * 4);
  for (let y = 0; y < depth; y++) {
    const row = rows[y] ?? '';
    for (let x = 0; x < width; x++) {
      const ch = row[x] ?? '.';
      if (ch === '.' || ch === ' ') continue;
      const hex = palette[ch] ?? palette.b ?? '#888888';
      const [r, g, b, a] = hexToRgba(hex);
      const shade = emissiveSet.has(ch) ? 1 : factor;
      const idx = (y * width + x) * 4;
      out[idx] = Math.min(255, Math.max(0, Math.round(r * shade)));
      out[idx + 1] = Math.min(255, Math.max(0, Math.round(g * shade)));
      out[idx + 2] = Math.min(255, Math.max(0, Math.round(b * shade)));
      out[idx + 3] = a;
    }
  }
  return out;
}

function buildFrontFlatFromSlices(
  slicesRgba: Uint8Array[],
  width: number,
  depth: number,
  height: number
): Uint8Array {
  const flat = new Uint8Array(width * height * 4);
  for (let z = 0; z < height; z++) {
    const r = height - 1 - z;
    const slice = slicesRgba[z];
    for (let x = 0; x < width; x++) {
      // Project front-most opaque voxel (from y = depth - 1 back toward y = 0)
      for (let y = depth - 1; y >= 0; y--) {
        const sIdx = (y * width + x) * 4;
        if (slice[sIdx + 3] > 0) {
          const fIdx = (r * width + x) * 4;
          flat[fIdx] = slice[sIdx];
          flat[fIdx + 1] = slice[sIdx + 1];
          flat[fIdx + 2] = slice[sIdx + 2];
          flat[fIdx + 3] = slice[sIdx + 3];
          break;
        }
      }
    }
  }
  return flat;
}

function compileOrthoViews(
  views: VoxelViews,
  palette: FlexiblePalette,
  depthShading: false | { min: number; max: number },
  cacheKey: string
): BakedVoxelStack {
  const { width, depth, height } = inferOrthoDimensions(views);
  const front = normalizeRows(views.front, width, height);
  const back = normalizeRows(views.back, width, height);
  const side = normalizeRows(views.side, depth, height);
  const top = normalizeRows(views.top, width, depth);

  const occupancy: boolean[][][] = Array.from({ length: height }, () =>
    Array.from({ length: depth }, () => Array<boolean>(width).fill(false))
  );

  for (let z = 0; z < height; z++) {
    const r = height - 1 - z;
    for (let y = 0; y < depth; y++) {
      for (let x = 0; x < width; x++) {
        occupancy[z][y][x] =
          front[r][x] !== '.' &&
          back[r][width - 1 - x] !== '.' &&
          side[r][y] !== '.' &&
          top[y][x] !== '.';
      }
    }
  }

  const emissiveSet = new Set(['e', 'a']);
  const slicesRgba: Uint8Array[] = [];
  const halfDepth = Math.floor(depth / 2);

  for (let z = 0; z < height; z++) {
    const r = height - 1 - z;
    const rows: string[] = [];
    for (let y = 0; y < depth; y++) {
      let rowStr = '';
      for (let x = 0; x < width; x++) {
        if (!occupancy[z][y][x]) {
          rowStr += '.';
          continue;
        }
        const fc = front[r][x];
        const bc = back[r][width - 1 - x];
        const sc = side[r][y];
        const tc = top[y][x];
        const expFront = y === depth - 1 || !occupancy[z][y + 1][x];
        const expBack = y === 0 || !occupancy[z][y - 1][x];
        const expTop = z === height - 1 || !occupancy[z + 1][y][x];
        const expSide =
          x === 0 || x === width - 1 || !occupancy[z][y][x - 1] || !occupancy[z][y][x + 1];

        let col = fc;
        if (expFront && y >= halfDepth) col = fc;
        else if (expBack && y < halfDepth) col = bc;
        else if (expTop) col = tc;
        else if (expSide) col = sc;
        rowStr += col === '.' ? 'b' : col;
      }
      rows.push(rowStr);
    }
    const factor = computeDepthFactor(z, height, depthShading);
    slicesRgba.push(writeIndexedSliceToRgba(rows, width, depth, palette, factor, emissiveSet));
  }

  const frontFlatRows = front.map((r) => r.join(''));
  const flatRgba = writeIndexedSliceToRgba(frontFlatRows, width, height, palette, 1, emissiveSet);

  return { width, depth, height, slicesRgba, flatRgba, cacheKey };
}

function compileIndexedSlices(
  source: Extract<VoxelSource, { kind: 'indexed-slices' }>,
  palette: FlexiblePalette,
  depthShading: false | { min: number; max: number },
  cacheKey: string
): BakedVoxelStack {
  const width = Math.max(1, Math.floor(source.dimensions.width));
  const depth = Math.max(1, Math.floor(source.dimensions.depth));
  const height = Math.max(1, Math.floor(source.dimensions.height));
  const emissiveSet = new Set(source.emissiveKeys ?? ['e', 'a']);

  const slicesRgba: Uint8Array[] = [];
  for (let z = 0; z < height; z++) {
    const rawSlice = source.slices[z] ?? [];
    const normRows: string[] = [];
    for (let y = 0; y < depth; y++) {
      normRows.push((rawSlice[y] ?? '').padEnd(width, '.').slice(0, width));
    }
    const factor = computeDepthFactor(z, height, depthShading);
    slicesRgba.push(writeIndexedSliceToRgba(normRows, width, depth, palette, factor, emissiveSet));
  }

  const flatRgba = buildFrontFlatFromSlices(slicesRgba, width, depth, height);
  return { width, depth, height, slicesRgba, flatRgba, cacheKey };
}

function compileRgbaSlices(
  source: Extract<VoxelSource, { kind: 'rgba-slices' }>,
  depthShading: false | { min: number; max: number } | undefined,
  cacheKey: string
): BakedVoxelStack {
  const width = Math.max(1, Math.floor(source.dimensions.width));
  const depth = Math.max(1, Math.floor(source.dimensions.depth));
  const height = Math.max(1, Math.floor(source.dimensions.height));
  const sliceBytes = width * depth * 4;
  const slicesRgba: Uint8Array[] = [];

  for (let z = 0; z < height; z++) {
    const start = z * sliceBytes;
    const slice = new Uint8Array(sliceBytes);
    if (start < source.rgba.byteLength) {
      const end = Math.min(source.rgba.byteLength, start + sliceBytes);
      slice.set(source.rgba.subarray(start, end));
    }
    if (depthShading && typeof depthShading === 'object') {
      const factor = computeDepthFactor(z, height, depthShading);
      if (Math.abs(factor - 1) > 1e-4) {
        for (let i = 0; i < slice.byteLength; i += 4) {
          if (slice[i + 3] === 0) continue;
          slice[i] = Math.min(255, Math.max(0, Math.round(slice[i] * factor)));
          slice[i + 1] = Math.min(255, Math.max(0, Math.round(slice[i + 1] * factor)));
          slice[i + 2] = Math.min(255, Math.max(0, Math.round(slice[i + 2] * factor)));
        }
      }
    }
    slicesRgba.push(slice);
  }

  const flatRgba = buildFrontFlatFromSlices(slicesRgba, width, depth, height);
  return { width, depth, height, slicesRgba, flatRgba, cacheKey };
}

function defaultPaletteFallback(): FlexiblePalette {
  return {
    o: '#18181b',
    b: '#e4e4e7',
    s: '#a1a1aa',
    h: '#ffffff',
    a: '#38bdf8',
    e: '#09090b',
  };
}

export function compileVoxelSource(
  source: VoxelSource,
  opts: CompileVoxelOptions = {}
): BakedVoxelStack {
  if (opts.cacheKey && compiledStackCache.has(opts.cacheKey)) {
    const hit = compiledStackCache.get(opts.cacheKey)!;
    compiledStackCache.delete(opts.cacheKey);
    compiledStackCache.set(opts.cacheKey, hit);
    return hit;
  }

  const cacheKey = opts.cacheKey ?? `auto:${source.kind}:${Date.now()}`;
  let baked: BakedVoxelStack;

  if (source.kind === 'ortho-views') {
    const palette = opts.palette ?? source.palette ?? defaultPaletteFallback();
    const shading = opts.depthShading ?? { min: 0.83, max: 1.05 };
    baked = compileOrthoViews(source.views, palette, shading, cacheKey);
  } else if (source.kind === 'indexed-slices') {
    const palette = { ...source.palette, ...(opts.palette ?? {}) };
    const shading = opts.depthShading ?? { min: 0.83, max: 1.05 };
    baked = compileIndexedSlices(source, palette, shading, cacheKey);
  } else {
    // True-color RGBA passes through raw by default unless depthShading object is explicitly requested
    const shading = typeof opts.depthShading === 'object' ? opts.depthShading : false;
    baked = compileRgbaSlices(source, shading, cacheKey);
  }

  if (opts.cacheKey) {
    if (compiledStackCache.size >= MAX_COMPILED_CACHE) {
      const oldest = compiledStackCache.keys().next().value;
      if (oldest !== undefined) compiledStackCache.delete(oldest);
    }
    compiledStackCache.set(opts.cacheKey, baked);
  }

  return baked;
}

export function clearCompiledStackCache(): void {
  compiledStackCache.clear();
}

export function parseSpriteStackStrip(
  rgba: Uint8Array,
  stripWidth: number,
  stripHeight: number,
  opts: SpriteStackStripOptions
): Extract<VoxelSource, { kind: 'rgba-slices' }> {
  const sw = Math.max(1, Math.floor(opts.sliceWidth));
  const sh = Math.max(1, Math.floor(opts.sliceHeight));
  const direction = opts.direction ?? 'vertical';
  const bottomToTop = opts.bottomToTop ?? true;

  const maxSlots =
    direction === 'vertical' ? Math.floor(stripHeight / sh) : Math.floor(stripWidth / sw);
  const count = Math.max(1, Math.min(maxSlots, opts.sliceCount ?? maxSlots));

  const out = new Uint8Array(sw * sh * count * 4);
  const sliceBytes = sw * sh * 4;

  for (let i = 0; i < count; i++) {
    const srcIdx = bottomToTop ? count - 1 - i : i;
    const originX = direction === 'horizontal' ? srcIdx * sw : 0;
    const originY = direction === 'vertical' ? srcIdx * sh : 0;
    const dstOffset = i * sliceBytes;

    for (let y = 0; y < sh; y++) {
      const sy = originY + y;
      if (sy >= stripHeight) continue;
      for (let x = 0; x < sw; x++) {
        const sx = originX + x;
        if (sx >= stripWidth) continue;
        const sOff = (sy * stripWidth + sx) * 4;
        if (sOff + 3 >= rgba.byteLength) continue;
        const dOff = dstOffset + (y * sw + x) * 4;
        out[dOff] = rgba[sOff];
        out[dOff + 1] = rgba[sOff + 1];
        out[dOff + 2] = rgba[sOff + 2];
        out[dOff + 3] = rgba[sOff + 3];
      }
    }
  }

  return {
    kind: 'rgba-slices',
    dimensions: { width: sw, depth: sh, height: count },
    rgba: out,
  };
}

export function resolveModelSource(model: VoxelModelSpec, frameId?: string): VoxelSource | null {
  if (frameId && model.frames?.[frameId]) {
    return model.frames[frameId];
  }
  if (model.defaultFrameId && model.frames?.[model.defaultFrameId]) {
    return model.frames[model.defaultFrameId];
  }
  if (model.source) return model.source;
  if (model.frames) {
    const firstKey = Object.keys(model.frames)[0];
    if (firstKey) return model.frames[firstKey];
  }
  return null;
}

export function characterToActorRig(
  character: CharacterSpec,
  palette?: FlexiblePalette
): ActorRigSpec {
  const clips: Record<string, MotionClip> = character.customClips ? { ...character.customClips } : {};
  return {
    id: `${character.packId}/${character.id}`,
    name: character.name,
    supportsExpression: character.supportsExpression,
    rootModel: {
      id: `${character.id}-model`,
      name: character.name,
      source: {
        kind: 'ortho-views',
        views: character.views,
        palette,
      },
    },
    clips,
    stateMap: character.stateOverrides ? { ...character.stateOverrides } : undefined,
  };
}
