import { voxletCanvasPoint } from '@voxlet/web/runtime';
import type { VoxletStageHandle } from '@voxlet/web';

type Rect = Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>;
type Region = [number, number, number, number];
type Point = [number, number];
type Stage = Pick<VoxletStageHandle, 'liveLayerHitRegions' | 'pickActorAt'>;
type Session = { epoch: number; revision: number; loadGeneration: number };
type Version = [epoch: number, revision: number];
export type PetHitSample = Session & { frameId: number; regions: Region[] };

export function bundleRoster(meta: ReturnType<VoxletStageHandle['getInspectionMeta']>) {
  const actors = meta?.actors ?? [];
  return {
    generation: meta?.loadGeneration ?? 0,
    layered: actors.some(a => a.layerCanvas),
    coarse: actors.filter(a => !a.layerCanvas).map(a => a.id),
  };
}

function mapRegion(
  box: Rect, width: number, height: number, [l, t, r, b]: Region = [0, 0, 1, 1],
): Region {
  return [(box.left + l * box.width) / width, (box.top + t * box.height) / height,
    (box.left + r * box.width) / width, (box.top + b * box.height) / height];
}

export function bundleHitSample(
  previous: PetHitSample, stage: Stage | null, layered: boolean, cursor: Point | null,
  width: number, height: number, canvas?: Rect, toolbar?: Rect,
  coarse: readonly string[] = [], scale = 1,
): PetHitSample {
  const regions: Region[] = [];
  const sample = { ...previous, regions };
  if (!(width > 0 && height > 0)) return sample;
  // The hover toolbar needs its own entry point even with the pet hidden.
  if (toolbar) regions.push(mapRegion(toolbar, width, height));
  if (!layered) {
    // Preserve the traditional pet/drop target. No rectangle covers a live layer.
    regions.push([0.18, 0.14, 0.82, 0.88]);
    return sample;
  }
  if (!stage || !cursor || !canvas) return sample;
  const point = voxletCanvasPoint(cursor[0] * width, cursor[1] * height, canvas);
  if (!point || Math.abs(point.ndcX) > 1 || Math.abs(point.ndcY) > 1) return sample;
  const hit = stage.liveLayerHitRegions(point.ndcX, point.ndcY);
  if (!hit.ok || !hit.hasLiveLayers || hit.loadGeneration !== sample.loadGeneration ||
      hit.frameId < sample.frameId) return sample;
  sample.frameId = hit.frameId;
  for (const region of hit.regions) regions.push(mapRegion(canvas, width, height, region));
  const [x, y] = cursor;
  if (coarse.length && !regions.some(([l, t, r, b]) => l <= x && x < r && t <= y && y < b)) {
    // A mixed bundle can still grab a regular actor. Admit just the native
    // cursor pixel and only if the same coarse picker would select that actor.
    const id = stage.pickActorAt(point.ndcX, point.ndcY, point.aspect, { excludeLiveLayers: true });
    if (id?.trim() && id !== '*' && coarse.includes(id)) {
      const dx = 0.5 / (width * scale), dy = 0.5 / (height * scale);
      regions.push([x - dx, y - dy, x + dx, y + dy]);
    }
  }
  return sample;
}

/** Serialize cursor reads and submissions. Late responses after a scene change
 * have neither a live closure nor a valid native epoch. */
export function trackBundleRegions(
  native: {
    begin: () => Promise<number>;
    end: (epoch: number) => Promise<void>;
    cursor: () => Promise<[Version, Point | null] | null>;
    submit: (sample: PetHitSample) => Promise<number | null>;
    drag: (active: boolean, token: Session & { seq: number }) => Promise<boolean>;
  },
  loadGeneration: number, layered: boolean,
  measure: (previous: PetHitSample, cursor: Point | null) => PetHitSample,
  cancel: () => void,
) {
  let active = true;
  let busy = false;
  let pending = false;
  let dragSeq = 0;
  let last: PetHitSample | undefined;
  let sent = '';

  // Native cleanup is epoch-guarded, so it is safe to retry a lost reply
  // even if a new player or the regular companion has mounted meanwhile.
  const end = (epoch: number) => native.end(epoch).catch(() => native.end(epoch)).catch(() => {});

  function stop() {
    if (!active) return;
    active = false;
    cancel();
    if (last) void end(last.epoch);
  }

  function resync([epoch, revision]: Version) {
    if (!active || !last || epoch !== last.epoch || revision <= last.revision) return false;
    last = { ...last, revision };
    sent = '';
    cancel();
    return true;
  }

  async function drag(held: boolean, generation = loadGeneration) {
    if (!active || !last || !sent || generation !== loadGeneration) return false;
    const token = { epoch: last.epoch, revision: last.revision, loadGeneration, seq: ++dragSeq };
    const current = () => active && last?.revision === token.revision && dragSeq === token.seq;
    const accepted = await native.drag(held, token).catch(() =>
      !held && current() && native.drag(false, token).catch(() => false));
    return accepted && current();
  }

  async function refresh() {
    if (!active) return;
    pending = true;
    if (busy) return;
    busy = true;
    try {
      if (!last) {
        const epoch = await native.begin();
        if (!active) return end(epoch);
        last = { epoch, revision: 0, loadGeneration, frameId: 0, regions: [] };
      }
      while (active && pending) {
        pending = false;
        let cursor: Point | null = null;
        if (layered) {
          const read = await native.cursor();
          if (!active) return;
          if (!read) return stop();
          const [version] = read;
          if (version[0] !== last.epoch) return stop();
          if (version[1] < last.revision) continue;
          resync(version);
          cursor = read[1];
        }
        const next = measure(last, cursor);
        const key = JSON.stringify(next);
        if (key === sent) continue;
        const revision = await native.submit(next);
        if (!active) return;
        if (revision == null || revision < next.revision) return stop();
        if (revision !== next.revision || last.revision !== next.revision) {
          resync([next.epoch, revision]);
          pending = true;
          continue;
        }
        last = next;
        sent = key;
      }
    } finally {
      busy = false;
    }
  }
  return { refresh, stop, resync, drag };
}
