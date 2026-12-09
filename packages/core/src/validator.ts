import type {
  ActorRigSpec,
  CharacterSpec,
  ClipContinuityReport,
  GeometryReport,
  MotionClip,
  Pose,
  TransitionReport,
  ValidationProfile,
  VoxelModelSpec,
  VoxelSource,
  VoxelViews,
} from './types.js';
import { REST_POSE } from './types.js';
import { angleDiff } from './motion/math.js';
import { evaluateClipAtNormalizedT } from './motion/evaluator.js';
import { VoxletActorController } from './motion/controller.js';
import { carveVoxelStack, normalizeGridRows } from './voxelCarver.js';
import { resolveModelSource } from './voxelCompiler.js';

export interface AssetValidationReport {
  valid: boolean;
  profile: ValidationProfile;
  errors: string[];
  warnings: string[];
}

function computeIoU(expected: boolean[][], projected: boolean[][]): number {
  let inter = 0;
  let union = 0;
  for (let y = 0; y < 16; y++) {
    for (let x = 0; x < 16; x++) {
      const a = expected[y][x];
      const b = projected[y][x];
      if (a && b) inter++;
      if (a || b) union++;
    }
  }
  return union === 0 ? 1 : inter / union;
}

export function validateCharacterGeometry(views: VoxelViews): GeometryReport {
  const carved = carveVoxelStack(views);
  const { occupancy, voxelCount } = carved;
  const errors: string[] = [];
  const warnings: string[] = [];

  const frontG = normalizeGridRows(views.front).map((row) => row.map((c) => c !== '.'));
  const backG = normalizeGridRows(views.back).map((row) => row.map((c) => c !== '.'));
  const sideG = normalizeGridRows(views.side).map((row) => row.map((c) => c !== '.'));
  const topG = normalizeGridRows(views.top).map((row) => row.map((c) => c !== '.'));

  const projFront = Array.from({ length: 16 }, () => Array<boolean>(16).fill(false));
  const projBack = Array.from({ length: 16 }, () => Array<boolean>(16).fill(false));
  const projSide = Array.from({ length: 16 }, () => Array<boolean>(16).fill(false));
  const projTop = Array.from({ length: 16 }, () => Array<boolean>(16).fill(false));

  let minZ = 16;
  for (let z = 0; z < 16; z++) {
    const r = 15 - z;
    for (let y = 0; y < 16; y++) {
      for (let x = 0; x < 16; x++) {
        if (!occupancy[z][y][x]) continue;
        if (z < minZ) minZ = z;
        projFront[r][x] = true;
        projBack[r][15 - x] = true;
        projSide[r][y] = true;
        projTop[y][x] = true;
      }
    }
  }

  const viewIoU = {
    front: computeIoU(frontG, projFront),
    back: computeIoU(backG, projBack),
    side: computeIoU(sideG, projSide),
    top: computeIoU(topG, projTop),
  };
  const meanIoU = (viewIoU.front + viewIoU.back + viewIoU.side + viewIoU.top) / 4;

  if (voxelCount === 0) {
    errors.push('4-view intersection produced 0 voxels (views do not overlap).');
  }
  if (meanIoU < 0.85) {
    errors.push(`Mean back-projection IoU ${meanIoU.toFixed(3)} is below minimum 0.85.`);
  } else if (meanIoU < 0.90) {
    warnings.push(`Mean back-projection IoU ${meanIoU.toFixed(3)} is slightly low (< 0.90).`);
  }

  // Count 3D 6-connected components to catch stray floating voxels
  const visited = Array.from({ length: 16 }, () =>
    Array.from({ length: 16 }, () => Array<boolean>(16).fill(false))
  );
  const compSizes: number[] = [];
  const dirs = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
  ];

  for (let z = 0; z < 16; z++) {
    for (let y = 0; y < 16; y++) {
      for (let x = 0; x < 16; x++) {
        if (!occupancy[z][y][x] || visited[z][y][x]) continue;
        let count = 0;
        const queue: Array<[number, number, number]> = [[z, y, x]];
        visited[z][y][x] = true;
        while (queue.length > 0) {
          const [cz, cy, cx] = queue.pop()!;
          count++;
          for (const [dz, dy, dx] of dirs) {
            const nz = cz + dz;
            const ny = cy + dy;
            const nx = cx + dx;
            if (
              nz >= 0 &&
              nz < 16 &&
              ny >= 0 &&
              ny < 16 &&
              nx >= 0 &&
              nx < 16 &&
              occupancy[nz][ny][nx] &&
              !visited[nz][ny][nx]
            ) {
              visited[nz][ny][nx] = true;
              queue.push([nz, ny, nx]);
            }
          }
        }
        compSizes.push(count);
      }
    }
  }

  compSizes.sort((a, b) => b - a);
  const strayVoxelCount = compSizes.slice(1).reduce((acc, s) => acc + s, 0);
  if (strayVoxelCount > 0) {
    errors.push(`Found ${strayVoxelCount} disconnected stray voxel(s) across ${compSizes.length} components.`);
  }

  const grounded = minZ <= 2;
  if (!grounded && voxelCount > 0) {
    warnings.push(`Lowest voxel sits high at z=${minZ}; expected z <= 2 for crisp ground contact.`);
  }

  let frontPixels = 0;
  for (let y = 0; y < 16; y++) {
    for (let x = 0; x < 16; x++) {
      if (projFront[y][x]) frontPixels++;
    }
  }
  const occupancyRatio = frontPixels / 256;
  if (occupancyRatio < 0.22 || occupancyRatio > 0.88) {
    warnings.push(`Front silhouette occupancy ${(occupancyRatio * 100).toFixed(1)}% is outside ideal 22%-88% range.`);
  }

  // Face support check around eye rows y=5..8 (r=5..8 => z=7..10)
  let faceSolid = 0;
  for (let z = 7; z <= 10; z++) {
    for (let x = 5; x <= 10; x++) {
      for (let y = 0; y < 16; y++) {
        if (occupancy[z][y][x]) {
          faceSolid++;
          break;
        }
      }
    }
  }
  const faceSupportOk = faceSolid >= 8;
  if (!faceSupportOk && voxelCount > 0) {
    warnings.push('Eye anchor band (z=7..10, x=5..10) has sparse voxel backing for L2 expressions.');
  }

  return {
    valid: errors.length === 0,
    meanIoU,
    viewIoU,
    strayVoxelCount,
    totalVoxels: voxelCount,
    grounded,
    occupancyRatio,
    faceSupportOk,
    errors,
    warnings,
  };
}

