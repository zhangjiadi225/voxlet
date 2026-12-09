import type {
  ActorRigSpec,
  ClipEventSpec,
  EvaluatedFrame,
  EvaluatedPartFrame,
  MotionClip,
  PartKeyframe,
  Pose,
  RigPartSpec,
  Transform3D,
} from '../types.js';
import { REST_POSE, REST_TRANSFORM_3D } from '../types.js';
import {
  applyEasing,
  blendPose,
  blendTransform3D,
  composePartTransform,
  fillPoseFromKeyframe,
  fillTransform3DFromKeyframe,
  lerp,
  wrapAngle,
} from './math.js';
import { solveTwoBoneIK } from './ik.js';

export interface EvaluateClipOptions {
  reduceMotion?: boolean;
  customYawOffset?: number;
  autoTurntable?: boolean;
  speedScale?: number;
  ampScale?: number;
  isCommandActive?: boolean;
  rig?: ActorRigSpec;
  prevNormT?: number;
}

const PART_NEUTRAL_TRANSFORM: Transform3D = {
  x: 0,
  y: 0,
  z: 0,
  yaw: 0,
  tilt: 0,
  pitch: 0,
  roll: 0,
  twistYaw: 0,
  tx: 0,
  ty: 0,
  tz: 0,
  scaleX: 1,
  scaleY: 1,
  stretchZ: 1,
  opacity: 1,
};

function toNormalizedTime(rawT: number, durationMs: number, timeUnit?: 'normalized' | 'ms'): number {
  if (timeUnit === 'ms') {
    return Math.max(0, Math.min(1, rawT / Math.max(16, durationMs)));
  }
  return rawT;
}

function findBracketingPair<T extends { t: number }>(
  kfs: T[],
  t: number,
  durationMs: number,
  timeUnit?: 'normalized' | 'ms'
): { prev: T; next: T; t0: number; t1: number } {
  let prev = kfs[0];
  let next = kfs[kfs.length - 1];
  let t0 = toNormalizedTime(prev.t, durationMs, timeUnit);
  let t1 = toNormalizedTime(next.t, durationMs, timeUnit);

  for (let i = 0; i < kfs.length - 1; i++) {
    const aT = toNormalizedTime(kfs[i].t, durationMs, timeUnit);
    const bT = toNormalizedTime(kfs[i + 1].t, durationMs, timeUnit);
    if (t >= aT && t <= bT) {
      prev = kfs[i];
      next = kfs[i + 1];
      t0 = aT;
      t1 = bT;
      break;
    }
  }
  const firstT = toNormalizedTime(kfs[0].t, durationMs, timeUnit);
  const lastT = toNormalizedTime(kfs[kfs.length - 1].t, durationMs, timeUnit);
  if (t <= firstT) {
    prev = kfs[0];
    next = kfs[0];
    t0 = firstT;
    t1 = firstT;
  } else if (t >= lastT) {
    prev = kfs[kfs.length - 1];
    next = kfs[kfs.length - 1];
    t0 = lastT;
    t1 = lastT;
  }
  return { prev, next, t0, t1 };
}

interface RootSampleDetail {
  pose: Pose;
  y: number;
  z: number;
  opacity: number;
  explode: number;
  frameId?: string;
}

