import { voxletCanvasPoint, voxletLayerGesture } from '@voxlet/web/runtime';
import type { VoxletInspectionMeta, VoxletStageHandle } from '@voxlet/web';

export interface LayerPartSelection {
  source: VoxletInspectionMeta;
  part: string;
}

export interface LayerPickBinding {
  meta: VoxletInspectionMeta;
  onSelectActor: (actorId: string) => VoxletInspectionMeta | undefined;
  onSelectPart: (selection: LayerPartSelection) => void;
}

type Point = Pick<PointerEvent, 'pointerId' | 'clientX' | 'clientY'>;
type Button = Point & Pick<PointerEvent, 'button' | 'isPrimary' | 'shiftKey' | 'altKey' | 'ctrlKey' | 'metaKey'>;
export type LayerPickGesture = Point & { source: VoxletInspectionMeta };

export function beginLayerPickGesture(event: Button, source?: VoxletInspectionMeta): LayerPickGesture | null {
  if (source?.loadGeneration === undefined || event.button !== 0 || !event.isPrimary ||
      event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return null;
  const { pointerId, clientX, clientY } = event;
  return { pointerId, clientX, clientY, source };
}

// Keep a small amount of hand jitter from moving the camera on a click.
export function withinClick(start: LayerPickGesture, point: Point) {
  return start.pointerId === point.pointerId &&
    Math.hypot(point.clientX - start.clientX, point.clientY - start.clientY) <= 4;
}

export function finishLayerPick(
  start: LayerPickGesture, event: Point & { button: number },
  bounds: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>,
  stage: Pick<VoxletStageHandle, 'pickLiveLayerAt'>, binding: LayerPickBinding,
) {
  const { meta, onSelectActor, onSelectPart } = binding;
  if (start.source !== meta || event.button !== 0 || !withinClick(start, event)) return;
  const point = voxletCanvasPoint(event.clientX, event.clientY, bounds);
  if (!point || Math.abs(point.ndcX) > 1 || Math.abs(point.ndcY) > 1) return;
  const pick = stage.pickLiveLayerAt(point.ndcX, point.ndcY);
  const tap = voxletLayerGesture('tap', event.pointerId, pick, meta);
  if (!tap) return;
  const { actorId, part } = tap.hit;

  // Refreshing even the same actor would remount the panel and reset its zoom.
  const source = actorId === meta.actorId ? meta : onSelectActor(actorId);
  if (source?.actorId === actorId && source.loadGeneration === tap.loadGeneration) {
    onSelectPart({ source, part });
    return tap;
  }
}
