import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { eclipseField, eclipseFrame } from './field.ts';

// Both live scrubbing and directed playback send one absolute sample. Keep
// the original projected silhouette independent of subsequent camera motion.
export function createEclipse(engine: VoxletStageHandle, camera: VoxletCamera, mode: 'show' | 'interactive' = 'show') {
  const actor = engine.getInspectionMeta()?.actorId;
  // A manual seek invalidates the pose cache before the next presentation.
  // Capture the intact lunar pose at entry, even when the first action is
  // pause + scrub. The directed show already submits its opening frame.
  if (mode === 'interactive') engine.stepDeterministic(0);
  const opening = actor && mode === 'interactive' ? engine.getActorPose(actor) : undefined;
  const anchors = opening?.ok ? opening.samples : [];
  let seeded = anchors.length > 0;
  engine.sendEffectCommand({ op: 'lightField', field: eclipseField(camera, anchors) });
  return {
    draw(t: number) {
      if (actor && !seeded && t > 0) {
        const pose = engine.getActorPose(actor);
        if (pose.ok && pose.samples.length) {
          engine.sendEffectCommand({ op: 'lightField', field: eclipseField(camera, pose.samples) });
          seeded = true;
        }
      }
      const frame = eclipseFrame(t, camera, seeded, mode);
      engine.sendPacket({ cmd: 'setCamera', ...frame.camera });
      engine.sendEffectCommand({ op: 'grade', grade: frame.grade });
      engine.sendEffectCommand({ op: 'lightSample', sample: frame.sample });
    },
    dispose() {
      if (engine.getCanvasElement()) {
        engine.sendEffectCommand({ op: 'lightField', field: null });
        engine.sendEffectCommand({ op: 'grade', grade: null });
      }
    },
  };
}
