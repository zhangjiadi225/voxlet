export type PixelDownscaleMode = 'contrast' | 'nearest' | 'lanczos';

export interface ImagePixelizeOptions {
  targetHeight: number;
  mode: PixelDownscaleMode;
  outlineExpand: number;
  paletteColors: 8 | 16 | 32 | 64 | null;
  ditherStrength: number;
  bgTolerance: number;
}

export interface ImagePixelizePreviewResult {
  dataUrl: string;
  width: number;
  height: number;
  opaquePixels: number;
  estimatedVxcKb: number;
  srcWidth: number;
  srcHeight: number;
}

export type MeshRepresentationMode = 'surfel' | 'sparse-voxel';

export interface MeshBudgetEstimate {
  estimatedVoxels: number;
  estimatedVramKb: number;
  estimatedVxcKb: number;
  tierLabel: string;
  tierColor: string;
}

const BAYER_4X4: readonly (readonly number[])[] = [
  [0 / 16, 8 / 16, 2 / 16, 10 / 16],
  [12 / 16, 4 / 16, 14 / 16, 6 / 16],
  [3 / 16, 11 / 16, 1 / 16, 9 / 16],
  [15 / 16, 7 / 16, 13 / 16, 5 / 16],
];

type RgbColor = [number, number, number];

function clampByte(v: number): number {
  if (v <= 0) return 0;
  if (v >= 255) return 255;
  return Math.round(v);
}

