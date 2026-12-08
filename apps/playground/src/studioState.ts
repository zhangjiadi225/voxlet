import {
  resolveModelSource,
  type ActorRigSpec,
  type MotionClip,
  type PartKeyframe,
  type RigPartSpec,
  type VoxelDimensions,
  type VoxelModelSpec,
  type VoxelSource,
} from '@voxlet/core';

export const STARTER_PALETTE: Record<string, string> = {
  a: '#f4f4f5',
  b: '#a1a1aa',
  c: '#3f3f46',
  d: '#18181b',
  e: '#ef4444',
  f: '#f59e0b',
  g: '#22c55e',
  h: '#38bdf8',
  i: '#818cf8',
  j: '#ec4899',
  k: '#14b8a6',
  l: '#ffffff',
};

const EXTRA_KEY_CANDIDATES =
  'mnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*+-=_';

export function nextPaletteKey(palette: Record<string, string>): string {
  for (const ch of EXTRA_KEY_CANDIDATES) {
    if (!palette[ch]) return ch;
  }
  return `k`;
}

export function createEmptySlices(width: number, depth: number, height: number): string[][] {
  const emptyRow = '.'.repeat(width);
  return Array.from({ length: height }, () => Array.from({ length: depth }, () => emptyRow));
}

export function createBlankIndexedSource(
  dimensions: VoxelDimensions = { width: 16, depth: 16, height: 16 },
  palette: Record<string, string> = { ...STARTER_PALETTE }
): Extract<VoxelSource, { kind: 'indexed-slices' }> {
  return {
    kind: 'indexed-slices',
    dimensions: { ...dimensions },
    slices: createEmptySlices(dimensions.width, dimensions.depth, dimensions.height),
    palette: { ...palette },
    emissiveKeys: [],
  };
}

export function createBlankPart(
  id: string,
  dims: VoxelDimensions = { width: 16, depth: 16, height: 16 },
  parentId?: string
): RigPartSpec {
  return {
    id,
    parentId,
    offset: { x: 0, y: 0, z: 0 },
    zBias: 0,
    model: {
      id: `${id}-model`,
      name: id,
      defaultFrameId: 'f0',
      frames: {
        f0: createBlankIndexedSource(dims),
      },
    },
  };
}

export function createBlankClip(id = 'clip_1', name = 'Motion 1'): MotionClip {
  return {
    id,
    name,
    mode: 'loop',
    durationMs: 1600,
    blendInMs: 120,
    blendOutMs: 120,
    keyframes: [
      {
        t: 0,
        ease: 'easeInOutSine',
        dx: 0,
        dy: 0,
        y: 0,
        z: 0,
        tilt: 0,
        scaleX: 1,
        scaleY: 1,
        stretchZ: 1,
        yaw: 0.34,
        opacity: 1,
        explode: 0,
      },
      {
        t: 1,
        ease: 'easeInOutSine',
        dx: 0,
        dy: 0,
        y: 0,
        z: 0,
        tilt: 0,
        scaleX: 1,
        scaleY: 1,
        stretchZ: 1,
        yaw: 0.34,
        opacity: 1,
        explode: 0,
      },
    ],
    partTracks: {},
  };
}

export function createBlankRig(dims: VoxelDimensions = { width: 16, depth: 16, height: 16 }): ActorRigSpec {
  return {
    id: 'untitled-asset',
    name: 'Untitled Voxel Asset',
    parts: [createBlankPart('body', dims)],
    clips: {
      clip_1: createBlankClip('clip_1', 'Motion 1'),
    },
  };
}

export function resizeIndexedSource(
  src: Extract<VoxelSource, { kind: 'indexed-slices' }>,
  nextDims: VoxelDimensions
): Extract<VoxelSource, { kind: 'indexed-slices' }> {
  const w = Math.max(1, Math.min(96, Math.round(nextDims.width)));
  const d = Math.max(1, Math.min(96, Math.round(nextDims.depth)));
  const h = Math.max(1, Math.min(96, Math.round(nextDims.height)));

  const oldW = src.dimensions.width;
  const oldD = src.dimensions.depth;
  const oldH = src.dimensions.height;
  const dx = Math.floor((w - oldW) / 2);
  const dy = Math.floor((d - oldD) / 2);

  const slices = createEmptySlices(w, d, h);
  for (let z = 0; z < Math.min(h, oldH); z++) {
    const oldSlice = src.slices[z] ?? [];
    for (let oy = 0; oy < oldD; oy++) {
      const ny = oy + dy;
      if (ny < 0 || ny >= d) continue;
      const rowChars = slices[z][ny].split('');
      const oldRow = oldSlice[oy] ?? '';
      for (let ox = 0; ox < oldW; ox++) {
        const nx = ox + dx;
        if (nx < 0 || nx >= w) continue;
        const ch = oldRow[ox] ?? '.';
        if (ch !== '.') rowChars[nx] = ch;
      }
      slices[z][ny] = rowChars.join('');
    }
  }

  return {
    ...src,
    dimensions: { width: w, depth: d, height: h },
    slices,
  };
}

