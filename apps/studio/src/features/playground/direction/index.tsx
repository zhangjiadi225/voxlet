import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import type { Exhibit } from '../../../registries/featured';
import { useI18n } from '../../../shared/i18n';
import { openShow } from './show';
import { IconButton, Transport } from '../controls';
import type { Player } from '../usePerformance';
import { featureScore, scores } from './score';
import { createEclipse } from './eclipse';

export { scores };

// The interactive version follows the actual sampled motion phase. It has no
// wall-clock animation of its own, so a held frame also freezes the trails.
export function EclipseLight({ player }: { player: Player }) {
  const progress = player.effects.progress;
  const { stage, camera } = player;
  const effect = useRef<ReturnType<typeof createEclipse> | undefined>(undefined);
  useLayoutEffect(() => {
    const engine = stage.current!;
    const meta = engine.getInspectionMeta();
    const view = meta?.cameraGoal ?? meta?.camera ?? camera.current!;
    let active: ReturnType<typeof createEclipse>;
    try { active = createEclipse(engine, camera.current!, 'interactive'); }
    catch (error) { player.setError(String(error)); return; }
    effect.current = active;
    return () => {
      active.dispose();
      effect.current = undefined;
      if (engine.getCanvasElement()) engine.sendPacket({ cmd: 'setCamera', ...view });
    };
  }, [stage, camera]);
  useLayoutEffect(() => {
    try { effect.current?.draw(progress * scores.particle.duration); }
    catch (error) { player.setError(String(error)); }
  }, [progress]);
  return null;
}

export function PerformanceTrack({ work, player, end }: {
  work: Exhibit; player: Player; end: (advance: boolean) => void;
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
    const canvas = engine.getCanvasElement()!;
    let show: ReturnType<typeof openShow> | undefined;
    let frame = 0;
    engine.setRenderLoopPaused(true);
    function run() {
      engine.loadVxcBytes(player.source!.bytes);
      const active = show = openShow(engine, work.id, work.spirit);
      setLoading(false);
      let last = 0, time = -1, width = 0, height = 0;
      const animate = (now: number) => {
        const delta = last ? Math.min(80, now - last) : 0;
        last = now;
        const resized = width !== canvas.width || height !== canvas.height;
        width = canvas.width;
        height = canvas.height;
        if (time >= 0 && (isPaused.current || document.hidden) && !resized) {
          frame = requestAnimationFrame(animate);
          return;
        }
        const dt = isPaused.current || document.hidden ? 0 : delta;
        const next = Math.min(score.duration, Math.max(time, 0) + dt / 1000);
        if (canvas.height && canvas.width) {
          try {
            const compose = active.sample(time, next, canvas.width, canvas.height);
            const step = (next - Math.max(0, time)) * 1000;
            if (compose) engine.stepObserved(step, compose);
            else engine.stepDeterministic(step);
          } catch (error) {
            player.setError(String(error));
            return;
          }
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
      show?.dispose();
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
