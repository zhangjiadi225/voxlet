import type {
  EasingFunction,
  EasingSpec,
  Keyframe,
  PartKeyframe,
  Pose,
  Transform3D,
} from '../types.js';
import { REST_POSE, REST_TRANSFORM_3D } from '../types.js';

const TWO_PI = Math.PI * 2;

const customEasings = new Map<string, EasingFunction>();

export function registerEasing(name: string, fn: EasingFunction): void {
  customEasings.set(name, fn);
}

export function getRegisteredEasing(name: string): EasingFunction | undefined {
  return customEasings.get(name);
}

export function clearRegisteredEasings(): void {
  customEasings.clear();
}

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

function sampleCubic(a: number, b: number, c: number, t: number): number {
  return ((a * t + b) * t + c) * t;
}

function sampleCubicDerivative(a: number, b: number, c: number, t: number): number {
  return (3 * a * t + 2 * b) * t + c;
}

export function solveCubicBezier(
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  x: number
): number {
  const cx = 3 * x1;
  const bx = 3 * (x2 - x1) - cx;
  const ax = 1 - cx - bx;

  const cy = 3 * y1;
  const by = 3 * (y2 - y1) - cy;
  const ay = 1 - cy - by;

  let t = x;
  for (let i = 0; i < 6; i++) {
    const err = sampleCubic(ax, bx, cx, t) - x;
    if (Math.abs(err) < 1e-6) break;
    const d = sampleCubicDerivative(ax, bx, cx, t);
    if (Math.abs(d) < 1e-6) break;
    t -= err / d;
  }
  t = Math.max(0, Math.min(1, t));
  return sampleCubic(ay, by, cy, t);
}

export function applyEasing(spec: EasingSpec | undefined, t: number): number {
  const u = Math.max(0, Math.min(1, t));
  if (!spec) return u;

  if (typeof spec === 'object') {
    if (spec.type === 'cubic-bezier') {
      return solveCubicBezier(spec.x1, spec.y1, spec.x2, spec.y2, u);
    }
    if (spec.type === 'step') {
      const steps = Math.max(1, Math.floor(spec.steps));
      return Math.min(1, Math.floor(u * steps) / steps);
    }
    return u;
  }

  switch (spec) {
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
      return u;
    default: {
      const custom = customEasings.get(spec);
      return custom ? custom(u) : u;
    }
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
  const dy = kf.dy ?? (kf.z !== undefined ? -kf.z : fallback.dy);
  return {
    dx: kf.dx ?? fallback.dx,
    dy,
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

export function cloneTransform3D(tr: Transform3D): Transform3D {
  return { ...tr };
}

export function fillTransform3DFromKeyframe(
  kf: PartKeyframe,
  fallback: Transform3D = REST_TRANSFORM_3D
): Transform3D {
  return {
    x: kf.x ?? fallback.x,
    y: kf.y ?? fallback.y,
    z: kf.z ?? fallback.z,
    yaw: kf.yaw ?? fallback.yaw,
    tilt: kf.tilt ?? fallback.tilt,
    pitch: kf.pitch ?? fallback.pitch ?? 0,
    roll: kf.roll ?? fallback.roll ?? 0,
    twistYaw: kf.twistYaw ?? fallback.twistYaw ?? 0,
    tx: kf.tx ?? fallback.tx ?? 0,
    ty: kf.ty ?? fallback.ty ?? 0,
    tz: kf.tz ?? fallback.tz ?? 0,
    scaleX: kf.scaleX ?? fallback.scaleX,
    scaleY: kf.scaleY ?? fallback.scaleY,
    stretchZ: kf.stretchZ ?? fallback.stretchZ,
    opacity: kf.opacity ?? fallback.opacity,
  };
}

export function blendTransform3D(a: Transform3D, b: Transform3D, t: number): Transform3D {
  const u = Math.max(0, Math.min(1, t));
  return {
    x: lerp(a.x, b.x, u),
    y: lerp(a.y, b.y, u),
    z: lerp(a.z, b.z, u),
    yaw: lerpAngleShortest(a.yaw, b.yaw, u),
    tilt: lerp(a.tilt, b.tilt, u),
    pitch: lerp(a.pitch ?? 0, b.pitch ?? 0, u),
    roll: lerp(a.roll ?? 0, b.roll ?? 0, u),
    twistYaw: lerp(a.twistYaw ?? 0, b.twistYaw ?? 0, u),
    tx: lerp(a.tx ?? 0, b.tx ?? 0, u),
    ty: lerp(a.ty ?? 0, b.ty ?? 0, u),
    tz: lerp(a.tz ?? 0, b.tz ?? 0, u),
    scaleX: lerp(a.scaleX, b.scaleX, u),
    scaleY: lerp(a.scaleY, b.scaleY, u),
    stretchZ: lerp(a.stretchZ, b.stretchZ, u),
    opacity: lerp(a.opacity, b.opacity, u),
  };
}

export function composePartTransform(
  parent: Transform3D,
  local: Transform3D,
  offset: { x: number; y: number; z: number }
): Transform3D {
  const ox = (offset.x + local.x) * parent.scaleX;
  const oy = (offset.y + local.y) * parent.scaleY;
  const oz = (offset.z + local.z) * parent.stretchZ;

  const pRoll = parent.roll ?? 0;
  const pPitch = parent.pitch ?? 0;
  const cosR = Math.cos(pRoll);
  const sinR = Math.sin(pRoll);
  const x1 = ox * cosR + oz * sinR;
  const z1 = -ox * sinR + oz * cosR;

  const cosP = Math.cos(pPitch);
  const sinP = Math.sin(pPitch);
  const y2 = oy * cosP + z1 * sinP;
  const z2 = -oy * sinP + z1 * cosP;

  const cosY = Math.cos(parent.yaw);
  const sinY = Math.sin(parent.yaw);
  const rx = x1 * cosY - y2 * sinY;
  const ry = x1 * sinY + y2 * cosY;
  const rz = z2;

  return {
    x: parent.x + rx,
    y: parent.y + ry,
    z: parent.z + rz,
    yaw: wrapAngle(parent.yaw + local.yaw),
    tilt: parent.tilt + local.tilt,
    pitch: pPitch + (local.pitch ?? 0),
    roll: pRoll + (local.roll ?? 0),
    twistYaw: local.twistYaw ?? 0,
    tx: local.tx ?? 0,
    ty: local.ty ?? 0,
    tz: local.tz ?? 0,
    scaleX: parent.scaleX * local.scaleX,
    scaleY: parent.scaleY * local.scaleY,
    stretchZ: parent.stretchZ * local.stretchZ,
    opacity: Math.max(0, Math.min(1, parent.opacity * local.opacity)),
  };
}