function poseDelta(a: Pose, b: Pose) {
  return {
    dx: Math.abs(b.dx - a.dx),
    dy: Math.abs(b.dy - a.dy),
    tilt: Math.abs(b.tilt - a.tilt),
    scaleX: Math.abs(b.scaleX - a.scaleX),
    scaleY: Math.abs(b.scaleY - a.scaleY),
    stretchZ: Math.abs(b.stretchZ - a.stretchZ),
    yaw: Math.abs(angleDiff(a.yaw, b.yaw)),
  };
}

export function validateMotionClipContinuity(
  clip: MotionClip,
  profile: ValidationProfile = 'avatar-strict'
): ClipContinuityReport {
  const errors: string[] = [];
  const warnings: string[] = [];

  if (clip.keyframes.length === 0) {
    errors.push(`Clip "${clip.id}" must contain at least 1 keyframe.`);
    return {
      clipId: clip.id,
      valid: false,
      seamDelta: { dx: 0, dy: 0, tilt: 0, scaleX: 0, scaleY: 0, stretchZ: 0, yaw: 0 },
      errors,
      warnings,
    };
  }

  const sortedOk = clip.keyframes.every(
    (kf, idx) => idx === 0 || kf.t >= clip.keyframes[idx - 1].t
  );
  if (!sortedOk) {
    errors.push(`Clip "${clip.id}" keyframes must be sorted ascending by normalized t.`);
  }

  const pStart = evaluateClipAtNormalizedT(clip, 0, 1);
  const pEnd = evaluateClipAtNormalizedT(clip, 1, 1);

  if (profile === 'freeform') {
    if (clip.durationMs <= 0) {
      errors.push(`Clip "${clip.id}" durationMs must be > 0.`);
    }
    return {
      clipId: clip.id,
      valid: errors.length === 0,
      seamDelta: poseDelta(pStart, pEnd),
      errors,
      warnings,
    };
  }

  if (clip.mode === 'loop') {
    const delta = poseDelta(pStart, pEnd);
    if (
      delta.dx > 0.15 ||
      delta.dy > 0.15 ||
      delta.tilt > 0.03 ||
      delta.scaleX > 0.03 ||
      delta.scaleY > 0.03 ||
      delta.stretchZ > 0.03 ||
      delta.yaw > 0.05
    ) {
      errors.push(
        `Loop clip "${clip.id}" seam mismatch between t=0 and t=1: ` +
          `dy=${delta.dy.toFixed(3)}, dx=${delta.dx.toFixed(3)}, tilt=${delta.tilt.toFixed(3)}, ` +
          `scaleY=${delta.scaleY.toFixed(3)}, yaw=${delta.yaw.toFixed(3)} rad.`
      );
    }
    if (clip.spinYawTurns !== undefined && !Number.isInteger(clip.spinYawTurns)) {
      errors.push(
        `Loop clip "${clip.id}" spinYawTurns (${clip.spinYawTurns}) must be an integer so yaw closes at 0 mod 2π.`
      );
    }
    return {
      clipId: clip.id,
      valid: errors.length === 0,
      seamDelta: delta,
      errors,
      warnings,
    };
  }

  // One-shot, hold, or pingpong clip: check rest-pose return envelope & blend durations
  const deltaToRestStart = poseDelta(REST_POSE, pStart);
  const deltaToRestEnd = poseDelta(REST_POSE, pEnd);
  const maxEndDrift = Math.max(
    deltaToRestStart.dy,
    deltaToRestEnd.dy,
    deltaToRestStart.tilt * 10,
    deltaToRestEnd.tilt * 10
  );
  if (clip.blendInMs < 60) {
    warnings.push(`Clip "${clip.id}" blendInMs (${clip.blendInMs}ms) is tight; recommend >= 80ms.`);
  }
  if (clip.blendOutMs < 80) {
    warnings.push(`Clip "${clip.id}" blendOutMs (${clip.blendOutMs}ms) is tight; recommend >= 100ms.`);
  }
  if (clip.mode === 'once' && (deltaToRestEnd.dy > 0.6 || deltaToRestEnd.tilt > 0.12)) {
    errors.push(
      `One-shot clip "${clip.id}" final keyframe drifts far from REST_POSE (dy=${deltaToRestEnd.dy.toFixed(2)}, tilt=${deltaToRestEnd.tilt.toFixed(2)}).`
    );
  }
  if (maxEndDrift > 1.0 && clip.blendInMs < 100) {
    warnings.push(`Clip "${clip.id}" has noticeable rest offset; increase blendInMs >= 120ms.`);
  }

  return {
    clipId: clip.id,
    valid: errors.length === 0,
    seamDelta: deltaToRestEnd,
    errors,
    warnings,
  };
}

