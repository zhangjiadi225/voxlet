import type {
  ActorRigSpec,
  MotionClip,
  PartKeyframe,
  VoxelDimensions,
  VoxelModelSpec,
  VoxelSource,
  VoxletBundle,
  VoxletMotionBundle,
} from './types.js';

const B64_CHARS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const B64_LOOKUP = new Int16Array(256).fill(-1);
for (let i = 0; i < B64_CHARS.length; i++) {
  B64_LOOKUP[B64_CHARS.charCodeAt(i)] = i;
}

export function encodeBase64(bytes: Uint8Array): string {
  let out = '';
  const len = bytes.length;
  for (let i = 0; i < len; i += 3) {
    const b0 = bytes[i];
    const has1 = i + 1 < len;
    const has2 = i + 2 < len;
    const b1 = has1 ? bytes[i + 1] : 0;
    const b2 = has2 ? bytes[i + 2] : 0;
    const triple = (b0 << 16) | (b1 << 8) | b2;

    out += B64_CHARS[(triple >>> 18) & 0x3f];
    out += B64_CHARS[(triple >>> 12) & 0x3f];
    out += has1 ? B64_CHARS[(triple >>> 6) & 0x3f] : '=';
    out += has2 ? B64_CHARS[triple & 0x3f] : '=';
  }
  return out;
}

export function decodeBase64(str: string): Uint8Array {
  const clean = str.replace(/[^A-Za-z0-9+/=]/g, '');
  if (clean.length === 0) return new Uint8Array(0);
  const pad = clean.endsWith('==') ? 2 : clean.endsWith('=') ? 1 : 0;
  const outLen = (clean.length * 3) / 4 - pad;
  const out = new Uint8Array(Math.max(0, Math.floor(outLen)));

  let outIdx = 0;
  for (let i = 0; i < clean.length; i += 4) {
    const c0 = B64_LOOKUP[clean.charCodeAt(i) & 0xff];
    const c1 = B64_LOOKUP[clean.charCodeAt(i + 1) & 0xff];
    const c2 = clean[i + 2] === '=' ? 0 : B64_LOOKUP[clean.charCodeAt(i + 2) & 0xff];
    const c3 = clean[i + 3] === '=' ? 0 : B64_LOOKUP[clean.charCodeAt(i + 3) & 0xff];
    if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) {
      throw new Error('Invalid base64 payload in voxel asset.');
    }
    const triple = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
    if (outIdx < out.length) out[outIdx++] = (triple >>> 16) & 0xff;
    if (clean[i + 2] !== '=' && outIdx < out.length) out[outIdx++] = (triple >>> 8) & 0xff;
    if (clean[i + 3] !== '=' && outIdx < out.length) out[outIdx++] = triple & 0xff;
  }
  return out;
}

function encodeSource(src: VoxelSource | undefined): unknown {
  if (!src) return undefined;
  if (src.kind === 'rgba-slices') {
    return {
      kind: 'rgba-slices',
      dimensions: src.dimensions,
      rgbaBase64: encodeBase64(src.rgba),
    };
  }
  return src;
}

function decodeSource(raw: unknown): VoxelSource | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const obj = raw as Record<string, unknown>;
  if (obj.kind === 'rgba-slices') {
    const dims = obj.dimensions as VoxelDimensions;
    if (obj.rgba instanceof Uint8Array) {
      return { kind: 'rgba-slices', dimensions: dims, rgba: obj.rgba };
    }
    if (typeof obj.rgbaBase64 === 'string') {
      return { kind: 'rgba-slices', dimensions: dims, rgba: decodeBase64(obj.rgbaBase64) };
    }
    if (Array.isArray(obj.rgba)) {
      return {
        kind: 'rgba-slices',
        dimensions: dims,
        rgba: new Uint8Array(obj.rgba as number[]),
      };
    }
  }
  return raw as VoxelSource;
}

function encodeModel(model: VoxelModelSpec): unknown {
  return {
    ...model,
    source: encodeSource(model.source),
    frames: model.frames
      ? Object.fromEntries(
          Object.entries(model.frames).map(([k, v]) => [k, encodeSource(v)])
        )
      : undefined,
  };
}

function decodeModel(raw: VoxelModelSpec): VoxelModelSpec {
  return {
    ...raw,
    source: decodeSource(raw.source),
    frames: raw.frames
      ? Object.fromEntries(
          Object.entries(raw.frames)
            .map(([k, v]) => [k, decodeSource(v)])
            .filter((entry): entry is [string, VoxelSource] => Boolean(entry[1]))
        )
      : undefined,
  };
}

function encodeRig(rig: ActorRigSpec): unknown {
  return {
    ...rig,
    rootModel: rig.rootModel ? encodeModel(rig.rootModel) : undefined,
    parts: rig.parts?.map((p) => ({
      ...p,
      model: encodeModel(p.model),
    })),
  };
}

function decodeRig(raw: ActorRigSpec): ActorRigSpec {
  return {
    ...raw,
    rootModel: raw.rootModel ? decodeModel(raw.rootModel) : undefined,
    parts: raw.parts?.map((p) => ({
      ...p,
      model: decodeModel(p.model),
    })),
  };
}

