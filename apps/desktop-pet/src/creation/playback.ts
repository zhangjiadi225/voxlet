import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import type { VoxletCamera, VoxletHostPacket, VoxletStageHandle } from '@voxlet/web';
import type { World } from '../world/schema.ts';
import { present } from '../art/visitor/webkit.ts';
import { courierAsset } from './courier.ts';
import { blendView, resolution, shot, viewsFor } from './framing.ts';
import { sampleJourney, type Journey } from './movement.ts';
import { inUse, poseOf, roomOf } from './project.ts';
import { transform, travelClip } from './scene.ts';
import type { SavedAsset } from './schema.ts';

type Shot = 'auto' | 'manual' | number;
type Playback = {
  stage: RefObject<VoxletStageHandle | null>;
  bytes?: Uint8Array;
  world: World;
  library?: SavedAsset[];
  compact: boolean;
  reduced: boolean;
  packets: VoxletHostPacket[];
  trip?: Journey;
  action?: string;
};

// Keep the animation clock attached to the route, never to a ResizeObserver
// event, a camera switch, or time spent compiling the destination.
export function usePlayback({
  stage,
  bytes,
  world,
  library,
  compact,
  reduced,
  packets,
  trip,
  action,
}: Playback) {
  const surface = useRef<HTMLDivElement>(null);
  const [size, resize] = useState({ width: 0, height: 0, dpr: 1 });
  const [source, mount] = useState<Uint8Array>();
  const [ready, drawn] = useState<Uint8Array>();
  const [camera, select] = useState<Shot>('auto');
  const view = useRef<VoxletCamera | undefined>(undefined);
  const clock = useRef<{ trip?: Journey; start: number; leg?: Journey['legs'][number] } | undefined>(undefined);
  const art = world.creation!;
  const room = compact ? undefined : roomOf(world);
  const quality = room?.framing?.quality ?? (room && art.resident.asset === courierAsset ? 'auto' : undefined);
  const views = viewsFor(art, room);

  useLayoutEffect(() => {
    const el = surface.current;
    if (!el) return;
    const measure = () => {
      const width = el.clientWidth,
        height = el.clientHeight,
        dpr = devicePixelRatio;
      resize((old) =>
        old.width === width && old.height === height && old.dpr === dpr ? old : { width, height, dpr }
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    window.addEventListener('resize', measure);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
    };
  }, [bytes]);

  useEffect(() => {
    if (!bytes || source !== bytes || !stage.current) return;
    const player = stage.current;
    const use = trip ? undefined : inUse(world)?.use;
    const contact = poseOf(world);
    const blend = room?.framing?.blendMs ?? 320;
    const transition = art.locomotion?.transitionMs ?? 270;
    let framing = !!room && camera !== 'manual';
    let blendedMs = 0;
    let last = performance.now(),
      frames = 0,
      id = 0;
    const paint = (now: number) => {
      const dt = Math.min(60, Math.max(0, now - last));
      if (frames < 2 || dt >= 1000 / 45) {
        if (!clock.current || clock.current.trip !== trip)
          clock.current = { trip, start: now, leg: trip?.legs[0] };
        const step = trip && sampleJourney(trip, now - clock.current.start);
        const tick = reduced ? 0 : dt;
        if (step) {
          if (clock.current.leg !== step.leg) {
            player.sendPacket({
              cmd: 'playActorClip',
              actor_id: 'resident',
              clip_id: travelClip(art, library, step.clip),
            });
            clock.current.leg = step.leg;
          }
          player.sendPacket(transform(art, step.position, step.yaw));
          // Exact seeks clear a crossfade. Give the incoming pose time to
          // blend, then sample the same gait phase that placed the boots.
          if (step.time !== undefined && step.elapsed >= Math.min(transition, step.leg.duration * 0.16))
            player.sendPacket({
              cmd: 'seekActorTimeMs',
              actor_id: 'resident',
              clip_id: step.clip,
              time_ms: Math.max(0, Math.round(step.time - tick)),
            });
        }
        if (room && framing) {
          const goal =
            typeof camera === 'number'
              ? views[camera]
              : shot(
                  art,
                  room,
                  size.width,
                  step?.position ?? contact,
                  step?.mode ?? action ?? use?.sequence?.at(-1) ?? use?.residentAction,
                  use?.camera
                );
          if (!goal) framing = false;
          else {
            // Stop issuing camera commands at rest. After two blend periods
            // less than 0.04% of the original difference remains.
            blendedMs += dt;
            const next =
              view.current && !reduced && blend && (step || blendedMs < 2 * blend)
                ? blendView(view.current, goal, 1 - Math.exp((-4 * dt) / blend))
                : goal;
            if (!step && next === goal) framing = false;
            const { target, yaw_rad, pitch_rad, ortho_height_voxels } = next;
            player.sendPacket({ cmd: 'setCamera', target, yaw_rad, pitch_rad, ortho_height_voxels });
            view.current = next;
          }
        }
        present(() => player.stepDeterministic(tick));
        last = now;
        if (++frames === 2) drawn(bytes);
      }
      if (!reduced || frames < 2) id = requestAnimationFrame(paint);
    };
    id = requestAnimationFrame(paint);
    return () => cancelAnimationFrame(id);
  }, [bytes, source, stage, world, library, trip, action, camera, room, size, packets, reduced]);

  return {
    surface,
    ready,
    renderSize: resolution(size.width, size.height, size.dpr, quality),
    mounted: (data: Uint8Array) => {
      stage.current?.setRenderLoopPaused(true);
      view.current = undefined;
      clock.current = undefined;
      select('auto');
      mount(data);
    },
    manual: () => {
      if (camera !== 'manual') {
        view.current = undefined;
        select('manual');
      }
      // With animation disabled the loop is asleep. Present the user's
      // orbit or zoom after the canvas has processed this input.
      if (reduced) requestAnimationFrame(() => present(() => stage.current?.stepDeterministic(0)));
    },
    next: () =>
      select(camera === 'auto' ? 0 : camera === 'manual' || camera + 1 >= views.length ? 'auto' : camera + 1),
    label: camera === 'manual' ? '归位' : camera === 'auto' ? '自动' : views[camera]?.name,
    hasViews: !!views.length,
  };
}
