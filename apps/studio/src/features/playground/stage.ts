import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { framing } from '../../playback/framing';
import { sparkParams } from '../../playback/storyboard';
import { island, islandPoint, islandScale } from '../../registries/featured/island';
import { adultCamera, cubCamera, foxTargets, qingqiuCamera } from '../../registries/featured/qingqiu';

export const visitorCamera: VoxletCamera = {
  target: [0, -97, 213], yaw_rad: 0, pitch_rad: .055, ortho_height_voxels: 526,
};

export function prepareStage(engine: VoxletStageHandle, id: string) {
  const view = engine.getInspectionMeta()!;
  const camera = id === 'anime' ? visitorCamera : id === 'qingqiu' ? qingqiuCamera : view.cameraGoal ?? view.camera!;
  if (id === 'anime' || id === 'shanhai' || id === 'isometric' || id === 'qingqiu') {
    engine.sendPacket({ cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true });
    engine.sendPacket({ cmd: 'setSecondaryMotion', enabled: false, breathing_amp: 0, sway_amp: 0 });
    engine.sendPacket({ cmd: 'setCamera', ...camera });
  }
  if (id === 'anime') {
    engine.sendPacket({ cmd: 'setTransitionConfig', p1x: .34, p1y: 0, p2x: .45, p2y: 1, duration_ms: 250,
      subframe_smooth: true, clip_morph: true, arc_strength: 0 });
  }
  if (id === 'isometric') engine.sendPacket({ cmd: 'setNightBlend', value: .72 });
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

export function petAt(engine: VoxletStageHandle, x: number, y: number) {
  const camera = engine.getInspectionMeta()?.camera;
  if (!camera) return;
  const { project } = framing(camera);
  const hits = [];
  for (const pet of island) {
    const pose = engine.getActorPose(pet.id);
    if (!pose.ok) continue;
    const form = pose.resolvedParams?.find(p=>p.id===pet.id)?.value ?? 0;
    const heads = [pet.id+'_head'];
    if (pet.id==='kun' && form>.44) heads.push('kun_a_head','kun_a_anim','kun_a_mid');
    for(const node of heads) {
      const joint=pose.bones.find(b=>b.id===node);
      if (!joint) continue;
      const [u,v,depth]=project(joint.world);
      const size=camera.ortho_height_voxels/islandScale;
      const d=Math.hypot((x-u)*size, (y-v)*size+.49+form*.37);
      if (d<1.62+form*.61) hits.push({id:pet.id, score:d-depth*.73});
    }
  }
  return hits.sort((a,b) => a.score-b.score)[0]?.id;
}

export function awaken(engine: VoxletStageHandle, id: string, camera: VoxletCamera) {
  const pet = island.find(p => p.id === id);
  if (!pet) return;
  const [x,y,z] = pet.at;
  engine.sendPacket({ cmd: 'spawnParticleBurst', ...sparkParams(camera),
    origin: islandPoint(x,y-.3,z+.36), count: 162, speed: 6.1*islandScale, size: .064*islandScale, spread: 3.14, lifetime_sec: .86,
    gravity: -3.85*islandScale, drag: 1.84, emissive: .83, color_rgba: [255,251,185,255], end_color_rgba: [246,147,52,0] });
}

export function viewBetween(a: VoxletCamera, b: VoxletCamera, t: number): VoxletCamera {
  const mix = (x: number, y: number) => x+(y-x)*t;
  const az = b.yaw_rad-a.yaw_rad;
  return { target:a.target.map((v,i)=>mix(v,b.target[i])) as VoxletCamera['target'],
    pitch_rad:mix(a.pitch_rad,b.pitch_rad), yaw_rad:a.yaw_rad+t*Math.atan2(Math.sin(az),Math.cos(az)),
    ortho_height_voxels:mix(a.ortho_height_voxels,b.ortho_height_voxels) };
}
