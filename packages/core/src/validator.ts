import type {
  CharacterSpec,
  ClipContinuityReport,
  GeometryReport,
  MotionClip,
  Pose,
  TransitionReport,
  VoxelViews,
} from './types.js';
import { REST_POSE } from './types.js';
import { angleDiff } from './motion/math.js';
import { evaluateClipAtNormalizedT } from './motion/evaluator.js';
import { VoxletActorController } from './motion/controller.js';
import { UNIVERSAL_CLIPS } from './motion/universalClips.js';
import { carveVoxelStack, normalizeGridRows } from './voxelCarver.js';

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

export function validateMotionClipContinuity(clip: MotionClip): ClipContinuityReport {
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

  // One-shot or pingpong clip: check rest-pose return envelope & blend durations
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
  character: CharacterSpec,
  sequence: Array<{ type: 'state' | 'command'; id: string; holdMs: number }>
): TransitionReport {
  const controller = new VoxletActorController(character, 'idle', UNIVERSAL_CLIPS, 0);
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
