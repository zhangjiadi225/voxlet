import type { VoxletCamera } from '@voxlet/web';
import { clamp, ease } from '../art/visitor/pace.ts';
import { courierAsset, roomHeight } from './courier.ts';
import type { Creation, Location, Position } from './schema.ts';

export function defaultView(art: Creation, room?: Location) {
  const [x, y, z] = room?.spawn ?? [0, 0, 0];
  const height = roomHeight * (art.resident.scale ?? 1);
  return {
    id: 'front',
    name: '星桥',
    target: [x, y, z + height / 2] as Position,
    yaw_rad: 0,
    pitch_rad: room ? 0.16 : 0.054,
    ortho_height_voxels: room ? 60 : 32 * (art.resident.scale ?? 1),
  };
}

export function viewsFor(art: Creation, room?: Location) {
  if (room?.cameras?.length) return room.cameras;
  if (room && art.resident.asset === courierAsset) return [defaultView(art, room)];
  return [];
}

export function blendView(a: VoxletCamera, b: VoxletCamera, t: number): VoxletCamera {
  if (t >= 1) return b;
  const mix = (x: number, y: number) => x + (y - x) * t;
  const delta = b.yaw_rad - a.yaw_rad;
  return {
    target: a.target.map((v, i) => mix(v, b.target[i])) as Position,
    yaw_rad: a.yaw_rad + Math.atan2(Math.sin(delta), Math.cos(delta)) * t,
    pitch_rad: mix(a.pitch_rad, b.pitch_rad),
    ortho_height_voxels: mix(a.ortho_height_voxels, b.ortho_height_voxels),
  };
}

// The first authored camera is a complete 8:5 composition. Limit automatic
// pans in its own right/up axes, including when the room is rotated. At full
// height this keeps the original frame instead of exposing the edge of a set.
function insideView(base: VoxletCamera, target: Position, height: number): Position {
  const y = base.yaw_rad,
    p = base.pitch_rad;
  const right = [Math.cos(y), Math.sin(y), 0];
  const up = [-Math.sin(y) * Math.sin(p), Math.cos(y) * Math.sin(p), Math.cos(p)];
  const margin = Math.max(0, (base.ortho_height_voxels - height) / 2);
  const pan = (axis: number[], limit: number) =>
    clamp(
      axis.reduce((sum, v, i) => sum + v * (target[i] - base.target[i]), 0),
      -limit,
      limit
    );
  const dx = pan(right, (margin * 8) / 5),
    dy = pan(up, margin);
  return base.target.map((v, i) => v + right[i] * dx + up[i] * dy) as Position;
}

// A named interaction shot wins over tracking. Keep the authored establishing
// shot available at every size. Uncalibrated custom art keeps its own framing.
export function shot(
  art: Creation,
  room: Location,
  width: number,
  feet: Position,
  action?: string,
  camera?: string
) {
  const views = viewsFor(art, room);
  const base = views[0];
  const config = room.framing;
  const courier = art.resident.asset === courierAsset;
  if (!base) return;
  if (camera) return views.find((c) => c.id === camera) ?? base;
  if (config?.follow === false || (!courier && !config)) return base;
  const limit = config?.smallWidth ?? 480;
  const small = width > 0 ? ease((limit - width) / (limit * 0.32)) : 0;
  const sleep = action === 'sleep' || action === 'dream';
  const fly = action === 'fly' || action === 'hover';
  const scale = art.resident.scale ?? 1;
  const normal = base.ortho_height_voxels;
  const close = config?.smallHeight ?? (courier ? Math.min(44 * scale, normal) : normal);
  const height = Math.max(
    16,
    sleep
      ? (config?.sleepHeight ?? Math.min(close, 40 * scale))
      : fly
        ? (config?.flightHeight ?? normal)
        : normal + (close - normal) * small
  );
  const focus = config?.follow || sleep || fly ? 1 : small;
  const offset = courier ? (sleep ? 8 : roomHeight / 2) * scale : base.target[2] - (room.spawn?.[2] ?? 0);
  const center: Position = [feet[0], feet[1], feet[2] + offset];
  const target = base.target.map((v, i) => v + (center[i] - v) * focus) as Position;
  return {
    ...base,
    target: room.cameras?.length && !config?.follow ? insideView(base, target, height) : target,
    ortho_height_voxels: height,
  };
}

// Keep UI sizing and hit tests in CSS pixels. A small surfel view benefits
// from extra samples before the final downscale. Pixel cards stay native.
export function resolution(
  width: number,
  height: number,
  dpr: number,
  quality: NonNullable<Location['framing']>['quality']
) {
  if (!width || !height || !quality || quality === 'native') return;
  const physical = width * Math.min(2, dpr || 1);
  const high = quality === 'high';
  const w = Math.round(
    Math.max(physical, Math.min(high ? 1920 : 1440, Math.max(high ? 1440 : 1024, physical * (high ? 2 : 1.5))))
  );
  return [w, Math.round((w * height) / width)] as const;
}
