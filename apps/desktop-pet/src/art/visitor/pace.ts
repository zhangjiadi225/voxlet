// The mesh and desktop share a measure. The canvas has transparent extra
// room around this square for wing tips and the end of the tail.
export const height = 1240;
export const overscan = 1.5;

// Both the warm-up frame and the live camera use the baked mesh's unit scale,
// one voxel of padding on either side and an origin offset by the tail.
const unit = 382 / 1005;
export const camera = {
  target: [0, -254.5 * unit, 506 * unit] as [number, number, number],
  yaw_rad: 0,
  pitch_rad: 0.054,
  ortho_height_voxels: height * overscan * unit,
};

export const clamp = (x: number, lower = 0, upper = 1) => Math.max(lower, Math.min(upper, x));
export function ease(x: number) {
  const p = clamp(x);
  return p * p * (3 - 2 * p);
}

// Wings unfold before takeoff. Finish in time for the landing pose.
export function flightAt(ms: number) {
  return { progress: ease((ms - 930) / 4270), lift: ease((ms - 930) / 630) * ease((5200 - ms) / 680) };
}

// Integral of a smooth velocity ramp. The GLB samples leg IK at this same
// phase. Neither a dropped frame nor the window's pixel density advances a foot.
export const gaitTiming = {
  walk: { cycle: 840, stride: 520, cycles: 2, ramp: 400 },
  run: { cycle: 640, stride: 900, cycles: 3, ramp: 320 },
};
export const windup = 480;
export function strideAt(ms: number, walk: boolean, repeats?: number) {
  const timing = walk ? gaitTiming.walk : gaitTiming.run;
  const { cycle, stride, ramp } = timing;
  const cycles = repeats ?? timing.cycles;
  const travel = cycle * cycles;
  const t = ms - windup;
  const remaining = travel + ramp - t;
  const rampDistance = (elapsed: number) => {
    const x = clamp(elapsed / ramp);
    return ramp * x ** 3 * (1 - x / 2);
  };
  const time = t < ramp ? rampDistance(t) : remaining < ramp ? travel - rampDistance(remaining) : t - ramp / 2;
  return {
    phase: time / cycle,
    speed: ease(t / ramp) * ease(remaining / ramp),
    progress: time / travel,
    distance: (stride * cycles) / height,
    remaining,
  };
}
