// The gait, the fallback sheet and the street all use the same milliseconds.
export const cycle = 640;
export const prep = 200, ramp = 570;
export const settleMs = 230;
// Lift and contact time for each of the two steps before the first stride.
export const probeSteps = [[100, 500], [570, 940]] as const;
export const duration = {
  rest: 2560, start: prep + ramp, run: cycle, stop: cycle + 280,
  land: 300 + settleMs, probe: 1000, glance: cycle,
};
export type Clip = keyof typeof duration;
