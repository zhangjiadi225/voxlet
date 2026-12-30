import type { VoxletEntitySource } from '@voxlet/web-full/runtime';
import { entities, localArtwork, original } from '../story/assets';
import { Atlas } from './atlas';
import { runner } from './study/runner';
import { locomotion } from './study/tracks';
import { volume } from './study/volume';

// The film, editable scene, model viewer and fallback exposures share this rig.
export async function dragon(): Promise<VoxletEntitySource> {
  const courier: VoxletEntitySource = localArtwork
    ? volume(new Atlas(await original('courier')), runner, 'street')
    : await entities('__edit/walker.json');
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