export function validateTransitionSmoothness(
  actor: CharacterSpec | ActorRigSpec,
  sequence: Array<{ type: 'state' | 'command'; id: string; holdMs: number }>,
  globalClips: Record<string, MotionClip> = {}
): TransitionReport {
  const controller = new VoxletActorController(actor, 'rest', globalClips, 0);
  const errors: string[] = [];
  let nowMs = 0;
  let prev = controller.sample({ nowMs }).pose;
  const maxDeltaPerFrame = { dy: 0, dx: 0, tilt: 0, scaleY: 0, yaw: 0 };

  const stepMs = 1000 / 60;
  for (const item of sequence) {
    if (item.type === 'state') controller.setState(item.id, nowMs);
    else controller.dispatch(item.id, nowMs);

    const steps = Math.ceil(item.holdMs / stepMs);
    for (let s = 0; s < steps; s++) {
      nowMs += stepMs;
      const cur = controller.sample({ nowMs }).pose;
      const dy = Math.abs(cur.dy - prev.dy);
      const dx = Math.abs(cur.dx - prev.dx);
      const tilt = Math.abs(cur.tilt - prev.tilt);
      const scaleY = Math.abs(cur.scaleY - prev.scaleY);
      const yaw = Math.abs(angleDiff(prev.yaw, cur.yaw));

      if (dy > maxDeltaPerFrame.dy) maxDeltaPerFrame.dy = dy;
      if (dx > maxDeltaPerFrame.dx) maxDeltaPerFrame.dx = dx;
      if (tilt > maxDeltaPerFrame.tilt) maxDeltaPerFrame.tilt = tilt;
      if (scaleY > maxDeltaPerFrame.scaleY) maxDeltaPerFrame.scaleY = scaleY;
      if (yaw > maxDeltaPerFrame.yaw) maxDeltaPerFrame.yaw = yaw;

      prev = cur;
    }
  }

  if (maxDeltaPerFrame.dy > 2.2) {
    errors.push(`Vertical velocity jump detected across transition: max dy/frame = ${maxDeltaPerFrame.dy.toFixed(3)}`);
  }
  if (maxDeltaPerFrame.yaw > 0.75) {
    errors.push(`Yaw snap detected across transition: max dYaw/frame = ${maxDeltaPerFrame.yaw.toFixed(3)} rad`);
  }
  if (maxDeltaPerFrame.scaleY > 0.18) {
    errors.push(`Squash/stretch snap detected: max dScaleY/frame = ${maxDeltaPerFrame.scaleY.toFixed(3)}`);
  }

  return {
    valid: errors.length === 0,
    maxDeltaPerFrame,
    errors,
  };
}

