import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { framing } from '../../playback/framing.ts';
import { featuredPresentation } from '../../registries/featured/presentation.ts';
import { adultCamera, cubCamera, foxTargets, qingqiuCamera } from '../../registries/featured/qingqiu.ts';

export { visitorCamera } from '../../registries/featured/presentation.ts';

export function prepareStage(engine: VoxletStageHandle, id: string) {
  const view = engine.getInspectionMeta()!;
  const presentation = featuredPresentation('featured-' + id);
  const camera = presentation?.camera ?? view.cameraGoal ?? view.camera!;
  if (presentation?.raw) {
    engine.sendPacket({ cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true });
    engine.sendPacket({ cmd: 'setSecondaryMotion', enabled: false, breathing_amp: 0, sway_amp: 0 });
    engine.sendPacket({ cmd: 'setCamera', ...camera });
  }
  if (id === 'anime') {
    engine.sendPacket({ cmd: 'setTransitionConfig', p1x: .34, p1y: 0, p2x: .45, p2y: 1, duration_ms: 250,
      subframe_smooth: true, clip_morph: true, arc_strength: 0 });
  }
  if (presentation?.night !== undefined) engine.sendPacket({ cmd: 'setNightBlend', value: presentation.night });
  return { camera, actor: id === 'qingqiu' || id === 'isometric' ? 'subject' : view.actorId, clips: view.clips };
}

export const foxViews = { cub: cubCamera, meeting: qingqiuCamera, guardian: adultCamera };
export type FoxView = keyof typeof foxViews;

export function foxAt(camera: VoxletCamera, x: number, y: number) {
  const { project } = framing(camera);
  for (const actor of ['cub', 'guardian'] as const) {
    for (const [origin, radius] of foxTargets[actor]) {
      const [u, v] = project(origin);
      if (Math.hypot(x - u, y - v) * camera.ortho_height_voxels <= radius) return actor;
    }
  }
}

// Ease out as a drag approaches either edge of the illustrated angle.
// Each new gesture starts at the actual camera, including during a fly-in.
export function turnFoxView(camera: VoxletCamera, dx: number, dy: number, group=false,city=false) {
  const tilt = (start: number, delta: number, low: number, high: number) => {
    const remaining = delta < 0 ? start - low : high - start;
    return remaining > 0 ? start + remaining * Math.tanh(delta / remaining) : start;
  };
  const limit=city?.264:group?.158:.31;
  return { ...camera, yaw_rad: tilt(camera.yaw_rad, dx * 1.6, -limit, limit),
    pitch_rad: tilt(camera.pitch_rad, dy * .46, city?.018:group?.089:.066, city?.25:group?.151:.202) };
}

export function viewBetween(a: VoxletCamera, b: VoxletCamera, t: number): VoxletCamera {
  const mix = (x: number, y: number) => x+(y-x)*t;
  const az = b.yaw_rad-a.yaw_rad;
  return { target:a.target.map((v,i)=>mix(v,b.target[i])) as VoxletCamera['target'],
    pitch_rad:mix(a.pitch_rad,b.pitch_rad), yaw_rad:a.yaw_rad+t*Math.atan2(Math.sin(az),Math.cos(az)),
    ortho_height_voxels:mix(a.ortho_height_voxels,b.ortho_height_voxels) };
}
