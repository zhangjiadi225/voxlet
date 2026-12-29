import type { VoxletAuthorRequest, VoxletHostPacket } from '@voxlet/web';
import type { Book, World } from '../world/schema.ts';
import type { Snapshot } from '../world/runtime.ts';
import { anchor, courierAsset, courierClip, courierActions, roomScale } from './courier.ts';
import { assetFor, roomOf, inUse, poseOf } from './project.ts';
import type { Creation, Location, SavedAsset } from './schema.ts';

export type SceneRequest = Extract<VoxletAuthorRequest, { op: 'scene' }>;

export function requestFor(art: Creation, library: SavedAsset[] | undefined, room?: Location): SceneRequest {
  const cast: SceneRequest['cast'] = {
    id: room?.id ?? 'portrait',
    assets: Object.create(null),
    actors: Object.create(null),
    cameras: room?.cameras,
    environment: room?.environment,
  };
  const sources: SceneRequest['sources'] = Object.create(null);
  function insert(id: string, entry: SceneRequest['cast']['actors'][string]) {
    const asset = assetFor(library, art, entry.asset);
    // The app owns the stable aliases and pins. WASM owns nested entity,
    // animation, equipment, environment and spatial validation.
    sources[asset.id] = asset.source as unknown as SceneRequest['sources'][string];
    cast.assets[asset.id] = { directory: asset.id, rep: asset.rep };
    const action = entry.action ?? (Object.hasOwn(asset.source.actions ?? {}, 'idle') ? 'idle' : '__rest');
    cast.actors[id] = { ...entry, action };
  }
  const { asset, action, yaw_deg, scale, equipment } = art.resident;
  if (asset === courierAsset) {
    // Reserve a valid actor slot for the native model. It never enters a save
    // or a visible frame. No external asset may shadow the selected slot.
    let id = 'starbridgeSlot';
    while (art.assets.some((a) => a.id === id)) id += '_';
    sources[id] = {
      schema_version: 5,
      entity_id: id,
      parts: { root: { role: 'body' } },
      representations: {
        slot: {
          kind: 'pixels',
          canvas: [1, 1],
          palette: { a: '#ffffff' },
          layers: [{ part: 'root', offset: [0, 0], frames: [['a']] }],
        },
      },
    } as unknown as SceneRequest['sources'][string];
    cast.assets[id] = { directory: id, rep: 'slot' };
    const k = roomScale(scale);
    cast.actors.resident = {
      asset: id,
      action: '__rest',
      scale: k,
      position: anchor(room?.spawn ?? [0, 0, 0], k, ((yaw_deg ?? 0) * Math.PI) / 180),
      yaw_deg,
    };
    if (!room?.cameras?.length) {
      const [x, y, z] = room?.spawn ?? [0, 0, 0];
      cast.cameras = [
        {
          id: 'front',
          name: '星桥',
          target: [x, y, z + 12 * (scale ?? 1)],
          yaw_rad: 0,
          pitch_rad: room ? 0.16 : 0.054,
          ortho_height_voxels: room ? 60 : 32 * (scale ?? 1),
        },
      ];
    }
  } else insert('resident', { asset, position: room?.spawn, action, yaw_deg, scale, equipment });
  for (const { id, name, use, destination, ...entry } of room?.objects ?? []) insert(id, entry);
  return { op: 'scene', cast, sources };
}

// A shared asset change also needs to compile in every other place that
// references it. A user can come back to those places after a restart.
export function affectedRooms(before: Book, after: Book) {
  const art = after.world.creation!;
  const changed = new Set(art.assets.filter((a) => a.revision === after.revision).map((a) => a.id));
  const all =
    changed.has(art.resident.asset) ||
    JSON.stringify(before.world.creation?.resident) !== JSON.stringify(art.resident);
  const previous = new Map(before.world.creation?.places.map((p) => [p.id, p]));
  return art.places.filter(
    (room) =>
      room.id !== after.world.here &&
      (all ||
        room.objects.some((o) => changed.has(o.asset)) ||
        JSON.stringify(previous.get(room.id)) !== JSON.stringify(room))
  );
}

