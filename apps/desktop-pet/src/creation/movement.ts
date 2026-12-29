import { clamp, ease, flightAt, gaitTiming, strideAt, windup } from '../art/visitor/pace.ts';
import { length } from '../art/visitor/timing.ts';
import { courierAsset, courierClip, roomHeight } from './courier.ts';
import type { Creation, Position } from './schema.ts';

type Gait = { cycles: number; start: number; cycle: number; baked?: 'walk' | 'run'; correction: number };
type Leg = {
  from: Position;
  to: Position;
  clip: string;
  mode: 'walk' | 'run' | 'fly' | 'jump';
  duration: number;
  yaw: number;
  gait?: Gait;
  air?: { height: number; clipMs?: number };
};
export type Journey = {
  legs: Leg[];
  initialYaw: number;
  finalYaw: number;
  duration: number;
};

const radians = (angle = 0) => (angle * Math.PI) / 180;
const turn = (from: number, to: number, t: number) =>
  from + Math.atan2(Math.sin(to - from), Math.cos(to - from)) * ease(t);
const mix = (from: Position, to: Position, t: number) => from.map((n, k) => n + (to[k] - n) * t) as Position;
const maxTripMs = 5000;

// A waypoint belongs to the room, a step length to the rig. Manual use,
// door trips and autonomous visits all get the same immutable itinerary.
export function journey(
  art: Creation,
  path: Position[],
  startYaw?: number,
  endYaw?: number
): Journey | undefined {
  const { resident, locomotion: config } = art;
  const courier = resident.asset === courierAsset;
  const scale = resident.scale ?? 1;
  const height = roomHeight * scale;
  const facing = radians(resident.yaw_deg);
  const initialYaw = radians(startYaw ?? resident.yaw_deg),
    finalYaw = radians(endYaw ?? resident.yaw_deg);
  const resolve = (id: string) => (courier ? courierClip(id) : id);
  const flight = config?.flight;
  const flyAt =
    flight?.enabled === false ? Infinity : (config?.flyAt ?? (flight?.enabled ? 2.5 * height : Infinity));
  const runAt = config?.runAt ?? (courier ? 44 * scale : Infinity);
  const jumpAt = config?.jumpAt ?? (courier ? height / 8 : false);
  const legs: Leg[] = [];
  for (let i = 1; i < path.length; i++) {
    const from = path[i - 1],
      to = path[i];
    const x = to[0] - from[0],
      y = to[1] - from[1],
      z = to[2] - from[2];
    const horizontal = Math.hypot(x, y);
    const distance = Math.hypot(horizontal, z);
    if (!distance) continue;
    if (distance >= flyAt) {
      const clip = resolve(flight?.clip ?? resident.clips?.fly ?? 'fly');
      legs.push({
        from,
        to,
        mode: 'fly',
        clip,
        duration: flight?.durationMs ?? length.fly,
        yaw: facing,
        air: { height: flight?.height ?? 6 * scale, clipMs: courier ? length.fly : flight?.durationMs },
      });
      continue;
    }
    const mode = distance >= runAt ? 'run' : 'walk';
    const gait = config?.[mode];
    const preferred = gait?.clip ?? resident.clips?.[mode] ?? mode;
    const left = x < 0 && (!!gait?.leftClip || (courier && ['walk', 'run', 'glance'].includes(preferred)));
    const name = left && gait?.leftClip ? gait.leftClip : preferred;
    const clip = left && !gait?.leftClip ? name + '_left' : resolve(name);
    const baked =
      courier && ['walk', 'run', 'glance'].includes(name) ? (name === 'walk' ? 'walk' : 'run') : undefined;
    const timing = gaitTiming[baked ?? mode];
    const stride =
      (gait?.stride ?? (courier ? (timing.stride * roomHeight) / 1005 : timing.stride / 100)) * scale;

    // Approach high contacts on the floor. Leave the height change to the
    // airborne part of the jump, reserving roughly half a body length for it.
    let a = from,
      b = to,
      hop: Leg | undefined;
    if (jumpAt && Math.abs(z) >= jumpAt) {
      const up = z > 0;
      const fullStrides = Math.round((horizontal - height * 0.4) / stride) * stride;
      const reach = Math.min(horizontal, clamp(horizontal - fullStrides, height * 0.22, height * 0.65));
      const fraction = horizontal ? reach / horizontal : 1;
      const floor = mix(from, to, up ? 1 - fraction : fraction);
      floor[2] = up ? from[2] : to[2];
      hop = {
        from: up ? floor : from,
        to: up ? to : floor,
        mode: 'jump',
        clip: resolve(resident.clips?.jump ?? 'jump'),
        duration: length.jump,
        yaw: up ? finalYaw : initialYaw,
        air: { height: 0, clipMs: courier ? length.jump : undefined },
      };
      if (up) b = floor;
      else {
        a = floor;
        legs.push(hop);
      }
    }

    const ground = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    if (ground) {
      const start = gait?.startMs ?? (baked ? windup : 0);
      const cycle = gait?.cycleMs ?? timing.cycle;
      const units = ground / stride;
      // Minimize relative stride distortion. E.g. 1.45 strides fits two
      // slightly shorter cycles better than one very long cycle.
      const n = Math.max(1, Math.floor(units));
      // The player samples whole milliseconds. Extra cycles beyond one
      // per millisecond cannot be represented even at the route limit.
      const cycles = Math.min(maxTripMs, units - n > n / (2 * n + 1) ? n + 1 : n);
      const correction = clamp(1 - cycles / units, -0.4, 0.34);
      const finish = baked
        ? ((length[baked] - windup - timing.cycle * timing.cycles) * cycle) / timing.cycle
        : 0;
      // Old custom artwork without a gait may have only an idle clip.
      const duration = gait || baked ? start + cycle * cycles + finish : 540;
      const yaw = horizontal && (baked || gait?.leftClip) ? Math.atan2(left ? -y : y, left ? -x : x) : facing;
      const synced = gait?.syncFootsteps ?? !!(gait || baked);
      legs.push({
        from: a,
        to: b,
        clip,
        mode,
        duration,
        yaw,
        gait: synced ? { start, cycle, cycles, baked, correction } : undefined,
      });
    }
    if (hop && z > 0) legs.push(hop);
  }
  if (!legs.length) return;
  const total = legs.reduce((t, l) => t + l.duration, 0);
  // A local client waits 15 seconds for both sides of a door and loading.
  const duration = clamp(Math.round(total / (config?.speed ?? 1)), 1, maxTripMs);
  for (const leg of legs) leg.duration = duration * (leg.duration / total);
  return { legs, initialYaw, finalYaw, duration };
}

