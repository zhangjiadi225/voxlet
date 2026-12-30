import { useEffect, useRef } from 'react';
import type { VoxletCamera, VoxletEffects } from '@voxlet/web';
import type { Player } from '../usePerformance';
import { effectsFor } from './light';
import { neon } from './port';
import { ember, lakeLight } from './metamorphosis';
import { foxLight } from './qingqiu';
import { trafficAt, rail, portScale } from '../../../registries/featured/nightport';
import { bridge, lift } from './bridge';

export function Ambience({ player, id }: { player: Player; id: string }) {
  const { stage, camera, channels } = player;
  const latest = useRef(player);
  latest.current = player;
  useEffect(() => {
    const engine = stage.current!;
    engine.setRenderLoopPaused(true);
    let frame = 0, height = 0, previous = 0, last = 0;
    let batch: VoxletEffects | undefined;
    function draw(now: number) {
      frame = requestAnimationFrame(draw);
      if (document.hidden) {
        last = 0;
        return;
      }
      const delta = last ? Math.min(50, Math.max(1, now - last)) : 0;
      last = now;
      const clock = engine.getPlaybackTelemetry();
      const screen = engine.getCanvasElement();
      if (!clock || !screen || !screen.width || !screen.height) return;
      const current = latest.current;
      const dt = clock.paused ? 0 : delta;
      const t = (clock.sceneTimeMs ?? clock.clipClockMs) / 1000;
      const rawView = engine.getInspectionMeta()?.camera ?? camera.current!;
      const view: VoxletCamera = { ...rawView, target: [...rawView.target] as VoxletCamera['target'] };
      if (current.follow !== undefined && !channels.current.has('view')) {
        const car = trafficAt(clock.clipClockMs / rail.duration, current.follow);
        if (car.scale < .3) current.stopFollow();
        else {
          view.target = [car.x * portScale, car.y * portScale, (car.z + 1) * portScale];
          engine.sendPacket({ cmd: 'setCamera', ...view });
        }
      }
      batch = effectsFor(batch, screen.width, screen.height, id);
      if (id === 'isometric') neon(batch, view, t, channels.current.get('rail')?.value ?? 0, channels.current.get('light')?.value ?? 1);
      if (id === 'qingqiu') {
        const hidden = (key: string) => channels.current.get(key)?.value ?? 0;
        if (current.book) lakeLight(batch, view, t, hidden);
        else {
          const lights = batch;
          engine.stepObserved(dt, pose => {
            const sampleTime = pose.timeMs / 1000;
            if (current.spirit.id === 'jiuwei') {
              foxLight(lights, pose, view, sampleTime, 1 - hidden('cub'), 1 - hidden('guardian'));
            } else {
              for (const age of ['cub', 'guardian'] as const) {
                ember(lights, pose, view, current.spirit, age, sampleTime, 1 - hidden(age));
              }
            }
            return lights;
          });
          return;
        }
      }
      if (id === 'anime') {
        const elapsed = clock.clipClockMs / 1000;
        const target = clock.clipId === 'fly' ? 72 * lift(elapsed) : 0;
        if (height !== target) {
          // Bring the courier back down smoothly even when an action interrupts flight.
          const limit = Math.max(0, t - previous) * 300;
          const z = clock.paused ? height : Math.max(target, height - limit);
          if (height !== z) {
            engine.sendPacket({ cmd: 'setActorTransform', actor_id: clock.actorId, yaw: 0, scale: 1, duration_ms: 0,
              position: [0, 0, z] });
            const deltaZ = z - height;
            view.target[2] += deltaZ * 1.14;
            view.ortho_height_voxels += deltaZ * 1.36;
            engine.sendPacket({ cmd: 'setCamera', ...view });
            height = z;
          }
        }
        previous = t;
        bridge(batch, view, t, 0, height, clock.clipId, elapsed);
      }
      try {
        engine.setViewEffects(batch);
        engine.stepDeterministic(dt);
      } catch (error) {
        current.setError(String(error));
        cancelAnimationFrame(frame);
      }
    }
    frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      engine.setViewEffects(null);
      engine.setRenderLoopPaused(false);
    };
  }, [stage, camera, id, channels]);
  return null;
}