function validateSourceStructure(
  source: VoxelSource,
  label: string,
  profile: ValidationProfile,
  errors: string[],
  warnings: string[]
): void {
  if (source.kind === 'ortho-views') {
    if (
      source.views.front.length === 0 ||
      source.views.back.length === 0 ||
      source.views.side.length === 0 ||
      source.views.top.length === 0
    ) {
      errors.push(`${label}: ortho-views requires non-empty front, back, side, and top arrays.`);
      return;
    }
    if (profile === 'avatar-strict') {
      const geo = validateCharacterGeometry(source.views);
      errors.push(...geo.errors.map((e) => `${label}: ${e}`));
      warnings.push(...geo.warnings.map((w) => `${label}: ${w}`));
    }
    return;
  }

  const { width, depth, height } = source.dimensions;
  if (width <= 0 || depth <= 0 || height <= 0 || !Number.isFinite(width + depth + height)) {
    errors.push(`${label}: dimensions must be positive numbers (${width}x${depth}x${height}).`);
    return;
  }

  if (source.kind === 'indexed-slices') {
    if (source.slices.length === 0) {
      errors.push(`${label}: indexed-slices requires at least 1 slice.`);
    }
  } else {
    const expectedBytes = width * depth * height * 4;
    if (source.rgba.byteLength < expectedBytes) {
      errors.push(
        `${label}: rgba-slices byteLength ${source.rgba.byteLength} is smaller than expected ${expectedBytes}.`
      );
    }
  }
}

