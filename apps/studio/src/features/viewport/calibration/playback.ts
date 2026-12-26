import type { VoxletStageHandle } from '@voxlet/web';
import type { Project, Take } from './project';
import { cameraOf } from './project';

export function captureTake(stage: VoxletStageHandle, actor: string): Take {
  const result = stage.captureTake(actor);
  if (!result.ok) throw Error('Cannot record the current pose (' + result.reason + ')');
  return result.take;
}

// A recorded camera and parameter set holds until the next event on this clip.
// A loop can revisit the same sample at a different underlying clock time.
export function takeAt(project: Project, clip: string, timeMs: number): Take {
  const latest = project.takes.filter(t => t.clip === clip && t.timeMs <= timeMs).at(-1);
  if (latest) {
    const sceneTime = latest.frameTimeMs ?? latest.timeMs;
    return { ...latest, timeMs, frameTimeMs: Math.round(sceneTime + (timeMs - latest.timeMs)) };
  }
  const view = project.views.find(v => v.viewId === project.viewId)!;
  return {
    clip, timeMs, camera: cameraOf(view), overrides: {}, variant: null,
    lodBias: 1, parallaxStrength: 0, secondaryMotion: false,
  };
}

export function renderTake(stage: VoxletStageHandle, project: Project, { calibrationViewId: _, ...take }: Take) {
  const result = stage.replayTake(project.source.entity_id, take);
  if (!result.ok) throw Error('Cannot replay the recorded input (' + result.reason + ')');
}
