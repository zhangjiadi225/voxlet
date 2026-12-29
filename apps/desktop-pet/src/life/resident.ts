import { hasCourier } from '../creation/courier.ts';
import { assetFor, roomOf } from '../creation/project.ts';
import { arrival, contents, route, type Walk } from '../world/space.ts';
import type { Book, Mood, World } from '../world/schema.ts';
import { isAction, type Action } from '../art/visitor/actions.ts';
import { length } from '../art/visitor/timing.ts';
import type { Memory } from './memory.ts';

type Step = { world: World; walk?: Walk; pose?: Mood; ms: number };
type Activity = { steps: Step[]; place?: string };
const poses: Partial<Record<Action, Mood>> = {
  read: 'read',
  think: 'think',
  sleep: 'sleep',
  cuddle: 'quiet',
  reach: 'talk',
  celebrate: 'happy',
};
const furniture: Partial<Record<World['items'][number]['kind'], Action>> = {
  books: 'read',
  chair: 'read',
  bed: 'sleep',
  bench: 'sit',
  table: 'think',
  pier: 'daydream',
  plant: 'reach',
  art: 'stars',
};
const hold = (a: Action) => (a === 'sleep' ? 14000 : a === 'read' ? 7500 : 4800);
const stride = (world: World, walk: Walk): Step => ({ world, walk, ms: walk.duration });

function sequenceDuration(sequence?: string[], actions?: Record<string, unknown>, courier = false) {
  let duration = 0;
  for (const id of sequence ?? []) {
    if (courier && isAction(id)) {
      duration += length[id];
      continue;
    }
    const clip = actions?.[id] as { beats_ms?: unknown } | undefined;
    const end = Array.isArray(clip?.beats_ms) ? clip.beats_ms.at(-1) : undefined;
    if (typeof end === 'number' && Number.isFinite(end)) duration += end;
  }
  return duration;
}

// Only existing rooms and reachable, reversible paths are eligible.
// The renderer borrows this itinerary, never the world's command writer.
export function residentOptions(book: Book, compact: boolean, memory: Memory) {
  const options = new Map<Action, Activity>();
  const w = book.world;
  const art = w.creation;
  const available =
    art && !hasCourier(w) ? assetFor(book.library, art, art.resident.asset).source.actions : undefined;
  const add = (a: Action, pose: Mood) => {
    const clip = art?.resident.clips?.[pose] ?? pose;
    if (hasCourier(w) || !art || Object.hasOwn(available ?? {}, clip))
      options.set(a, { steps: [{ world: w, pose, ms: hold(a) }] });
  };
  for (const [a, pose] of Object.entries(poses)) add(a as Action, pose);
  if (compact || w.using || (!w.home && !roomOf(w))) return options;
  const room = roomOf(w);
  const approach = (a: Action, id: string, ms = hold(a)) => {
    const seated = { ...w, using: id };
    const to = route(w, seated),
      back = route(seated, w);
    if (!to || !back) return;
    options.set(a, { steps: [stride(seated, to), { world: seated, ms }, stride(w, back)] });
  };
  for (const item of contents(w)) {
    const a = furniture[item.kind];
    if (a) approach(a, item.id);
  }
  for (const object of room?.objects ?? []) {
    const use = object.use;
    if (!use || use.activity === false) continue;
    const action = use.sequence?.at(-1) ?? use.residentAction;
    const cue = Object.entries(poses).find(([, mood]) => action === (art?.resident.clips?.[mood] ?? mood));
    const intent =
      use.activity ??
      (action && hasCourier(w) && isAction(action) ? action : cue && isAction(cue[0]) ? cue[0] : 'sit');
    const residentMs = sequenceDuration(use.sequence, available, hasCourier(w));
    const objectMs =
      use.objectSequence && art
        ? sequenceDuration(use.objectSequence, assetFor(book.library, art, object.asset).source.actions)
        : 0;
    // Both actors start on arrival. A short hold must not cut off the
    // longer sequence. Browser timers have a signed 32-bit millisecond range.
    approach(
      intent,
      object.id,
      Math.min(2147483647, Math.max(use.holdMs ?? hold(intent), residentMs, objectMs))
    );
  }
  if (art?.behavior?.excursions === false || options.has('walk')) return options;
  const adjacent = new Set<string>();
  if (room && art) {
    for (const door of room.objects) {
      const dest = art.places.find((p) => p.id === door.destination);
      if (dest?.objects.some((o) => o.destination === w.here)) adjacent.add(dest.id);
    }
  } else {
    for (const p of w.places) {
      if (p.parent === w.here) adjacent.add(p.id);
      if (p.id === w.here) adjacent.add(p.parent);
    }
  }
  const recent = memory.recent.flatMap((e) => (e.place ? [e.place] : []));
  const dest = [...adjacent].sort((a, b) => recent.indexOf(b) - recent.indexOf(a));
  const place = dest.find((id) => !recent.includes(id)) ?? dest[0];
  if (place) {
    const visit = { ...w, here: place, using: null };
    const out = route(w, visit),
      back = route(visit, w);
    if (out && back)
      options.set('walk', {
        place,
        steps: [
          stride(w, out),
          stride(visit, arrival(visit, w.here)),
          { world: visit, ms: 6500 },
          stride(visit, back),
          stride(w, arrival(w, place)),
        ],
      });
  }
  return options;
}
export type Stop = Step;