function evaluateRootDetail(clip: MotionClip, rawT: number, ampScale = 1): RootSampleDetail {
  const t = Math.max(0, Math.min(1, rawT));
  const kfs = clip.keyframes;
  if (kfs.length === 0) {
    return { pose: { ...REST_POSE }, y: 0, z: 0, opacity: 1, explode: 0 };
  }
  if (kfs.length === 1) {
    const k = kfs[0];
    const pose = fillPoseFromKeyframe(k, REST_POSE);
    return {
      pose,
      y: k.y ?? 0,
      z: k.z ?? -pose.dy,
      opacity: k.opacity ?? 1,
      explode: k.explode ?? 0,
      frameId: k.frameId,
    };
  }

  const { prev, next, t0, t1 } = findBracketingPair(kfs, t, clip.durationMs, clip.timeUnit);
  const p0 = fillPoseFromKeyframe(prev, REST_POSE);
  const p1 = fillPoseFromKeyframe(next, REST_POSE);
  const span = t1 - t0;
  const localT = span > 1e-6 ? (t - t0) / span : 0;
  const eased = applyEasing(next.ease ?? prev.ease, localT);
  const pose = blendPose(p0, p1, eased);

  if (clip.spinYawTurns && clip.spinYawTurns !== 0) {
    pose.yaw = wrapAngle(pose.yaw + clip.spinYawTurns * Math.PI * 2 * t);
  }

  const y = lerp(prev.y ?? 0, next.y ?? 0, eased) * ampScale;
  const z = lerp(prev.z ?? -p0.dy, next.z ?? -p1.dy, eased) * ampScale;
  const opacity = Math.max(0, Math.min(1, lerp(prev.opacity ?? 1, next.opacity ?? 1, eased)));
  const explode = Math.max(0, lerp(prev.explode ?? 0, next.explode ?? 0, eased));

  if (ampScale !== 1) {
    pose.dx *= ampScale;
    pose.dy *= ampScale;
    pose.tilt *= ampScale;
    pose.scaleX = 1 + (pose.scaleX - 1) * ampScale;
    pose.scaleY = 1 + (pose.scaleY - 1) * ampScale;
    pose.stretchZ = 1 + (pose.stretchZ - 1) * ampScale;
  }

  return {
    pose,
    y,
    z,
    opacity,
    explode,
    frameId: (localT >= 1 - 1e-6 ? next.frameId : prev.frameId) ?? prev.frameId ?? next.frameId,
  };
}

export function evaluateClipAtNormalizedT(
  clip: MotionClip,
  rawT: number,
  ampScale = 1
): Pose {
  return evaluateRootDetail(clip, rawT, ampScale).pose;
}

export function evaluatePartTrackAtT(
  keyframes: PartKeyframe[],
  rawT: number,
  clipDurationMs: number,
  timeUnit?: 'normalized' | 'ms',
  ampScale = 1
): { transform: Transform3D; frameId?: string; explode: number } {
  const t = Math.max(0, Math.min(1, rawT));
  if (keyframes.length === 0) {
    return { transform: { ...PART_NEUTRAL_TRANSFORM }, explode: 0 };
  }
  if (keyframes.length === 1) {
    const k = keyframes[0];
    return {
      transform: fillTransform3DFromKeyframe(k, PART_NEUTRAL_TRANSFORM),
      frameId: k.frameId,
      explode: k.explode ?? 0,
    };
  }

  const { prev, next, t0, t1 } = findBracketingPair(keyframes, t, clipDurationMs, timeUnit);
  const tr0 = fillTransform3DFromKeyframe(prev, PART_NEUTRAL_TRANSFORM);
  const tr1 = fillTransform3DFromKeyframe(next, PART_NEUTRAL_TRANSFORM);
  const span = t1 - t0;
  const localT = span > 1e-6 ? (t - t0) / span : 0;
  const eased = applyEasing(next.ease ?? prev.ease, localT);
  const transform = blendTransform3D(tr0, tr1, eased);

  if (ampScale !== 1) {
    transform.x *= ampScale;
    transform.y *= ampScale;
    transform.z *= ampScale;
    transform.tilt *= ampScale;
    transform.pitch = (transform.pitch ?? 0) * ampScale;
    transform.roll = (transform.roll ?? 0) * ampScale;
    transform.twistYaw = (transform.twistYaw ?? 0) * ampScale;
    transform.tx = (transform.tx ?? 0) * ampScale;
    transform.ty = (transform.ty ?? 0) * ampScale;
    transform.tz = (transform.tz ?? 0) * ampScale;
    transform.scaleX = 1 + (transform.scaleX - 1) * ampScale;
    transform.scaleY = 1 + (transform.scaleY - 1) * ampScale;
    transform.stretchZ = 1 + (transform.stretchZ - 1) * ampScale;
  }

  return {
    transform,
    frameId: (localT >= 1 - 1e-6 ? next.frameId : prev.frameId) ?? prev.frameId ?? next.frameId,
    explode: Math.max(0, lerp(prev.explode ?? 0, next.explode ?? 0, eased)),
  };
}