function luma(r: number, g: number, b: number): number {
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/**
 * Border-seeded BFS floodfill background removal.
 * Runs only when fewer than 5% of pixels are already transparent so curated alpha masks
 * and interior whites/eyes are preserved.
 */
export function removeBgFloodfill(imageData: ImageData, tolerance: number): ImageData {
  const { width, height, data } = imageData;
  const total = width * height;
  if (tolerance <= 0 || total === 0) return imageData;

  let transparentCount = 0;
  for (let i = 0; i < total; i += 1) {
    if (data[i * 4 + 3] < 128) transparentCount += 1;
  }
  if (transparentCount / total >= 0.05) {
    return imageData;
  }

  // Collect opaque border pixels and find dominant outer background color bucket
  const borderIndices: number[] = [];
  for (let x = 0; x < width; x += 1) {
    borderIndices.push(x);
    if (height > 1) borderIndices.push((height - 1) * width + x);
  }
  for (let y = 1; y < height - 1; y += 1) {
    borderIndices.push(y * width);
    if (width > 1) borderIndices.push(y * width + (width - 1));
  }

  const buckets = new Map<number, { count: number; r: number; g: number; b: number }>();
  for (let i = 0; i < borderIndices.length; i += 1) {
    const p = borderIndices[i] * 4;
    if (data[p + 3] < 128) continue;
    const key = ((data[p] >> 3) << 10) | ((data[p + 1] >> 3) << 5) | (data[p + 2] >> 3);
    const entry = buckets.get(key);
    if (entry) {
      entry.count += 1;
      entry.r += data[p];
      entry.g += data[p + 1];
      entry.b += data[p + 2];
    } else {
      buckets.set(key, { count: 1, r: data[p], g: data[p + 1], b: data[p + 2] });
    }
  }

  let bestBucket: { count: number; r: number; g: number; b: number } | null = null;
  for (const entry of buckets.values()) {
    if (!bestBucket || entry.count > bestBucket.count) {
      bestBucket = entry;
    }
  }
  if (!bestBucket) return imageData;

  const refR = bestBucket.r / bestBucket.count;
  const refG = bestBucket.g / bestBucket.count;
  const refB = bestBucket.b / bestBucket.count;
  const tolSq = tolerance * tolerance;

  const matchesBg = (idx: number): boolean => {
    const p = idx * 4;
    if (data[p + 3] < 128) return false;
    const dr = data[p] - refR;
    const dg = data[p + 1] - refG;
    const db = data[p + 2] - refB;
    return dr * dr + dg * dg + db * db <= tolSq;
  };

  const visited = new Uint8Array(total);
  const queue = new Int32Array(total);
  let head = 0;
  let tail = 0;

  for (let i = 0; i < borderIndices.length; i += 1) {
    const idx = borderIndices[i];
    if (visited[idx] === 0 && matchesBg(idx)) {
      visited[idx] = 1;
      queue[tail] = idx;
      tail += 1;
    }
  }

  while (head < tail) {
    const idx = queue[head];
    head += 1;
    data[idx * 4 + 3] = 0;

    const x = idx % width;
    const y = (idx - x) / width;

    if (x > 0) {
      const n = idx - 1;
      if (visited[n] === 0 && matchesBg(n)) {
        visited[n] = 1;
        queue[tail] = n;
        tail += 1;
      }
    }
    if (x + 1 < width) {
      const n = idx + 1;
      if (visited[n] === 0 && matchesBg(n)) {
        visited[n] = 1;
        queue[tail] = n;
        tail += 1;
      }
    }
    if (y > 0) {
      const n = idx - width;
      if (visited[n] === 0 && matchesBg(n)) {
        visited[n] = 1;
        queue[tail] = n;
        tail += 1;
      }
    }
    if (y + 1 < height) {
      const n = idx + width;
      if (visited[n] === 0 && matchesBg(n)) {
        visited[n] = 1;
        queue[tail] = n;
        tail += 1;
      }
    }
  }

  return imageData;
}

/**
 * 3x3 contrast-aware outline expansion mirroring Rust PixelOE:
 * strengthens dark contours against bright neighborhoods while preserving bright highlights/eyes.
 */
export function expandOutlinesContrastAware(src: ImageData, strength: number): ImageData {
  const { width, height, data } = src;
  const outBytes = new Uint8ClampedArray(data);
  const k = Math.max(0, Math.min(1, strength));
  if (k <= 0 || width === 0 || height === 0) {
    return new ImageData(outBytes, width, height);
  }

  const neighborLumas: number[] = [];

  for (let y = 0; y < height; y += 1) {
    const y0 = Math.max(0, y - 1);
    const y1 = Math.min(height - 1, y + 1);
    for (let x = 0; x < width; x += 1) {
      const cOff = (y * width + x) * 4;
      if (data[cOff + 3] < 128) continue;

      const x0 = Math.max(0, x - 1);
      const x1 = Math.min(width - 1, x + 1);

      let minL = 256;
      let maxL = -1;
      let minOff = cOff;
      let maxOff = cOff;
      neighborLumas.length = 0;

      for (let ny = y0; ny <= y1; ny += 1) {
        const rowBase = ny * width;
        for (let nx = x0; nx <= x1; nx += 1) {
          const nOff = (rowBase + nx) * 4;
          if (data[nOff + 3] < 128) continue;
          const l = luma(data[nOff], data[nOff + 1], data[nOff + 2]);
          neighborLumas.push(l);
          if (l < minL) {
            minL = l;
            minOff = nOff;
          }
          if (l > maxL) {
            maxL = l;
            maxOff = nOff;
          }
        }
      }

      if (neighborLumas.length < 3) continue;
      const contrast = maxL - minL;
      if (contrast < 18) continue;

      neighborLumas.sort((a, b) => a - b);
      const medianL = neighborLumas[neighborLumas.length >> 1];
      const darkSpan = medianL - minL;
      const brightSpan = maxL - medianL;

      // Selective dark-outline strengthening when dark line touches brighter region
      if (darkSpan > brightSpan * 1.15 && darkSpan > 14) {
        const w = Math.min(1, k * (darkSpan / 96));
        outBytes[cOff] = clampByte(data[cOff] + (data[minOff] - data[cOff]) * w);
        outBytes[cOff + 1] = clampByte(data[cOff + 1] + (data[minOff + 1] - data[cOff + 1]) * w);
        outBytes[cOff + 2] = clampByte(data[cOff + 2] + (data[minOff + 2] - data[cOff + 2]) * w);
      } else if (brightSpan > darkSpan * 1.35 && brightSpan > 20) {
        // Bright highlight / eye preservation inside darker regions
        const w = Math.min(0.65, k * 0.55 * (brightSpan / 110));
        outBytes[cOff] = clampByte(data[cOff] + (data[maxOff] - data[cOff]) * w);
        outBytes[cOff + 1] = clampByte(data[cOff + 1] + (data[maxOff + 1] - data[cOff + 1]) * w);
        outBytes[cOff + 2] = clampByte(data[cOff + 2] + (data[maxOff + 2] - data[cOff + 2]) * w);
      }
    }
  }

  return new ImageData(outBytes, width, height);
}

function buildMedianCutPalette(samples: RgbColor[], maxColors: number): RgbColor[] {
  if (samples.length === 0) return [[0, 0, 0]];
  if (samples.length <= maxColors) return samples;

  const buckets: RgbColor[][] = [samples.slice()];

  while (buckets.length < maxColors) {
    let splitIdx = -1;
    let bestRange = -1;
    let splitChannel = 0;

    for (let i = 0; i < buckets.length; i += 1) {
      const bucket = buckets[i];
      if (bucket.length < 2) continue;

      let minR = 255, maxR = 0;
      let minG = 255, maxG = 0;
      let minB = 255, maxB = 0;
      for (let j = 0; j < bucket.length; j += 1) {
        const c = bucket[j];
        if (c[0] < minR) minR = c[0];
        if (c[0] > maxR) maxR = c[0];
        if (c[1] < minG) minG = c[1];
        if (c[1] > maxG) maxG = c[1];
        if (c[2] < minB) minB = c[2];
        if (c[2] > maxB) maxB = c[2];
      }
      const rRange = maxR - minR;
      const gRange = maxG - minG;
      const bRange = maxB - minB;
      const range = Math.max(rRange, gRange, bRange);
      if (range > bestRange) {
        bestRange = range;
        splitIdx = i;
        splitChannel = rRange >= gRange && rRange >= bRange ? 0 : gRange >= bRange ? 1 : 2;
      }
    }

    if (splitIdx === -1 || bestRange <= 0) break;
    const target = buckets.splice(splitIdx, 1)[0];
    target.sort((a, b) => a[splitChannel] - b[splitChannel]);
    const mid = target.length >> 1;
    buckets.push(target.slice(0, mid));
    buckets.push(target.slice(mid));
  }

  return buckets.map((bucket) => {
    let sr = 0, sg = 0, sb = 0;
    for (let i = 0; i < bucket.length; i += 1) {
      sr += bucket[i][0];
      sg += bucket[i][1];
      sb += bucket[i][2];
    }
    const n = bucket.length || 1;
    return [clampByte(sr / n), clampByte(sg / n), clampByte(sb / n)] as RgbColor;
  });
}

function quantizeWithBayer(
  imageData: ImageData,
  paletteColors: number,
  ditherStrength: number
): void {
  const { width, height, data } = imageData;
  const total = width * height;
  const samples: RgbColor[] = [];
  const stride = Math.max(1, Math.floor(total / 4096));

  for (let i = 0; i < total; i += stride) {
    const p = i * 4;
    if (data[p + 3] < 128) continue;
    samples.push([data[p], data[p + 1], data[p + 2]]);
  }
  if (samples.length === 0) return;

  const palette = buildMedianCutPalette(samples, paletteColors);
  const spread = Math.max(0, Math.min(1, ditherStrength)) * 48;

  for (let y = 0; y < height; y += 1) {
    const bayerRow = BAYER_4X4[y & 3];
    for (let x = 0; x < width; x += 1) {
      const p = (y * width + x) * 4;
      if (data[p + 3] < 128) continue;

      const bias = spread > 0 ? (bayerRow[x & 3] - 0.5) * spread : 0;
      const rr = clampByte(data[p] + bias);
      const gg = clampByte(data[p + 1] + bias);
      const bb = clampByte(data[p + 2] + bias);

      let bestDist = Infinity;
      let bestColor = palette[0];
      for (let k = 0; k < palette.length; k += 1) {
        const c = palette[k];
        const dr = rr - c[0];
        const dg = gg - c[1];
        const db = bb - c[2];
        const dist = dr * dr + dg * dg + db * db;
        if (dist < bestDist) {
          bestDist = dist;
          bestColor = c;
        }
      }

      data[p] = bestColor[0];
      data[p + 1] = bestColor[1];
      data[p + 2] = bestColor[2];
    }
  }
}

export function pixelizeImagePreview(
  img: HTMLImageElement,
  opts: ImagePixelizeOptions
): ImagePixelizePreviewResult {
  const srcWidth = Math.max(1, img.naturalWidth || img.width || 1);
  const srcHeight = Math.max(1, img.naturalHeight || img.height || 1);

  // Cap intermediate preprocessing canvas at 512px max edge for instant slider feedback
  const workScale = Math.min(1, 512 / Math.max(srcWidth, srcHeight));
  const workW = Math.max(1, Math.round(srcWidth * workScale));
  const workH = Math.max(1, Math.round(srcHeight * workScale));

  const workCanvas = document.createElement('canvas');
  workCanvas.width = workW;
  workCanvas.height = workH;
  const workCtx = workCanvas.getContext('2d');
  if (!workCtx) {
    return {
      dataUrl: '',
      width: 0,
      height: 0,
      opaquePixels: 0,
      estimatedVxcKb: 0,
      srcWidth,
      srcHeight,
    };
  }

  workCtx.drawImage(img, 0, 0, workW, workH);
  let working = workCtx.getImageData(0, 0, workW, workH);

  if (opts.bgTolerance > 0) {
    removeBgFloodfill(working, opts.bgTolerance);
  }
  if (opts.mode === 'contrast' && opts.outlineExpand > 0) {
    working = expandOutlinesContrastAware(working, opts.outlineExpand);
  }
  workCtx.putImageData(working, 0, 0);

  const clampedHeight = Math.max(16, Math.min(srcHeight, Math.round(opts.targetHeight)));
  const outWidth = Math.max(8, Math.round((srcWidth / srcHeight) * clampedHeight));
  const outHeight = clampedHeight;

  const outCanvas = document.createElement('canvas');
  outCanvas.width = outWidth;
  outCanvas.height = outHeight;
  const outCtx = outCanvas.getContext('2d');
  if (!outCtx) {
    return {
      dataUrl: '',
      width: outWidth,
      height: outHeight,
      opaquePixels: 0,
      estimatedVxcKb: 0,
      srcWidth,
      srcHeight,
    };
  }

  if (opts.mode === 'nearest') {
    outCtx.imageSmoothingEnabled = false;
  } else {
    outCtx.imageSmoothingEnabled = true;
    outCtx.imageSmoothingQuality = 'high';
  }
  outCtx.drawImage(workCanvas, 0, 0, outWidth, outHeight);

  const outData = outCtx.getImageData(0, 0, outWidth, outHeight);
  const d = outData.data;
  const total = outWidth * outHeight;

  // Crisp alpha threshold so pixel sprites stay razor sharp
  const alphaCutoff = opts.mode === 'contrast' ? 108 : 96;
  for (let i = 0; i < total; i += 1) {
    const aIdx = i * 4 + 3;
    d[aIdx] = d[aIdx] >= alphaCutoff ? 255 : 0;
  }

  if (opts.paletteColors !== null) {
    quantizeWithBayer(outData, opts.paletteColors, opts.ditherStrength);
  }

  let opaquePixels = 0;
  for (let i = 0; i < total; i += 1) {
    if (d[i * 4 + 3] >= 128) opaquePixels += 1;
  }

  outCtx.putImageData(outData, 0, 0);

  const estimatedVxcKb =
    Math.round(((opaquePixels * 1.45 + total * 0.25 + 2048) / 1024) * 10) / 10;

  return {
    dataUrl: outCanvas.toDataURL('image/png'),
    width: outWidth,
    height: outHeight,
    opaquePixels,
    estimatedVxcKb: Math.max(2, estimatedVxcKb),
    srcWidth,
    srcHeight,
  };
}

export function estimateMeshBudget(
  resolution: number,
  representation: MeshRepresentationMode = 'sparse-voxel'
): MeshBudgetEstimate {
  const n = Math.max(24, Math.min(384, Math.round(resolution)));
  if (representation === 'surfel') {
    const estimatedSurfels = Math.max(1200, Math.min(180000, Math.round(n * n * 1.6)));
    const estimatedVramKb = Math.max(24, Math.round((estimatedSurfels * 24) / 1024));
    const estimatedVxcKb = Math.max(16, Math.round((estimatedSurfels * 10.5 + 8192) / 1024));
    if (n <= 96) {
      return {
        estimatedVoxels: estimatedSurfels,
        estimatedVramKb,
        estimatedVxcKb,
        tierLabel: 'Mobile · 120 FPS',
        tierColor: '#4ade80',
      };
    }
    if (n <= 192) {
      return {
        estimatedVoxels: estimatedSurfels,
        estimatedVramKb,
        estimatedVxcKb,
        tierLabel: 'Hero · 60-120 FPS',
        tierColor: '#38bdf8',
      };
    }
    if (n <= 256) {
      return {
        estimatedVoxels: estimatedSurfels,
        estimatedVramKb,
        estimatedVxcKb,
        tierLabel: 'High · Studio PBR',
        tierColor: '#fbbf24',
      };
    }
    return {
      estimatedVoxels: estimatedSurfels,
      estimatedVramKb,
      estimatedVxcKb,
      tierLabel: 'Ultra · Progressive LOD',
      tierColor: '#f87171',
    };
  }

  const estimatedVoxels = Math.max(100, Math.round(n * n * 3.8));
  const estimatedVramKb = Math.max(16, Math.round((estimatedVoxels * 8) / 1024));
  const estimatedVxcKb = Math.max(8, Math.round((estimatedVoxels * 1.05 + 12288) / 1024));

  if (n <= 64) {
    return {
      estimatedVoxels,
      estimatedVramKb,
      estimatedVxcKb,
      tierLabel: 'Light · Instant',
      tierColor: '#4ade80',
    };
  }
  if (n <= 128) {
    return {
      estimatedVoxels,
      estimatedVramKb,
      estimatedVxcKb,
      tierLabel: 'Balanced · 60 FPS',
      tierColor: '#38bdf8',
    };
  }
  if (n <= 256) {
    return {
      estimatedVoxels,
      estimatedVramKb,
      estimatedVxcKb,
      tierLabel: 'High · Hero Detail',
      tierColor: '#fbbf24',
    };
  }
  return {
    estimatedVoxels,
    estimatedVramKb,
    estimatedVxcKb,
    tierLabel: 'Ultra · Desktop GPU',
    tierColor: '#f87171',
  };
}
