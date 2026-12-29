import type { VoxletAuthorRequest, VoxletEntitySource } from '@voxlet/web-full/runtime';
import { Atlas } from './atlas';
import { runner } from './study/runner';
import { locomotion } from './study/tracks';
import { volume } from './study/volume';

// The film, editable scene, model viewer and fallback exposures share this rig.
export function dragon(image: HTMLImageElement): VoxletEntitySource {
  const art = new Atlas(image);
  const courier = volume(art, runner, 'street');
  // Share the base of each tail segment with its parent. The tip still
  // follows its own motion, without exposing a hinge in the painted scales.
  const rep = courier.representations.street;
  if (rep.kind === 'surface') {
    rep.nodes.tail_curve.binding = { kind: 'blend', start: [1.12, 0, 0], end: [-5.1, 0, 0] };
    rep.nodes.tail_tip.binding = { kind: 'blend', start: [1.32, 0, 0], end: [-4, 0, 0] };
  }
  courier.actions = locomotion();
  return courier;
}

export function motionScene(image: HTMLImageElement): Extract<VoxletAuthorRequest, { op: 'scene' }> {
  return {
    op: 'scene', sources: { courier: dragon(image) },
    cast: {
      id: 'courier_motion',
      assets: { courier: { directory: 'courier', rep: 'street' } },
      actors: { keeper: { asset: 'courier', action: 'rest' } },
      cameras: [{ id: 'motion', name: 'Motion', target: [0, 0, 29], yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 72 }],
    },
  };
}
