import type { VoxletInspectionMeta, VoxletLiveLayerPick } from '@voxlet/protocol';

/** Convert a client position through the displayed canvas, including CSS zoom.
 * Values outside the canvas remain useful for a pointer already captured. */
export function voxletCanvasPoint(
  clientX: number, clientY: number,
  rect?: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>,
) {
  if (!rect || rect.width <= 0 || rect.height <= 0) return null;
  const ndcX = 2 * (clientX - rect.left) / rect.width - 1;
  const ndcY = 1 - 2 * (clientY - rect.top) / rect.height;
  const aspect = rect.width / rect.height;
  return [ndcX, ndcY, aspect].every(Number.isFinite) && aspect > 0 ? { ndcX, ndcY, aspect } : null;
}

type Hit = NonNullable<Extract<VoxletLiveLayerPick, { ok: true }>['hit']>;
export interface VoxletLayerGesture {
  phase: 'tap' | 'grab' | 'release' | 'cancel';
  pointerId: number;
  loadGeneration: number;
  frameId: number;
  hit: Hit;
}

/** Only the host knows whether an input was a tap, camera movement or grab.
 * Bind confirmed taps and grabs to the actor in the same loaded scene. */
export function voxletLayerGesture<P extends 'tap' | 'grab'>(
  phase: P, pointerId: number, pick: VoxletLiveLayerPick,
  scene?: Pick<VoxletInspectionMeta, 'actors' | 'loadGeneration'> | null,
): (VoxletLayerGesture & { phase: P }) | null {
  if (!pick.ok || !pick.hit || pick.loadGeneration !== scene?.loadGeneration) return null;
  const { hit, frameId, loadGeneration } = pick;
  if (!scene.actors?.some(actor => actor.id === hit.actorId && actor.layerCanvas)) return null;
  return { phase, pointerId, hit, loadGeneration, frameId };
}

/** No second pick on release. Losing capture, focus or the scene cancels the grab. */
export function endVoxletLayerGrab(
  grab: VoxletLayerGesture, pointerId: number, phase: 'release' | 'cancel', generation?: number,
): VoxletLayerGesture | null {
  if (grab.phase !== 'grab' || pointerId !== grab.pointerId) return null;
  return { ...grab, phase: generation === grab.loadGeneration ? phase : 'cancel' };
}
