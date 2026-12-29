import { endVoxletLayerGrab, voxletLayerGesture, voxletCanvasPoint } from '@voxlet/web/runtime';
import type { VoxletHostPacket, VoxletStageHandle } from '@voxlet/web';

type Picker = Pick<VoxletStageHandle, 'pickLiveLayerAt' | 'pickActorAt' | 'getInspectionMeta'>;
type Point = { ndcX: number; ndcY: number; aspect: number };

export const pointerToNdc = voxletCanvasPoint;

export function beginBundleDrag(stage: Picker | null, point: Point | null, pointerId: number, now: number) {
  if (!stage || !point) return null;
  const { ndcX, ndcY, aspect } = point;
  if (Math.abs(ndcX) > 1 || Math.abs(ndcY) > 1) return null;
  const pick = stage.pickLiveLayerAt(ndcX, ndcY);
  if (!pick.ok && pick.reason !== 'unavailable') return null;

  const meta = stage.getInspectionMeta();
  if (pick.ok && pick.loadGeneration !== meta?.loadGeneration) return null;
  const grab = voxletLayerGesture('grab', pointerId, pick, meta);
  let actorId: string | null;
  if (pick.ok && pick.hit) {
    if (!grab) return null;
    actorId = grab.hit.actorId;
  } else if (pick.ok && !pick.hasLiveLayers) {
    actorId = stage.pickActorAt(ndcX, ndcY, aspect);
  } else {
    // A coarse box must never fill a transparent hole in a layered actor.
    const candidates = meta?.actors?.filter(actor => actor.layerCanvas == null);
    if (!candidates?.length) return null;
    actorId = stage.pickActorAt(ndcX, ndcY, aspect, { excludeLiveLayers: true });
    if (!candidates.some(actor => actor.id === actorId)) return null;
  }
  if (!actorId?.trim() || actorId === '*') return null;
  return { actorId, pointerId, grab, loadGeneration: meta?.loadGeneration, x: ndcX, y: ndcY, lastMs: now, velX: 0, velY: 0 };
}

export type BundleDrag = NonNullable<ReturnType<typeof beginBundleDrag>>;

export function moveBundleDrag(
  drag: BundleDrag | null, pointerId: number, point: Point, now: number
): VoxletHostPacket | null {
  if (!drag || drag.pointerId !== pointerId) return null;
  const dt = Math.max(0.008, (now - drag.lastMs) / 1000);
  const dx = point.ndcX - drag.x;
  const dy = point.ndcY - drag.y;
  drag.x = point.ndcX;
  drag.y = point.ndcY;
  drag.lastMs = now;
  drag.velX = dx / dt;
  drag.velY = dy / dt;
  return { cmd: 'pointerInteract', actor_id: drag.actorId, dx: dx * 12, dy: dy * 12, impulse: false };
}

/** Consume once. A cancellation discards the result instead of sending an impulse. */
export function takeBundleDrag(
  ref: { current: BundleDrag | null }, pointerId?: number,
  phase: 'release' | 'cancel' = 'cancel', generation?: number,
) {
  const drag = ref.current;
  if (!drag || (pointerId !== undefined && drag.pointerId !== pointerId)) return null;
  ref.current = null;
  const gesture = drag.grab && endVoxletLayerGrab(drag.grab, drag.pointerId, phase, generation);
  const outcome = gesture?.phase ?? (drag.loadGeneration === generation ? phase : 'cancel');
  return { ...drag, gesture, outcome };
}
