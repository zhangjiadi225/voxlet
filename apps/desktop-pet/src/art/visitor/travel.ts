import type { Action } from './actions.ts';
import { length } from './timing.ts';
import { clamp, ease, strideAt } from './pace.ts';

export { clamp, ease };
export type Point = { x: number; y: number };
export type Space = { width: number; height: number; size: number };
export type Stop = Point & { clip: Action; ms: number };
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export const grounded = (action: Action) => action === 'run' || action === 'glance' || action === 'walk';

// Coordinates are logical pixels around the center of the current monitor.
// During peek only the drawing may cross the work area's right edge.
export function bounds({ width, height, size }: Space) {
  return {
    x: Math.max(0, width / 2 - size * 0.44),
    y: Math.max(0, height / 2 - size * 0.45),
    edge: width / 2 + size * 0.218,
  };
}

export function route(action: Action, start: Point, space: Space, random = Math.random) {
  const { size } = space,
    b = bounds(space);
  const path: Stop[] = [];
  let from = start;
  const add = (clip: Action, x: number, y: number, ms = length[clip]) => {
    const stop = { clip, x, y, ms };
    path.push(stop);
    from = stop;
  };
  if (Math.abs(from.x) > b.x || Math.abs(from.y) > b.y)
    add('rise', clamp(from.x, -b.x, b.x), clamp(from.y, -b.y, b.y), 680);

  const direction = from.x < -0.4 * b.x ? 1 : from.x > 0.4 * b.x ? -1 : random() < 0.5 ? -1 : 1;
  if (grounded(action)) {
    const distance = strideAt(0, action === 'walk').distance * size;
    const dir = Math.abs(from.x + direction * distance) > b.x ? -Math.sign(from.x) || direction : direction;
    add(action, clamp(from.x + dir * distance, -b.x, b.x), from.y);
  } else if (action === 'return') {
    add('fly', 0, 0);
  } else if (action === 'fly') {
    const x = (random() * 2 - 1) * b.x,
      y = (random() * 2 - 1) * b.y;
    add('fly', Math.hypot(x - from.x, y - from.y) < size * 0.73 ? direction * b.x * 0.83 : x, y);
  } else if (action === 'hover') {
    add('hover', from.x, from.y);
  } else if (action === 'peek') {
    const distance = strideAt(0, false).distance * size;
    const runway = clamp(b.edge - distance, -b.x, b.x);
    if (Math.abs(from.x - runway) > size * 0.12) add('fly', runway, clamp(from.y, -b.y, b.y));
    add('run', b.edge, from.y);
    add('peek', b.edge, from.y, 1720 + random() * 1100);
    add('run', runway, from.y);
  }
  return path;
}

export function advance(start: Point, stop: Stop, ms: number, space: Space) {
  const t = clamp(ms / stop.ms);
  const fly = stop.clip === 'fly' || stop.clip === 'hover';
  // The wings open first. Complete travel before the feet take weight.
  const p = grounded(stop.clip)
    ? strideAt(ms, stop.clip === 'walk').progress
    : fly
      ? ease((ms - 930) / 4270)
      : ease(t);
  const x = lerp(start.x, stop.x, p);
  let y = lerp(start.y, stop.y, p);
  if (fly) {
    const lift = ease((ms - 930) / 630) * ease((5200 - ms) / 680);
    y -= Math.min(Math.max(0, y + bounds(space).y), space.size * 0.29) * lift;
  }
  return { x, y };
}