export function evaluateRigParts(
  rig: ActorRigSpec,
  clip: MotionClip,
  normT: number,
  rootTransform: Transform3D,
  rootExplode: number,
  ampScale = 1
): EvaluatedPartFrame[] {
  const parts = rig.parts;
  if (!parts || parts.length === 0) return [];

  const partMap = new Map<string, RigPartSpec>();
  parts.forEach((p) => partMap.set(p.id, p));

  const resolved = new Map<string, EvaluatedPartFrame>();
  const visiting = new Set<string>();

  const resolvePart = (part: RigPartSpec): EvaluatedPartFrame => {
    const cached = resolved.get(part.id);
    if (cached) return cached;

    if (visiting.has(part.id)) {
      // Cycle guard: attach directly to root
      const track = clip.partTracks?.[part.id] ?? [];
      const local = evaluatePartTrackAtT(track, normT, clip.durationMs, clip.timeUnit, ampScale);
      const world = composePartTransform(rootTransform, local.transform, part.offset);
      const res: EvaluatedPartFrame = {
        partId: part.id,
        model: part.model,
        frameId: local.frameId ?? part.model.defaultFrameId,
        worldTransform: world,
        explode: Math.max(rootExplode, local.explode),
        zBias: part.zBias ?? 0,
      };
      resolved.set(part.id, res);
      return res;
    }

    visiting.add(part.id);
    let parentWorld = rootTransform;
    if (part.parentId && partMap.has(part.parentId)) {
      parentWorld = resolvePart(partMap.get(part.parentId)!).worldTransform;
    }
    visiting.delete(part.id);

    const track = clip.partTracks?.[part.id] ?? [];
    const local = evaluatePartTrackAtT(track, normT, clip.durationMs, clip.timeUnit, ampScale);
    const worldTransform = composePartTransform(parentWorld, local.transform, part.offset);

    let limbJoints: EvaluatedPartFrame['limbJoints'];
    if (part.limb) {
      const root: [number, number, number] = [worldTransform.x, worldTransform.y, worldTransform.z];
      const lx = part.limb.restTarget.x + (local.transform.tx ?? 0);
      const ly = part.limb.restTarget.y + (local.transform.ty ?? 0);
      const lz = (part.limb.restTarget.z + (local.transform.tz ?? 0)) * worldTransform.stretchZ;
      const cosY = Math.cos(worldTransform.yaw);
      const sinY = Math.sin(worldTransform.yaw);
      const end: [number, number, number] = [
        root[0] + lx * cosY - ly * sinY,
        root[1] + lx * sinY + ly * cosY,
        root[2] + lz,
      ];
      let mid: [number, number, number] | undefined;
      if (part.limb.lowerLength && part.limb.lowerLength > 0) {
        const bh = part.limb.bendHint ?? { x: 0, y: 1, z: 0 };
        const worldHint: [number, number, number] = [
          bh.x * cosY - bh.y * sinY,
          bh.x * sinY + bh.y * cosY,
          bh.z,
        ];
        mid = solveTwoBoneIK(
          root,
          end,
          part.limb.upperLength * worldTransform.stretchZ,
          part.limb.lowerLength * worldTransform.stretchZ,
          worldHint
        );
      }
      limbJoints = {
        root,
        mid,
        end,
        samplesPerSegment: part.limb.samplesPerSegment,
        flatSlices: part.limb.flatSlices ?? true,
      };
    }

    const out: EvaluatedPartFrame = {
      partId: part.id,
      model: part.model,
      frameId: local.frameId ?? part.model.defaultFrameId,
      worldTransform,
      explode: Math.max(rootExplode, local.explode),
      zBias: part.zBias ?? 0,
      ...(limbJoints ? { limbJoints } : {}),
    };
    resolved.set(part.id, out);
    return out;
  };

  return parts.map((part) => resolvePart(part));
}

export function computeNormalizedClipProgress(clip: MotionClip, elapsedMs: number): number {
  const dur = Math.max(16, clip.durationMs);
  if (clip.mode === 'loop') {
    return (((elapsedMs % dur) + dur) % dur) / dur;
  }
  if (clip.mode === 'pingpong') {
    const cycle = (((elapsedMs % (dur * 2)) + dur * 2) % (dur * 2)) / dur;
    return cycle <= 1 ? cycle : 2 - cycle;
  }
  // Both 'once' and 'hold' clamp cleanly to [0, 1]
  return Math.max(0, Math.min(1, elapsedMs / dur));
}

