import { authorEntity, type VoxletAuthorRequest, type VoxletEntitySource } from '@voxlet/web-full/runtime';
import * as wasm from '@voxlet/web-full/wasm';
import { duration } from '../dragon/timing';
import { dragon } from '../dragon';

// An independent 3D actor shared by the title, the last tread and the new sky.
export const pixelX = 6000;
const pixel: VoxletEntitySource = {
  schema_version: 5, entity_id: 'ember', license: 'MIT',
  parts: { core: { role: 'light' } },
  representations: {
    solid: {
      kind: 'surface', spacing: .25,
      // Inset each pair of faces into a warm rim. Keep all four surface
      // patches on the same rigid part so a turn needs only one transform.
      nodes: { core: { patches: {
        gold: {
          shape: { kind: 'box', size: [12,12,12] },
          material: { rgb: [255,181,44], roughness: .6, emissive: .045 },
        },
        crown: {
          shape: { kind: 'box', size: [11.65,11.65,.24] }, center: [0,0,6.15],
          material: { rgb: [255,247,165], roughness: .6, emissive: .045 },
        },
        amber: {
          shape: { kind: 'box', size: [11.4,12.5,11.5] },
          material: { rgb: [254,143,23], roughness: .6, emissive: .045 },
        },
        copper: {
          shape: { kind: 'box', size: [12.5,11.4,11.5] },
          material: { rgb: [233,67,15], roughness: .6, emissive: .045 },
        },
      } } },
    },
  },
};

export const walkX = 3500;
type Scene = Extract<VoxletAuthorRequest, { op: 'scene' }>;
export function prepareScene(courier: HTMLImageElement) {
  const walker = dragon(courier);
  // Keep the editable reveal track for existing asset consumers. The live
  // crossing uses the complete actor throughout, including the first stone.
  walker.params = { arrival: { kind: 'scalar', min: 0, max: 1, default_value: 1, allow_host: true } };
  const request: Scene = {
    op: 'scene', sources: { ember: pixel, walker },
    cast: {
      id: 'after_rain',
      assets: {
        walker: { directory: 'walker', rep: 'street' },
        ember: { directory: 'ember', rep: 'solid' },
      },
      actors: {
        ember: { asset: 'ember', position: [pixelX, 0, 0] },
        walker: { asset: 'walker', action: 'rest', position: [walkX, 0, 0] },
      },
      environment: {
        base_ground_z: 0,
        world_min: [0, -120, -12],
        world_max: [pixelX + 12, 120, 120],
        staging: { surfaces: [
          { actor: 'walker', param: 'arrival', reveal: { kind:'noise',seed:731 } },
        ] },
      },
      cameras: [
        { id: 'street', name: 'Street', target: [walkX - 6, 0, 29], yaw_rad: 0, pitch_rad: 0, ortho_height_voxels: 72 },
        { id: 'ember', name: 'Ember', target: [pixelX, 0, 0], yaw_rad: .78, pitch_rad: .55, ortho_height_voxels: 48 },
      ],
    },
  };
  if (!walker.parts?.wick || Object.keys(duration).some(clip=>!walker.actions?.[clip])) {
    throw Error('请保留灯芯关节和全部出门动作');
  }
  const { files } = authorEntity(wasm, request);
  const bytes = files.get('scene.vxc');
  if (!bytes) throw new Error('The walk composition returned no scene');
  return { bytes, request };
}
