import type { EasingName, Keyframe, Pose } from '../types.js';
import { REST_POSE } from '../types.js';

const TWO_PI = Math.PI * 2;

export function wrapAngle(rad: number): number {
  let a = (rad + Math.PI) % TWO_PI;
  if (a <= 0) a += TWO_PI;
  return a - Math.PI;
}

export function angleDiff(from: number, to: number): number {
  return wrapAngle(to - from);
}

export function lerpAngleShortest(from: number, to: number, t: number): number {
  return wrapAngle(from + angleDiff(from, to) * t);
}

export function applyEasing(name: EasingName | undefined, t: number): number {
  const u = Math.max(0, Math.min(1, t));
  switch (name) {
    case 'easeInOutSine':
      return -(Math.cos(Math.PI * u) - 1) / 2;
    case 'easeOutCubic':
      return 1 - Math.pow(1 - u, 3);
    case 'easeInOutCubic':
      return u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2;
    case 'easeOutBack': {
      const c1 = 1.70158;
      const c3 = c1 + 1;
      return 1 + c3 * Math.pow(u - 1, 3) + c1 * Math.pow(u - 1, 2);
    }
    case 'linear':
    default:
      return u;
  }
}

export function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

export function clonePose(p: Pose): Pose {
  return {
    dx: p.dx,
    dy: p.dy,
    tilt: p.tilt,
    scaleX: p.scaleX,
    scaleY: p.scaleY,
    stretchZ: p.stretchZ,
    yaw: p.yaw,
  };
}

export function fillPoseFromKeyframe(kf: Keyframe, fallback: Pose = REST_POSE): Pose {
  return {
    dx: kf.dx ?? fallback.dx,
    dy: kf.dy ?? fallback.dy,
    tilt: kf.tilt ?? fallback.tilt,
    scaleX: kf.scaleX ?? fallback.scaleX,
    scaleY: kf.scaleY ?? fallback.scaleY,
    stretchZ: kf.stretchZ ?? fallback.stretchZ,
    yaw: kf.yaw ?? fallback.yaw,
  };
}

export function blendPose(a: Pose, b: Pose, t: number): Pose {
  const u = Math.max(0, Math.min(1, t));
  return {
    dx: lerp(a.dx, b.dx, u),
    dy: lerp(a.dy, b.dy, u),
    tilt: lerp(a.tilt, b.tilt, u),
    scaleX: lerp(a.scaleX, b.scaleX, u),
    scaleY: lerp(a.scaleY, b.scaleY, u),
    stretchZ: lerp(a.stretchZ, b.stretchZ, u),
    yaw: lerpAngleShortest(a.yaw, b.yaw, u),
  };
}
