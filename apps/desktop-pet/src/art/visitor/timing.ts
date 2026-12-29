import type { Action } from './actions.ts';

// The last frame of the descent and first frame of the breathing loop meet here.
export const sleepDescent = 4650;

// Milliseconds for the intent envelope. Screen travel uses the real path
// length instead. Sleep may extend through the entire local night.
export const length: Record<Action, number> = {
  idle: 0,
  ribbon: 2430,
  cuddle: 3800,
  stretch: 2650,
  yawn: 2060,
  swing: 3430,
  tail: 2900,
  stars: 4100,
  daydream: 4200,
  chase: 2900,
  reach: 1490,
  shy: 2190,
  read: 6340,
  think: 5800,
  lantern: 3220,
  blow: 3720,
  sleep: 10800,
  wake: 2370,
  jump: 1460,
  spin: 5200,
  celebrate: 2450,
  rise: 1450,
  sit: 3960,
  perch: 4120,
  hover: 6200,
  walk: 2900,
  run: 3160,
  glance: 3160,
  fly: 6200,
  peek: 2900,
  return: 1700,
};
