import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { X } from 'lucide-react';
import type { Exhibit } from '../../../registries/featured';
import { useI18n } from '../../../shared/i18n';
import { prepareStage } from '../stage';
import { IconButton, Transport } from '../controls';
import type { Player } from '../usePerformance';
import { featureScore, direct, scores } from './score';
import { beginLights, resizeLights } from './light';
import { createEclipse } from './eclipse';
import { actorPhase } from './eclipse/timing';

export { scores };

// The interactive version follows the actual sampled motion phase. It has no
// wall-clock animation of its own, so a held frame also freezes the trails.
export function EclipseLight({ player }: { player: Player }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const progress = player.effects.progress;
  const phase = useRef(progress);
  const { stage, camera } = player;
  const effect = useRef<ReturnType<typeof createEclipse> | undefined>(undefined);
  useLayoutEffect(() => {
    const engine = stage.current!;
    const meta = engine.getInspectionMeta();
    const view = meta?.cameraGoal ?? meta?.camera ?? camera.current!;
    const active = createEclipse(canvas.current!, engine, camera.current!);
    effect.current = active;
    const observer = new ResizeObserver(() => {
      if (resizeLights(canvas.current!)) active.draw(phase.current * scores.particle.duration);
    });
    observer.observe(canvas.current!);
    return () => {
      observer.disconnect();
      active.dispose();
      effect.current = undefined;
      if (engine.getCanvasElement()) engine.sendPacket({ cmd: 'setCamera', ...view });
    };
  }, [stage, camera]);
  useLayoutEffect(() => {
    phase.current = progress;
    resizeLights(canvas.current!);
    effect.current?.draw(progress * scores.particle.duration);
  }, [progress]);
  return <canvas className="pg-lights" aria-hidden="true" ref={canvas} />;
}

export function PerformanceTrack({ work, player, lights, end }: {
  work: Exhibit; player: Player;
  lights: RefObject<HTMLCanvasElement | null>; end: (advance: boolean) => void;
}) {
  const { tr } = useI18n();
  const [paused, setPaused] = useState(false);
  const [take, replay] = useState(0);
  const [loading, setLoading] = useState(true);
  const clock = useRef<HTMLProgressElement>(null);
  const isPaused = useRef(paused);
  isPaused.current = paused;
  const score = featureScore(work.id,work.spirit);

  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape') end(false);
      if (event.code === 'Space' && !(event.target instanceof HTMLButtonElement)) {
        event.preventDefault();
        setPaused(p => !p);
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [end]);

  useEffect(() => {
    const engine = player.stage.current!;
    const canvas = lights.current!;
    const c = work.id === 'particle' ? null : canvas.getContext('2d');
    let eclipse: ReturnType<typeof createEclipse> | undefined;
    let frame = 0;
    engine.setRenderLoopPaused(true);
    function run() {
      engine.loadVxcBytes(player.source!.bytes);
      const stage = { player: engine, spirit:work.spirit, ...prepareStage(engine, work.id) };
      engine.sendPacket({ cmd: 'setRenderStyle', transparent_bg: true, sprite_lighting: 0, dof_strength: 0, parallax_strength: 0 });
      if (work.id === 'particle') {
        engine.sendPacket({ cmd: 'seekActorTimeMs', actor_id: stage.actor, clip_id: 'lunar', time_ms: 0 });
        engine.sendPacket({ cmd: 'setAgentParam', actor_id: stage.actor, name: 'pulse', value: 1 });
        eclipse = createEclipse(canvas, engine, stage.camera);
      }
      setLoading(false);
      let last = 0, time = -1;
      const animate = (now: number) => {
        const delta = last ? Math.min(80, now - last) : 0;
        last = now;
        const resized = resizeLights(canvas);
        if (time >= 0 && (isPaused.current || document.hidden) && !resized) {
          frame = requestAnimationFrame(animate);
          return;
        }
        const dt = isPaused.current || document.hidden ? 0 : delta;
        const next = Math.min(score.duration, Math.max(time, 0) + dt / 1000);
        if (canvas.height && canvas.width) {
          try {
            if (eclipse) {
              if (actorPhase(time / score.duration) < 1) {
                engine.sendPacket({ cmd: 'setActorParticles', actor_id: stage.actor,
                  motion: 'eclipse', progress: actorPhase(next / score.duration) });
              }
              eclipse.draw(next);
            } else if (c) {
              beginLights(c);
              direct(work.id, stage, c, time, next);
              c.restore();
            }
          } catch (error) {
            player.setError(String(error));
            return;
          }
          engine.stepDeterministic(dt);
          time = next;
          if (clock.current) clock.current.value = time;
        }
        if (time >= score.duration) end(true);
        else frame = requestAnimationFrame(animate);
      };
      frame = requestAnimationFrame(animate);
    }
    try { run(); } catch (error) { player.setError(String(error)); }
    return () => {
      cancelAnimationFrame(frame);
      eclipse?.dispose();
      canvas.closest<HTMLElement>('.pg-work')?.style.removeProperty('--storm');
      const screen = engine.getCanvasElement();
      if (screen) screen.style.filter = '';
      engine.setRenderLoopPaused(false);
    };
  }, [take]);

  return <div className="pg-film">
    <strong>{tr(...score.name)}</strong>
    {loading ? <span>{tr('Loading', '加载中')}</span> :
      <Transport paused={paused} toggle={() => setPaused(!paused)}
        restart={() => { setPaused(false); replay(n => n + 1); }} />}
    <progress ref={clock} max={score.duration} aria-label={tr('Performance', '演出进度')} />
    <IconButton label={tr('Exit performance', '退出演出')} action={() => end(false)}><X /></IconButton>
  </div>;
}