// Only repeat the constant-speed interior. The windup, brake and planted
// start/end poses of the one-shot courier clips run exactly once.
function sample(leg: Leg, t: number) {
  if (leg.air) {
    const time = leg.air.clipMs === undefined ? undefined : t * leg.air.clipMs;
    if (leg.mode === 'jump') {
      // In the courier track both boots leave at 350 ms and land at 1000.
      const p = ease((t * length.jump - 350) / 650);
      const up = leg.to[2] > leg.from[2];
      return { p, time, lift: 0, vertical: up ? 1 - (1 - p) ** 2 : p * p };
    }
    const flight = flightAt(t * length.fly);
    return { p: flight.progress, time, lift: leg.air.height * flight.lift };
  }
  if (!leg.gait) return { p: ease(t), time: undefined, lift: 0 };
  const { cycles, cycle, start, baked, correction } = leg.gait;
  if (!baked) {
    const ms = t * (start + cycle * cycles);
    return {
      p: clamp((ms - start) / (cycle * cycles)),
      time: ms < start ? ms : start + ((ms - start) % cycle),
      lift: 0,
    };
  }
  const native = gaitTiming[baked];
  const extra = (cycles - native.cycles) * native.cycle;
  const lead = (start * native.cycle) / cycle;
  const ms = t * (lead + length[baked] - windup + extra);
  const clock = ms < lead ? (ms * windup) / lead : windup + ms - lead;
  const seam = windup + native.ramp + (native.cycle - native.ramp) / 2;
  const time =
    clock < seam
      ? clock
      : extra > 0 && clock < seam + extra
        ? seam + ((clock - seam) % native.cycle)
        : clock - extra;
  // Keep the native velocity while a boot bears weight. The difference
  // between the room distance and whole strides belongs near foot exchange
  // (walk) or in the airborne interval (run). Bound it to prevent reversal.
  const { phase, progress } = strideAt(clock, baked === 'walk', cycles);
  const step = phase * 2;
  const contact = baked === 'walk' ? Math.round(step) : Math.floor(step);
  const transfer =
    baked === 'walk'
      ? contact + ease((step - contact + 0.25) / 0.5) - 0.5
      : contact + ease((step - contact - 0.55) / 0.45);
  const p = progress + (correction * (transfer - step)) / (2 * cycles);
  return { p, time, lift: 0 };
}

export function sampleJourney(trip: Journey, elapsed: number) {
  let i = 0;
  while (i < trip.legs.length - 1 && elapsed >= trip.legs[i].duration) elapsed -= trip.legs[i++].duration;
  const leg = trip.legs[i];
  const t = clamp(elapsed / leg.duration);
  const { p, time, lift, vertical } = sample(leg, t);
  const position = mix(leg.from, leg.to, p);
  if (vertical !== undefined) position[2] = leg.from[2] + (leg.to[2] - leg.from[2]) * vertical;
  position[2] += lift;
  const before = trip.legs[i - 1]?.yaw ?? trip.initialYaw;
  const after = i === trip.legs.length - 1 ? trip.finalYaw : leg.yaw;
  const baked = leg.gait?.baked;
  const entering = baked && time !== undefined ? time / windup : t / 0.16;
  const exiting = baked && time !== undefined ? 1 - (length[baked] - time) / 320 : (t - 0.84) / 0.16;
  const yaw = turn(turn(before, leg.yaw, entering), after, exiting);
  return { position, yaw, clip: leg.clip, time, mode: leg.mode, leg, elapsed };
}