export function cloneVoxelSource(src: VoxelSource): VoxelSource {
  if (src.kind === 'indexed-slices') {
    return {
      kind: 'indexed-slices',
      dimensions: { ...src.dimensions },
      slices: src.slices.map((layer) => [...layer]),
      palette: { ...src.palette },
      emissiveKeys: src.emissiveKeys ? [...src.emissiveKeys] : [],
    };
  }
  if (src.kind === 'rgba-slices') {
    return {
      kind: 'rgba-slices',
      dimensions: { ...src.dimensions },
      rgba: new Uint8Array(src.rgba),
    };
  }
  return {
    kind: 'ortho-views',
    views: {
      front: [...src.views.front],
      back: [...src.views.back],
      side: [...src.views.side],
      top: [...src.views.top],
    },
    palette: src.palette ? { ...src.palette } : undefined,
  };
}

export function getPartFrameSource(
  part: RigPartSpec,
  frameId?: string
): { frameId: string; source: VoxelSource | null } {
  const fId = frameId ?? part.model.defaultFrameId ?? Object.keys(part.model.frames ?? {})[0] ?? 'f0';
  return {
    frameId: fId,
    source: resolveModelSource(part.model, fId),
  };
}

export function countSourceVoxels(source: VoxelSource | null): number {
  if (!source) return 0;
  if (source.kind === 'indexed-slices') {
    let count = 0;
    for (const layer of source.slices) {
      for (const row of layer) {
        for (let i = 0; i < row.length; i++) {
          if (row[i] !== '.' && row[i] !== ' ') count++;
        }
      }
    }
    return count;
  }
  if (source.kind === 'rgba-slices') {
    let count = 0;
    for (let i = 3; i < source.rgba.byteLength; i += 4) {
      if (source.rgba[i] > 0) count++;
    }
    return count;
  }
  let count = 0;
  for (const row of source.views.front) {
    for (let i = 0; i < row.length; i++) {
      if (row[i] !== '.') count++;
    }
  }
  return count;
}

export function countRigVoxels(rig: ActorRigSpec): number {
  let total = 0;
  if (rig.rootModel) {
    total += countSourceVoxels(resolveModelSource(rig.rootModel));
  }
  for (const part of rig.parts ?? []) {
    total += countSourceVoxels(resolveModelSource(part.model));
  }
  return total;
}

export function getDescendantIds(parts: RigPartSpec[], rootId: string): Set<string> {
  const blocked = new Set<string>([rootId]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const p of parts) {
      if (p.parentId && blocked.has(p.parentId) && !blocked.has(p.id)) {
        blocked.add(p.id);
        changed = true;
      }
    }
  }
  return blocked;
}

export function createNeutralPartKeyframe(t: number): PartKeyframe {
  return {
    t,
    ease: 'easeInOutSine',
    x: 0,
    y: 0,
    z: 0,
    yaw: 0,
    tilt: 0,
    scaleX: 1,
    scaleY: 1,
    stretchZ: 1,
    opacity: 1,
    explode: 0,
  };
}

function uint8ToBase64(bytes: Uint8Array): string {
  let bin = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

function base64ToUint8(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

function encodeModelForJson(model: VoxelModelSpec): unknown {
  const serializeSource = (src?: VoxelSource) => {
    if (!src) return undefined;
    if (src.kind === 'rgba-slices') {
      return {
        kind: 'rgba-slices',
        dimensions: src.dimensions,
        rgbaBase64: uint8ToBase64(src.rgba),
      };
    }
    return src;
  };
  return {
    ...model,
    source: serializeSource(model.source),
    frames: model.frames
      ? Object.fromEntries(
          Object.entries(model.frames).map(([k, v]) => [k, serializeSource(v)])
        )
      : undefined,
  };
}

function decodeModelFromJson(raw: VoxelModelSpec): VoxelModelSpec {
  const parseSource = (src: unknown): VoxelSource | undefined => {
    if (!src || typeof src !== 'object') return undefined;
    const obj = src as Record<string, unknown>;
    if (obj.kind === 'rgba-slices' && typeof obj.rgbaBase64 === 'string') {
      return {
        kind: 'rgba-slices',
        dimensions: obj.dimensions as VoxelDimensions,
        rgba: base64ToUint8(obj.rgbaBase64),
      };
    }
    if (obj.kind === 'rgba-slices' && Array.isArray(obj.rgba)) {
      return {
        kind: 'rgba-slices',
        dimensions: obj.dimensions as VoxelDimensions,
        rgba: new Uint8Array(obj.rgba as number[]),
      };
    }
    return src as VoxelSource;
  };
  return {
    ...raw,
    source: parseSource(raw.source),
    frames: raw.frames
      ? Object.fromEntries(
          Object.entries(raw.frames)
            .map(([k, v]) => [k, parseSource(v)])
            .filter((entry): entry is [string, VoxelSource] => Boolean(entry[1]))
        )
      : undefined,
  };
}

export function serializeRigToJson(rig: ActorRigSpec): string {
  const payload = {
    ...rig,
    rootModel: rig.rootModel ? encodeModelForJson(rig.rootModel) : undefined,
    parts: rig.parts?.map((p) => ({
      ...p,
      model: encodeModelForJson(p.model),
    })),
  };
  return JSON.stringify(payload, null, 2);
}

export function parseRigFromJson(text: string): ActorRigSpec {
  const parsed = JSON.parse(text) as ActorRigSpec;
  if (!parsed || typeof parsed !== 'object' || !parsed.id) {
    throw new Error('JSON 缺少必需字段 id (ActorRigSpec)');
  }
  return {
    ...parsed,
    rootModel: parsed.rootModel ? decodeModelFromJson(parsed.rootModel) : undefined,
    parts: parsed.parts?.map((p) => ({
      ...p,
      model: decodeModelFromJson(p.model),
    })),
  };
}
