import { flatBrush } from './brush';
import { paintLight } from './light';
import type { Frame } from '../story/shots';

// Only the primitives used by the atmospheric pass. No imitation of the
// native actor, effect timeline, camera or performance counters.
export function compatibilityLayer(surface: HTMLCanvasElement) {
  // A canvas that has acquired a WebGPU device cannot change context types.
  const canvas = surface.cloneNode(false) as HTMLCanvasElement;
  surface.replaceWith(canvas);
  const ctx = canvas.getContext('2d')!;
  const brush = flatBrush(ctx);
  canvas.style.opacity = '1';
  return (frame: Frame) => {
    if (canvas.width !== frame.width || canvas.height !== frame.height) {
      canvas.width = frame.width;
      canvas.height = frame.height;
    }
    paintLight(brush, frame);
  };
}