export function validateVoxelModel(
  model: VoxelModelSpec,
  profile: ValidationProfile = 'freeform'
): AssetValidationReport {
  const errors: string[] = [];
  const warnings: string[] = [];

  if (!model.id) {
    errors.push('VoxelModelSpec must define a non-empty id.');
  }
  const primary = resolveModelSource(model);
  if (!primary) {
    errors.push(`Model "${model.id || 'unnamed'}" must provide either source or at least one entry in frames.`);
  } else {
    if (model.source) {
      validateSourceStructure(model.source, `model(${model.id}).source`, profile, errors, warnings);
    }
    if (model.frames) {
      for (const [frameKey, src] of Object.entries(model.frames)) {
        validateSourceStructure(
          src,
          `model(${model.id}).frames[${frameKey}]`,
          profile,
          errors,
          warnings
        );
      }
    }
  }

  return {
    valid: errors.length === 0,
    profile,
    errors,
    warnings,
  };
}

export function validateActorRig(
  rig: ActorRigSpec,
  profile: ValidationProfile = 'freeform'
): AssetValidationReport {
  const errors: string[] = [];
  const warnings: string[] = [];

  if (!rig.id) {
    errors.push('ActorRigSpec must define a non-empty id.');
  }
  if (!rig.rootModel && (!rig.parts || rig.parts.length === 0)) {
    errors.push(`Rig "${rig.id || 'unnamed'}" must provide either rootModel or parts.`);
  }

  if (rig.rootModel) {
    const res = validateVoxelModel(rig.rootModel, profile);
    errors.push(...res.errors);
    warnings.push(...res.warnings);
  }

  if (rig.parts && rig.parts.length > 0) {
    const ids = new Set<string>();
    const parentOf = new Map<string, string | undefined>();
    for (const part of rig.parts) {
      if (ids.has(part.id)) {
        errors.push(`Rig "${rig.id}" has duplicate part id "${part.id}".`);
      }
      ids.add(part.id);
      parentOf.set(part.id, part.parentId);
      const res = validateVoxelModel(part.model, profile);
      errors.push(...res.errors);
      warnings.push(...res.warnings);
    }

    for (const part of rig.parts) {
      if (part.limb) {
        if (!Number.isFinite(part.limb.upperLength) || part.limb.upperLength <= 0) {
          errors.push(`Rig part "${part.id}" limb.upperLength must be > 0.`);
        }
        if (
          part.limb.lowerLength !== undefined &&
          (!Number.isFinite(part.limb.lowerLength) || part.limb.lowerLength < 0)
        ) {
          errors.push(`Rig part "${part.id}" limb.lowerLength must be >= 0.`);
        }
      }
      if (part.parentId && !ids.has(part.parentId)) {
        errors.push(`Rig part "${part.id}" references missing parentId "${part.parentId}".`);
      }
      // Cycle detection
      const seen = new Set<string>([part.id]);
      let cur = part.parentId;
      while (cur) {
        if (seen.has(cur)) {
          errors.push(`Rig "${rig.id}" contains a parent cycle involving part "${cur}".`);
          break;
        }
        seen.add(cur);
        cur = parentOf.get(cur);
      }
    }

    if (rig.clips) {
      const partById = new Map<string, typeof rig.parts[number]>(rig.parts.map((p) => [p.id, p]));
      for (const clip of Object.values(rig.clips)) {
        if (!clip.partTracks) continue;
        for (const [partId, track] of Object.entries(clip.partTracks)) {
          const targetPart = partById.get(partId);
          if (!targetPart) continue;
          for (const kf of track) {
            if (kf.frameId && !targetPart.model.frames?.[kf.frameId]) {
              errors.push(
                `Clip "${clip.id}" partTrack "${partId}" references missing frameId "${kf.frameId}".`
              );
            }
          }
        }
      }
    }
  }

  if (rig.clips) {
    for (const clip of Object.values(rig.clips)) {
      const rep = validateMotionClipContinuity(clip, profile);
      errors.push(...rep.errors);
      warnings.push(...rep.warnings);
    }
  }

  return {
    valid: errors.length === 0,
    profile,
    errors,
    warnings,
  };
}
