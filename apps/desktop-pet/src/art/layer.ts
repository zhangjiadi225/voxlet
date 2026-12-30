import type { createVoxletLayer } from '@voxlet/web';

type Layer = Awaited<ReturnType<typeof createVoxletLayer>>;
export type LayerState = { phase: 'loading' | 'ready' | 'failed'; reason: string };

// One canvas cannot have overlapping WebGPU surface owners. A replacement
// waits for the cancelled creation to settle and release its own resources.
const pending = new WeakMap<HTMLCanvasElement, Promise<void>>();

// True presents this frame. False retries the same instant on the next RAF,
// even in still mode. Undefined waits for a source, resize or visibility event.
type Paint = (layer: Layer, now: number, dt: number) => boolean | undefined;
type Cadence = () => number | null;

export function mountLayer(
  canvas: HTMLCanvasElement,
  create: (canvas: HTMLCanvasElement) => Promise<Layer>,
  report: (state: LayerState) => void
) {
  let layer: Layer | undefined;
  let phase: LayerState['phase'] = 'loading';
  let disposed = false;
  let raf = 0;
  let last: number | undefined;
  let paint: Paint | undefined;
  let cadence: Cadence = () => null;
  const active = () => !disposed && phase !== 'failed';

  function stop() {
    cancelAnimationFrame(raf);
    last = undefined;
    paint = undefined;
  }
  function release() {
    stop();
    layer?.free();
    layer = undefined;
  }
  function fail(error: unknown) {
    if (!active()) return;
    phase = 'failed';
    release();
    report({ phase, reason: error instanceof Error ? error.message : String(error) });
  }
  function tick(now: number) {
    if (!active() || !paint || !layer) return;
    try {
      if (last !== undefined && now - last < (cadence() ?? 0)) {
        raf = requestAnimationFrame(tick);
        return;
      }
      const presented = paint(layer, now, last === undefined ? 0 : now - last);
      if (!active() || presented === undefined) return;
      last = presented ? now : undefined;
      if (presented && phase === 'loading') {
        phase = 'ready';
        report({ phase, reason: '' });
      }
      if (active() && (!presented || cadence() !== null)) raf = requestAnimationFrame(tick);
    } catch (error) {
      fail(error);
    }
  }
  function refresh() {
    cancelAnimationFrame(raf);
    last = undefined;
    tick(performance.now());
  }
  const creation = (pending.get(canvas) ?? Promise.resolve()).then(async () => {
    if (!active()) return;
    const created = await create(canvas);
    if (!active()) {
      created.free();
      return;
    }
    layer = created;
    refresh();
  }).catch(fail);
  pending.set(canvas, creation);
  void creation.then(() => {
    if (pending.get(canvas) === creation) pending.delete(canvas);
  });

  return {
    get phase() { return phase; },
    start(draw: Paint, interval: Cadence) {
      if (!active()) return stop;
      paint = draw;
      cadence = interval;
      refresh();
      return stop;
    },
    // A changed source must present its own first frame before becoming ready.
    suspend() {
      if (!active()) return;
      cancelAnimationFrame(raf);
      last = undefined;
      if (phase === 'ready') {
        phase = 'loading';
        report({ phase, reason: '' });
      }
    },
    refresh,
    fail,
    dispose() {
      disposed = true;
      phase = 'loading';
      release();
    },
  };
}
