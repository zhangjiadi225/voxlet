import {
  mergeMotionIntoRig,
  parseMotionBundle,
  parseVoxletBundle,
  resolveModelSource,
  serializeMotionBundle,
  serializeVoxletBundle,
  type ActorRigSpec,
  type MotionClip,
  type PartKeyframe,
  type RigPartSpec,
  type VoxelDimensions,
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
    pitch: 0,
    roll: 0,
    twistYaw: 0,
    scaleX: 1,
    scaleY: 1,
    stretchZ: 1,
    opacity: 1,
    explode: 0,
  };
}

export function serializeRigToJson(rig: ActorRigSpec, defaultClipId?: string): string {
  return serializeVoxletBundle({
    schemaVersion: 1,
    kind: 'voxlet-asset',
    meta: {
      id: rig.id,
      name: rig.name ?? rig.id,
      version: '0.1.0',
    },
    rig,
    clips: rig.clips,
    defaultClipId,
  });
}

export function serializeClipToMotionJson(clip: MotionClip): string {
  return serializeMotionBundle({
    schemaVersion: 1,
    kind: 'voxlet-motion',
    meta: {
      id: clip.id,
      name: clip.name ?? clip.id,
      version: '0.1.0',
    },
    clip,
    expectedParts: clip.partTracks ? Object.keys(clip.partTracks) : undefined,
  });
}

export type ImportedPayload =
  | { kind: 'asset'; rig: ActorRigSpec; defaultClipId?: string }
  | { kind: 'motion'; clip: MotionClip };

export function parseStudioImportJson(text: string): ImportedPayload {
  const raw = JSON.parse(text) as Record<string, unknown>;
  if (raw && typeof raw === 'object') {
    if (
      raw.kind === 'voxlet-motion' ||
      (typeof raw.id === 'string' && Array.isArray(raw.keyframes))
    ) {
      const motion = parseMotionBundle(raw);
      return { kind: 'motion', clip: motion.clip };
    }
    const bundle = parseVoxletBundle(raw);
    return { kind: 'asset', rig: bundle.rig, defaultClipId: bundle.defaultClipId };
  }
  throw new Error('无效的 Voxlet JSON 格式');
}

export { mergeMotionIntoRig };
