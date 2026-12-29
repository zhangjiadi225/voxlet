// The mesh and desktop share a measure. The canvas has transparent extra
// room around this square for wing tips and the end of the tail.
export const height = 1240;
export const overscan = 1.5;
export const clamp = (x: number, lower = 0, upper = 1) => Math.max(lower, Math.min(upper, x));
export function ease(x: number) {
  const p = clamp(x);
  return p * p * (3 - 2 * p);
}

// Integral of a smooth velocity ramp. The GLB samples leg IK at this same
// phase. Neither a dropped frame nor the window's pixel density advances a foot.
export function strideAt(ms: number, walk: boolean) {
  const cycle = walk ? 840 : 640;
  const stride = walk ? 520 : 900;
  const cycles = walk ? 2 : 3;
  const ramp = walk ? 400 : 320;
  const travel = cycle * cycles;
  const t = ms - 480;
  const remaining = travel + ramp - t;
  const rampDistance = (elapsed: number) => {
    const x = clamp(elapsed / ramp);
    return ramp * x ** 3 * (1 - x / 2);
  };
  const time =
    t < ramp ? rampDistance(t) : remaining < ramp ? travel - rampDistance(remaining) : t - ramp / 2;
  return {
    phase: time / cycle,
    speed: ease(t / ramp) * ease(remaining / ramp),
    progress: time / travel,
    distance: (stride * cycles) / height,
    remaining,
  };
}
