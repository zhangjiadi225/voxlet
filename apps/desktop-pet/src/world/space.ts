import { itemUses, type Item, type World } from './schema.ts';

import { description, inUse, poseOf, roomOf } from '../creation/project.ts';
import { journey, type Journey } from '../creation/movement.ts';
import type { Position } from '../creation/schema.ts';

export const width = 256,
  height = 160;
export type Point = { x: number; y: number };
export const center = { x: 126, y: 124 };
export const doorway = { x: 222, y: 98 };
// Four rear and four front bays. A continuous aisle and the eastern passage
// to the door are outside every footprint, including the widest bed.
export const sites = [30, 74, 118, 162, 42, 86, 130, 174].map((x, i) => ({ x, y: i < 4 ? 104 : 150 }));
export function here(w: World) {
  return w.places.find((p) => p.id === w.here);
}
export function contents(w: World) {
  return w.items.filter((i) => i.place === w.here);
}
export function occupant(w: World) {
  return contents(w).find((i) => i.id === w.using);
}
export function contact(i?: Item): Point {
  if (!i) return center;
  const { x, y } = sites[i.slot];
  switch (i.kind) {
    case 'chair':
    case 'bench':
      return { x, y: y - 9 };
    case 'bed':
      return { x, y: y - 6 };
    case 'pier':
      return { x, y: y - 2 };
    default:
      return { x: x + 14, y: y + (i.slot < 4 ? 6 : -2) };
  }
}
export function pickSlot(w: World, requested?: number, ignore?: string) {
  const used = new Set(
    contents(w)
      .filter((i) => i.id !== ignore)
      .map((i) => i.slot)
  );
  if (requested !== undefined && used.has(requested)) throw Error('这个位置已放了东西，换一个位置吧。');
  const slot = requested ?? [1, 3, 0, 2, 4, 7, 5, 6].find((n) => !used.has(n));
  if (slot === undefined) throw Error('这里已经摆满了。先移走一件，给过道留点空间。');
  return slot;
}
export function observe(w: World) {
  if (w.creation) return description(w);
  return {
    phase: !w.resident ? 'resident' : !w.home ? 'house' : 'living',
    resident: w.resident,
    home: w.home,
    here: w.here,
    places: w.places,
    using: w.using,
    position: contact(occupant(w)),
    door: doorway,
    items: contents(w).map(({ motif, ...i }) => ({ ...i, usage: itemUses[i.kind], contact: contact(i) })),
    freeSlots: sites.flatMap((p, slot) => (contents(w).some((i) => i.slot === slot) ? [] : [{ slot, ...p }])),
  };
}
export type Walk = {
  points: Point[];
  travel: boolean;
  duration: number;
  arriving?: boolean;
  path3d?: [Position, Position];
  journey?: Journey;
};
function gatePosition(w: World, destination?: string, selectedId?: string) {
  const room = roomOf(w);
  return (
    room?.door ??
    (destination
      ? room?.objects.find((o) => o.destination === destination && (!selectedId || o.id === selectedId))
          ?.position
      : undefined)
  );
}
export function route(from: World, to: World, selectedId?: string): Walk | undefined {
  const travel = from.here !== to.here;
  if (to.creation) {
    if (!from.creation || !roomOf(from) || (!travel && from.using === to.using)) return;
    const start = poseOf(from),
      end = travel ? (gatePosition(from, to.here, selectedId) ?? start) : poseOf(to);
    const leaving = inUse(from)?.use;
    const entering = travel ? undefined : inUse(to)?.use;
    const path = [start, leaving?.approach, entering?.approach, end].filter((p): p is Position => !!p);
    const trip = journey(from.creation, path, leaving?.yaw_deg, entering?.yaw_deg);
    return { points: [], path3d: [start, end], travel, duration: trip?.duration ?? 0, journey: trip };
  }
  if (!travel && from.using === to.using) return;
  const start = contact(occupant(from)),
    end = travel ? doorway : contact(occupant(to));
  const points = [start, { x: start.x, y: center.y }, { x: end.x, y: center.y }, end].filter(
    (p, i, all) => !i || p.x !== all[i - 1].x || p.y !== all[i - 1].y
  );
  const distance = points.slice(1).reduce((d, p, i) => d + Math.hypot(p.x - points[i].x, p.y - points[i].y), 0);
  return { points, travel, duration: Math.round(distance * 9) + (travel ? 450 : 200) };
}

export function arrival(w?: World, from?: string): Walk {
  if (w?.creation) {
    const end = poseOf(w);
    const start = gatePosition(w, from) ?? end;
    const trip = journey(w.creation, [start, end]);
    return {
      points: [],
      path3d: [start, end],
      duration: trip?.duration ?? 0,
      journey: trip,
      travel: true,
      arriving: true,
    };
  }
  const points = [doorway, { x: doorway.x, y: center.y }, center];
  return {
    points,
    travel: true,
    arriving: true,
    duration: (center.y - doorway.y + doorway.x - center.x) * 9 + 200,
  };
}

export function stride(walk: Walk, elapsed: number) {
  let left = elapsed / 9;
  const { points } = walk;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1],
      b = points[i],
      dx = b.x - a.x,
      dy = b.y - a.y;
    const d = Math.hypot(dx, dy);
    if (left < d) return { x: a.x + (dx * left) / d, y: a.y + (dy * left) / d, left: dx < 0, moving: true };
    left -= d;
  }
  return { ...points[points.length - 1], left: false, moving: false };
}
