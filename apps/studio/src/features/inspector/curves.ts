import type { VoxletTimingCurve } from '@voxlet/web';

export interface CubicBezierCurve {
  p1x: number;
  p1y: number;
  p2x: number;
  p2y: number;
}

function preset(label: string, labelZh: string, p1x: number, p1y: number, p2x: number, p2y: number) {
  return { label, labelZh, curve: { p1x, p1y, p2x, p2y } };
}

const motion = {
  linear: preset('Linear', '线性', 0, 0, 1, 1),
  ease_in: preset('Ease In', '缓入', 0.42, 0, 1, 1),
  ease_out: preset('Ease Out', '缓出', 0, 0, 0.58, 1),
  ease_in_out: preset('Ease In-Out', '缓入缓出', 0.42, 0, 0.58, 1),
};

export const MOTION_PRESETS = Object.values(motion);
export const CURVE_PRESETS = [
  preset('Apple Out', '苹果缓出', 0.22, 1, 0.36, 1),
  motion.linear,
  motion.ease_in_out,
  preset('Snappy', '轻快', 0.16, 1, 0.3, 1),
  preset('Spring', '回弹', 0.34, 1.42, 0.64, 1),
];

export function timingCurve(ease?: VoxletTimingCurve): CubicBezierCurve {
  if (!Array.isArray(ease)) return motion[ease ?? 'linear']?.curve ?? motion.linear.curve;
  const [p1x, p1y, p2x, p2y] = ease;
  return { p1x, p1y, p2x, p2y };
}