export function performancePackets(
  w: World,
  library: SavedAsset[] | undefined,
  pose: string | undefined,
  motion: Snapshot['motion'],
  compact: boolean,
  performance?: Snapshot['performance'],
  weather?: Snapshot['atmosphere']['weather']
) {
  const art = w.creation!;
  const player = art.resident;
  const courier = player.asset === courierAsset;
  const source = courier ? undefined : assetFor(library, art, player.asset).source;
  const room = roomOf(w);
  const use = compact ? undefined : inUse(w)?.use;
  const path = compact ? undefined : motion?.walk.path3d;
  const mood = path ? 'walk' : (pose ?? 'idle');
  const mapped = player.clips && Object.hasOwn(player.clips, mood) ? player.clips[mood] : mood;
  const available = (s: string) =>
    courier ? courierActions.includes(s) : Object.hasOwn(source?.actions ?? {}, s);
  const idle = player.action ?? (available('idle') ? 'idle' : '__rest');
  const packets: VoxletHostPacket[] = [];
  if (courier)
    packets.push(
      { cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true },
      { cmd: 'setSecondaryMotion', enabled: false, breathing_amp: 0, sway_amp: 0 },
      {
        cmd: 'setTransitionConfig',
        p1x: 0.34,
        p1y: 0,
        p2x: 0.45,
        p2y: 1,
        duration_ms: 270,
        subframe_smooth: true,
        clip_morph: true,
        arc_strength: 0,
      }
    );
  if (room) {
    const initial = room.environment?.night_blend;
    const normal = typeof initial === 'number' ? initial : 0;
    packets.push({
      cmd: 'setNightBlend',
      value:
        weather === 'night'
          ? 1
          : weather === 'sunset'
            ? 0.55
            : weather === 'rain'
              ? 0.38
              : weather
                ? 0
                : normal,
    });
  }
  if (!compact && room) {
    const transform = {
      cmd: 'setActorTransform' as const,
      actor_id: 'resident',
      yaw: ((use?.yaw_deg ?? player.yaw_deg ?? 0) * Math.PI) / 180,
      scale: courier ? roomScale(player.scale) : (player.scale ?? 1),
    };
    const position = (p: Parameters<typeof anchor>[0]) =>
      courier ? anchor(p, transform.scale, transform.yaw) : p;
    if (path) packets.push({ ...transform, position: position(path[0]) });
    packets.push({
      ...transform,
      position: position(path?.[1] ?? poseOf(w)),
      duration_ms: path ? motion!.walk.duration : 0,
    });
    for (const o of room.objects) {
      if (!o.use?.objectAction) continue;
      const normal =
        o.action ??
        (Object.hasOwn(assetFor(library, art, o.asset).source.actions ?? {}, 'idle') ? 'idle' : '__rest');
      packets.push({
        cmd: 'playActorClip',
        actor_id: o.id,
        clip_id: w.using === o.id ? o.use.objectAction : normal,
      });
    }
  }
  const clip =
    (!path && !pose && use?.residentAction) ||
    (available(mapped) && (mood !== 'idle' || player.clips?.idle) ? mapped : idle);
  const movingLeft = path && path[0][0] > path[1][0] && clip === 'walk';
  const actorClip = courier ? (movingLeft ? 'walk_left' : courierClip(clip)) : clip;
  packets.push({ cmd: 'playActorClip', actor_id: 'resident', clip_id: actorClip });
  if (performance && (!compact || performance.actor === 'resident')) {
    const dragon = courier && ['visitor', 'resident'].includes(performance.actor);
    packets.push({
      cmd: 'playActorClip',
      actor_id: dragon ? 'resident' : performance.actor,
      clip_id: dragon ? courierClip(performance.action) : performance.action,
    });
  }
  return packets;
}
