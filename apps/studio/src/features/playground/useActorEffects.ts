import { useEffect, useRef, useState, type RefObject } from 'react';
import type { VoxletParticleMotion, VoxletStageHandle } from '@voxlet/web';
import { PARTICLE_MOTIONS } from '../../registries/particleMotions';
import { actorPhase } from './direction/eclipse/timing';

export type Effect = VoxletParticleMotion;

export function useActorEffects(stage: RefObject<VoxletStageHandle | null>, actor: RefObject<string>,
  ready: boolean, setPaused: (value: boolean) => void, butterfly: boolean) {
  const [effect, setEffect] = useState<Effect>();
  const [progress, setProgress] = useState(0);
  const manual = useRef<number | undefined>(undefined);
  const now = () => stage.current?.getPlaybackTelemetry()?.sceneTimeMs ?? 0;

  function sampleMotion(motion: VoxletParticleMotion, progress: number) {
    stage.current?.sendPacket({ cmd: 'setActorParticles', actor_id: actor.current, motion,
      progress: butterfly && motion === 'eclipse' ? actorPhase(progress) : progress });
  }

  function stop() {
    if (effect) {
      stage.current?.sendPacket({ cmd: 'setActorParticles', actor_id: actor.current, motion: effect, progress: 0 });
    }
    manual.current = undefined;
    setEffect(undefined);
  }

  function play(id: Effect) {
    const engine = stage.current;
    if (!engine) return;
    stop();
    if (butterfly && id === 'eclipse') {
      manual.current = now();
      sampleMotion(id, 0);
    } else {
      engine.sendPacket({ cmd: 'playActorParticles', actor_id: actor.current, motion: id, duration_ms: PARTICLE_MOTIONS[id].ms });
    }
    setPaused(false);
    setProgress(0);
    setEffect(id);
  }

  function hold(value: number) {
    if (!effect) return;
    sampleMotion(effect, value);
    setProgress(value);
    setPaused(true);
    manual.current = now() - value * PARTICLE_MOTIONS[effect].ms;
  }

  // Cues, held frames and automatic playback all follow the scene clock.
  // Pausing the scene to browse the collection freezes them together.
  useEffect(() => {
    if (!ready || !effect) return;
    const timer = window.setInterval(() => {
      const engine = stage.current;
      const sample = engine?.getPlaybackTelemetry();
      if (!engine || !sample || sample.paused) return;
      const time = sample.sceneTimeMs ?? 0;
      if (manual.current !== undefined) {
        const value = Math.min(1, Math.max(0, (time - manual.current) / PARTICLE_MOTIONS[effect].ms));
        sampleMotion(effect, value);
        setProgress(value);
        if (value === 1) {
          manual.current = undefined;
          setEffect(undefined);
        }
      } else if (sample.actorParticles) {
        setProgress(sample.actorParticles.progress);
      } else setEffect(undefined);
    }, 1000 / (butterfly && effect === 'eclipse' ? 60 : 30));
    return () => clearInterval(timer);
  }, [ready, effect, butterfly]);

  return { effect, progress, play, hold, stop };
}
