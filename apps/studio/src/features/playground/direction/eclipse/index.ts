import type { VoxletCamera, VoxletStageHandle } from '@voxlet/web';
import { framing } from '../../../../playback/framing';
import { ease, pulse } from '../light';
import { createField } from './field';
import { chamber, wingExposure } from './timing';

// The wing surface, its release and the dark core are native actor particles.
// The camera uses the same orbit centre as the light field, including on seek.
export function createEclipse(canvas: HTMLCanvasElement, engine: VoxletStageHandle, camera: VoxletCamera) {
  const field = createField(canvas);
  const actor = engine.getInspectionMeta()?.actorId;
  let sampled = false;
  return {
    draw(t: number) {
      // Sample the unbroken silhouette once, after the first engine frame.
      if (field && actor && !sampled && t > 0) {
        const pose = engine.getActorPose(actor);
        if (pose.ok) {
          const view = framing({ ...camera, yaw_rad: 0 });
          field.seed(pose.samples.flatMap(point => view.project(point.world).slice(0, 2)));
        }
        sampled = pose.ok || pose.reason !== 'noSample';
      }
      const sample = chamber(t);
      const disc = ease(t, 1.12, 2.88) * (1 - ease(t, 5.75, 7.55));
      const zoom = .96 - .34 * disc;
      const yaw = .19 * (1 - ease(t, .3, 1.8)) - .21 * pulse(t, 7.28, .56);
      const view = { ...camera, yaw_rad: yaw, ortho_height_voxels: camera.ortho_height_voxels / zoom };
      engine.sendPacket({ cmd: 'setCamera', ...view, target: framing(view).point(-sample.x, -sample.y, 0) });
      const screen = engine.getCanvasElement();
      if (screen) {
        const exposure = wingExposure(t, !!field);
        screen.style.filter = 'brightness(' + exposure + ') saturate(1.3) sepia(' + .38 * pulse(t, 6.51, .34) + ')';
      }
      field?.paint(sample);
    },
    dispose() {
      field?.dispose();
      const screen = engine.getCanvasElement();
      if (screen) screen.style.filter = '';
    },
  };
}
