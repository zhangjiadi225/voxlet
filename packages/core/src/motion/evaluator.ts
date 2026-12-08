import type { EvaluatedFrame, MotionClip, Pose } from '../types.js';
import { REST_POSE } from '../types.js';
import { applyEasing, blendPose, fillPoseFromKeyframe, wrapAngle } from './math.js';

export interface EvaluateClipOptions {
  reduceMotion?: boolean;
  customYawOffset?: number;
  autoTurntable?: boolean;
  speedScale?: number;
  ampScale?: number;
  isCommandActive?: boolean;
}

export function evaluateClipAtNormalizedT(
  clip: MotionClip,
  rawT: number,
  ampScale = 1
): Pose {
  const t = Math.max(0, Math.min(1, rawT));
  const kfs = clip.keyframes;
  if (kfs.length === 0) return { ...REST_POSE };
  if (kfs.length === 1) return fillPoseFromKeyframe(kfs[0], REST_POSE);

  let prev = kfs[0];
  let next = kfs[kfs.length - 1];

  for (let i = 0; i < kfs.length - 1; i++) {
    if (t >= kfs[i].t && t <= kfs[i + 1].t) {
      prev = kfs[i];
      next = kfs[i + 1];
      break;
    }
  }
  if (t <= kfs[0].t) {
    prev = kfs[0];
    next = kfs[0];
  } else if (t >= kfs[kfs.length - 1].t) {
    prev = kfs[kfs.length - 1];
    next = kfs[kfs.length - 1];
  }

  const p0 = fillPoseFromKeyframe(prev, REST_POSE);
  const p1 = fillPoseFromKeyframe(next, REST_POSE);
  const span = next.t - prev.t;
  const localT = span > 1e-6 ? (t - prev.t) / span : 0;
  const eased = applyEasing(next.ease ?? prev.ease, localT);
  const pose = blendPose(p0, p1, eased);

  if (clip.spinYawTurns && clip.spinYawTurns !== 0) {
    pose.yaw = wrapAngle(pose.yaw + clip.spinYawTurns * Math.PI * 2 * t);
  }

  if (ampScale !== 1) {
    pose.dx *= ampScale;
    pose.dy *= ampScale;
    pose.tilt *= ampScale;
    pose.scaleX = 1 + (pose.scaleX - 1) * ampScale;
    pose.scaleY = 1 + (pose.scaleY - 1) * ampScale;
    pose.stretchZ = 1 + (pose.stretchZ - 1) * ampScale;
  }

  return pose;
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
  return Math.max(0, Math.min(1, elapsedMs / dur));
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

  if (reduceMotion) {
    const staticT = 0;
    const base = evaluateClipAtNormalizedT(clip, staticT, 1);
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
    pose = evaluateClipAtNormalizedT(clip, normT, ampScale);
    if (opts.autoTurntable && Math.abs(customYawOffset) < 0.001) {
      pose.yaw = wrapAngle(pose.yaw + (scaledElapsed / 1000) * 0.65);
    }
  }

  pose.yaw = wrapAngle(pose.yaw + customYawOffset);

  const jumpHeight = Math.max(0, Math.min(1, -pose.dy / 6));
  const needsContinuousFrame =
    !reduceMotion &&
    (clip.id !== 'idle' || (clip.effects?.length ?? 0) > 0 || Boolean(opts.autoTurntable));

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
  };
}
