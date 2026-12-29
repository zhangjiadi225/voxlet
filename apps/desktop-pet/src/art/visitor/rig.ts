// Production landmarks in the stand drawing. Both the entity compiler and
// the real-time solver use these dimensions (canvas pixels, positive Y down).
export const rig = {
  size: 1000,
  x: 530,
  hip: 674,
  ankle: 856,
  sole: 921,
  shoulder: 72,
  shoulderY: 537,
  arm: 83,
  forearm: 79,
  socket: 48,
  thigh: 96,
  shin: 96,
  headY: 373,
  neck: 493,
  tail: [-36, -32, -25, -15, -3, 10, 24, 38, 52, 63, 71],
};
export const sides = [-1, 1] as const;
export const rad = Math.PI / 180;
export const sideName = (s: number) => (s < 0 ? 'l' : 'r');