export function serializeVoxletBundle(bundle: VoxletBundle): string {
  const payload = {
    schemaVersion: 1,
    kind: 'voxlet-asset',
    meta: bundle.meta,
    rig: encodeRig(bundle.rig),
    clips: bundle.clips ?? bundle.rig.clips,
    defaultClipId: bundle.defaultClipId,
  };
  return JSON.stringify(payload, null, 2);
}

export function parseVoxletBundle(input: string | Record<string, unknown>): VoxletBundle {
  const parsed =
    typeof input === 'string' ? (JSON.parse(input) as Record<string, unknown>) : input;
  if (!parsed || typeof parsed !== 'object') {
    throw new Error('Invalid Voxlet bundle JSON.');
  }

  if (parsed.kind === 'voxlet-asset' && parsed.rig && typeof parsed.rig === 'object') {
    const rawRig = parsed.rig as ActorRigSpec;
    const rig = decodeRig(rawRig);
    const topClips =
      parsed.clips && typeof parsed.clips === 'object'
        ? (parsed.clips as Record<string, MotionClip>)
        : undefined;
    const mergedClips = { ...(rig.clips ?? {}), ...(topClips ?? {}) };
    if (Object.keys(mergedClips).length > 0) {
      rig.clips = mergedClips;
    }
    const meta = (parsed.meta as VoxletBundle['meta']) ?? {
      id: rig.id,
      name: rig.name ?? rig.id,
    };
    return {
      schemaVersion: 1,
      kind: 'voxlet-asset',
      meta,
      rig,
      clips: mergedClips,
      defaultClipId:
        typeof parsed.defaultClipId === 'string' ? parsed.defaultClipId : undefined,
    };
  }

  // Ergonomic fallback: accept raw ActorRigSpec JSON directly
  if (typeof parsed.id === 'string' && (parsed.parts || parsed.rootModel)) {
    const rig = decodeRig(parsed as unknown as ActorRigSpec);
    return {
      schemaVersion: 1,
      kind: 'voxlet-asset',
      meta: {
        id: rig.id,
        name: rig.name ?? rig.id,
      },
      rig,
      clips: rig.clips,
      defaultClipId: rig.clips ? Object.keys(rig.clips)[0] : undefined,
    };
  }

  throw new Error('Unrecognized Voxlet asset schema (expected kind="voxlet-asset" or ActorRigSpec).');
}

export function serializeMotionBundle(bundle: VoxletMotionBundle): string {
  return JSON.stringify(
    {
      schemaVersion: 1,
      kind: 'voxlet-motion',
      meta: bundle.meta,
      clip: bundle.clip,
      expectedParts: bundle.expectedParts,
    },
    null,
    2
  );
}

export function parseMotionBundle(input: string | Record<string, unknown>): VoxletMotionBundle {
  const parsed =
    typeof input === 'string' ? (JSON.parse(input) as Record<string, unknown>) : input;
  if (!parsed || typeof parsed !== 'object') {
    throw new Error('Invalid Voxlet motion JSON.');
  }

  if (parsed.kind === 'voxlet-motion' && parsed.clip && typeof parsed.clip === 'object') {
    const clip = parsed.clip as MotionClip;
    const meta = (parsed.meta as VoxletMotionBundle['meta']) ?? {
      id: clip.id,
      name: clip.name ?? clip.id,
    };
    return {
      schemaVersion: 1,
      kind: 'voxlet-motion',
      meta,
      clip,
      expectedParts: Array.isArray(parsed.expectedParts)
        ? (parsed.expectedParts as string[])
        : undefined,
    };
  }

  // Ergonomic fallback: accept raw MotionClip JSON directly
  if (typeof parsed.id === 'string' && Array.isArray(parsed.keyframes)) {
    const clip = parsed as unknown as MotionClip;
    return {
      schemaVersion: 1,
      kind: 'voxlet-motion',
      meta: {
        id: clip.id,
        name: clip.name ?? clip.id,
      },
      clip,
      expectedParts: clip.partTracks ? Object.keys(clip.partTracks) : undefined,
    };
  }

  throw new Error('Unrecognized Voxlet motion schema (expected kind="voxlet-motion" or MotionClip).');
}

export function mergeMotionIntoRig(
  rig: ActorRigSpec,
  clip: MotionClip,
  partAlias?: Record<string, string>
): ActorRigSpec {
  let remappedPartTracks: Record<string, PartKeyframe[]> | undefined = clip.partTracks
    ? { ...clip.partTracks }
    : undefined;

  if (clip.partTracks && partAlias) {
    remappedPartTracks = {};
    for (const [srcPartId, track] of Object.entries(clip.partTracks)) {
      const targetPartId = partAlias[srcPartId] ?? srcPartId;
      remappedPartTracks[targetPartId] = track;
    }
  }

  const nextClip: MotionClip = {
    ...clip,
    partTracks: remappedPartTracks,
  };

  return {
    ...rig,
    clips: {
      ...(rig.clips ?? {}),
      [nextClip.id]: nextClip,
    },
  };
}