function collectTriggeredEvents(
  clip: MotionClip,
  prevNormT: number | undefined,
  curNormT: number
): ClipEventSpec[] | undefined {
  if (!clip.events || clip.events.length === 0 || prevNormT === undefined) return undefined;
  const dur = Math.max(16, clip.durationMs);
  const out: ClipEventSpec[] = [];

  for (const ev of clip.events) {
    const evT = toNormalizedTime(ev.t, dur, clip.timeUnit);
    if (curNormT >= prevNormT) {
      if (evT > prevNormT && evT <= curNormT) out.push(ev);
    } else if (clip.mode === 'loop') {
      // Wrapped around loop seam
      if (evT > prevNormT || evT <= curNormT) out.push(ev);
    }
  }
  return out.length > 0 ? out : undefined;
}

export function evaluateClip(
  clip: MotionClip,
  elapsedMs: number,
  opts: EvaluateClipOptions = {}
): EvaluatedFrame {
  const reduceMotion = opts.reduceMotion ?? false;
  const customYawOffset = opts.customYawOffset ?? 0;
  const speedScale = opts.speedScale ?? 1;
  const ampScale = opts.ampScale ?? 1;
  const scaledElapsed = elapsedMs * speedScale;

  let pose: Pose;
  let normT: number;
  let rootDetail: RootSampleDetail;

  if (reduceMotion) {
    const staticT = 0;
    rootDetail = evaluateRootDetail(clip, staticT, 1);
    const base = rootDetail.pose;
    pose = {
      dx: clip.reduceMotionPose?.dx ?? base.dx,
      dy: clip.reduceMotionPose?.dy ?? base.dy,
      tilt: clip.reduceMotionPose?.tilt ?? base.tilt,
      scaleX: clip.reduceMotionPose?.scaleX ?? base.scaleX,
      scaleY: clip.reduceMotionPose?.scaleY ?? base.scaleY,
      stretchZ: clip.reduceMotionPose?.stretchZ ?? base.stretchZ,
      yaw: clip.reduceMotionPose?.yaw ?? base.yaw,
    };
    normT = 0;
  } else {
    normT = computeNormalizedClipProgress(clip, scaledElapsed);
    rootDetail = evaluateRootDetail(clip, normT, ampScale);
    pose = rootDetail.pose;
    if (opts.autoTurntable && Math.abs(customYawOffset) < 0.001) {
      pose.yaw = wrapAngle(pose.yaw + (scaledElapsed / 1000) * 0.65);
    }
  }

  pose.yaw = wrapAngle(pose.yaw + customYawOffset);

  const rootTransform: Transform3D = {
    x: pose.dx,
    y: rootDetail.y,
    z: rootDetail.z,
    yaw: pose.yaw,
    tilt: pose.tilt,
    pitch: 0,
    roll: 0,
    scaleX: 1,
    scaleY: 1,
    stretchZ: pose.stretchZ,
    opacity: rootDetail.opacity,
  };

  const parts =
    opts.rig && opts.rig.parts && opts.rig.parts.length > 0
      ? evaluateRigParts(opts.rig, clip, normT, rootTransform, rootDetail.explode, ampScale)
      : undefined;

  const triggeredEvents = !reduceMotion
    ? collectTriggeredEvents(clip, opts.prevNormT, normT)
    : undefined;

  const jumpHeight = Math.max(0, Math.min(1, -pose.dy / 6));
  const needsContinuousFrame =
    !reduceMotion &&
    (clip.id !== 'idle' ||
      (clip.effects?.length ?? 0) > 0 ||
      Boolean(opts.autoTurntable) ||
      Boolean(parts && parts.length > 0));

  return {
    pose,
    shadowScale: 1 - jumpHeight * 0.28,
    shadowOpacity: 1 - jumpHeight * 0.45,
    expression: clip.expression ?? 'neutral',
    prop: clip.prop ?? null,
    semanticColor: clip.semanticColor ?? 'primary',
    effects: clip.effects ?? [],
    clipId: clip.id,
    clipProgress: normT,
    elapsedMs: scaledElapsed,
    needsContinuousFrame,
    isBlending: false,
    isCommandActive: opts.isCommandActive ?? false,
    frameId: rootDetail.frameId ?? opts.rig?.rootModel?.defaultFrameId,
    explode: rootDetail.explode,
    opacity: rootDetail.opacity,
    parts,
    triggeredEvents,
  };
}

export { REST_TRANSFORM_3D };
