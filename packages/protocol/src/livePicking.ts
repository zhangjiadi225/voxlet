import type { VoxletLiveLayerPick } from './index.js';

export interface VoxletLiveLayerPickRequest {
  op: 'pickLiveLayerAt';
  ndcX: number;
  ndcY: number;
}

export function validVoxletPickPoint(ndcX: number, ndcY: number): boolean {
  return Number.isFinite(ndcX) && Number.isFinite(ndcY) && Math.abs(ndcX) <= 1 && Math.abs(ndcY) <= 1;
}

/** A transparent pixel is an explicit null hit. Reject incomplete or stale replies. */
export function decodeVoxletLiveLayerPick(raw: string): VoxletLiveLayerPick {
  try {
    const result = JSON.parse(raw);
    if (result?.ok === false && (result.reason === 'unsupported' || result.reason === 'unavailable')) {
      return { ok: false, reason: 'unavailable' };
    }
    if (result?.ok === false && ['noScene', 'noFrame', 'staleSample', 'invalidPoint'].includes(result.reason)) {
      return result;
    }
    const hit = result?.hit;
    const particle = hit?.particle;
    if (particle !== undefined && !(typeof particle?.rigId === 'string' && particle.rigId.trim() &&
        particle.part === hit.part && particle.frame === hit.frame &&
        Number.isSafeInteger(particle.id) && particle.id >= 0 && particle.id <= 0xffffffff)) {
      return { ok: false, reason: 'invalidResponse' };
    }
    if (result?.ok === true && Number.isSafeInteger(result.loadGeneration) && result.loadGeneration >= 0 &&
        Number.isSafeInteger(result.frameId) && result.frameId >= 0 && typeof result.hasLiveLayers === 'boolean' &&
        (hit === null || (result.hasLiveLayers && typeof hit?.actorId === 'string' && hit.actorId.trim() && hit.actorId.trim() !== '*' &&
          typeof hit.part === 'string' && hit.part.trim() && hit.part.trim() !== '*' && Number.isSafeInteger(hit.frame) && hit.frame >= 0 &&
          Array.isArray(hit.local) && hit.local.length === 2 && hit.local.every(Number.isFinite)))) {
      return result;
    }
  } catch {
    // An unreadable response cannot safely be treated as a miss.
  }
  return { ok: false, reason: 'invalidResponse' };
}
