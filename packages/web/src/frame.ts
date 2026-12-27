import type {
  VoxletEngineEvent,
  VoxletObservedFrame,
  VoxletPoint3,
  WasmVoxletEngineInstance,
} from '@voxlet/protocol';
import type { VoxletEffects } from './effects.js';

export type VoxletComposeEffects = (frame: VoxletObservedFrame) => VoxletEffects;

/** Pause any automatic loop first. Compose synchronously from the upcoming frame
 * without calling back into the engine. A lost surface may skip a submission. */
export function stepObserved(
  engine: WasmVoxletEngineInstance,
  dtMs: number,
  compose?: VoxletComposeEffects,
) {
  if (!engine.stepObserved) throw new Error('This Voxlet runtime does not support observed frames');
  const prepare = compose && ((data: string) => compose(JSON.parse(data)).packed());
  return JSON.parse(engine.stepObserved(dtMs, prepare)) as {
    frame: VoxletObservedFrame | null;
    events: VoxletEngineEvent[];
  };
}

function transform(m: number[], x: number, y: number, z: number): VoxletPoint3 | null {
  const w = m[3] * x + m[7] * y + m[11] * z + m[15];
  if (!(w > 0)) return null;
  const component = (i: number) => (m[i] * x + m[i + 4] * y + m[i + 8] * z + m[i + 12]) / w;
  const point: VoxletPoint3 = [component(0), component(1), component(2)];
  return point.every(Number.isFinite) ? point : null;
}

/** Normalized top-left screen coordinates. Offscreen points are never snapped to the edge. */
export function projectWorld(frame: VoxletObservedFrame, position: VoxletPoint3): [number, number] | null {
  const p = transform(frame.projection, ...position);
  if (!p || Math.abs(p[0]) > 1 || Math.abs(p[1]) > 1 || p[2] < 0 || p[2] > 1) return null;
  return [(1 + p[0]) / 2, (1 - p[1]) / 2];
}

/** Intersect the displayed pixel's near-to-far ray with a horizontal world plane. */
export function intersectPlane(frame: VoxletObservedFrame, u: number, v: number, z = 0): VoxletPoint3 | null {
  if (u < 0 || u > 1 || v < 0 || v > 1 || !Number.isFinite(z)) return null;
  const near = transform(frame.inverseProjection, u * 2 - 1, 1 - v * 2, 0);
  const far = transform(frame.inverseProjection, u * 2 - 1, 1 - v * 2, 1);
  if (!near || !far || Math.abs(far[2] - near[2]) < 1e-5) return null;
  const t = (z - near[2]) / (far[2] - near[2]);
  if (t < 0 || t > 1) return null;
  return [near[0] + (far[0] - near[0]) * t, near[1] + (far[1] - near[1]) * t, z];
}
