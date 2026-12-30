import type { VoxletEffects, VoxletStageHandle } from '@voxlet/web';
import { prepareStage } from '../stage.ts';
import { createEclipse } from './eclipse/index.ts';
import { actorPhase } from './eclipse/timing.ts';
import { effectsFor } from './light.ts';
import { evolutionTracks } from './metamorphosis.ts';
import { exhibitionGrade } from './grade.ts';
import { direct, featureScore } from './score.ts';

/** One score and event order for the interactive show and the command exporter.
 * The host presents after sample() so packets and particles share the same pose. */
export function openShow(engine: VoxletStageHandle, id: string, spirit?: string) {
  const stage = { player: engine, spirit, ...prepareStage(engine, id) };
  const { duration } = featureScore(id, spirit);
  engine.sendPacket({ cmd: 'setRenderStyle', transparent_bg: true, sprite_lighting: 0, dof_strength: 0, parallax_strength: 0 });
  let eclipse: ReturnType<typeof createEclipse> | undefined;
  let batch: VoxletEffects | undefined;
  if (id === 'particle') {
    engine.sendPacket({ cmd: 'seekActorTimeMs', actor_id: stage.actor, clip_id: 'lunar', time_ms: 0 });
    engine.sendPacket({ cmd: 'setAgentParam', actor_id: stage.actor, name: 'pulse', value: 1 });
    eclipse = createEclipse(engine, stage.camera);
  }
  const grade = exhibitionGrade(id, { showing: true });
  if (grade) engine.sendEffectCommand({ op: 'grade', grade });
  if (id === 'qingqiu') {
    engine.sendEffectCommand({op: 'play', id: 'evolution', startMs: 0, tracks: evolutionTracks(spirit)});
  }
  return {
    duration,
    sample(previous: number, now: number, width: number, height: number) {
      if (eclipse) {
        if (actorPhase(previous / duration) < 1) {
          engine.sendPacket({ cmd: 'setActorParticles', actor_id: stage.actor,
            motion: 'eclipse', progress: actorPhase(now / duration) });
        }
        eclipse.draw(now);
      } else {
        batch = effectsFor(batch, width, height, id);
        const compose = direct(id, stage, batch, previous, now);
        if (compose) return compose;
        engine.setViewEffects(batch);
      }
    },
    dispose() {
      eclipse?.dispose();
      engine.setViewEffects(null);
    },
  };
}
