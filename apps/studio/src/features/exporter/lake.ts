import {
  createVoxletCompositor,
  fetchVoxletBundle,
  stepObserved,
  type VoxletCompositor,
  type VoxletHostPacket,
  type VoxletObservedFrame,
  type WasmVoxletEngineInstance,
  type WasmVoxletModule,
} from '@voxlet/web/runtime';
import {
  duskGrid,
  lakeBaseColor,
  lakeCamera,
  lakeCover,
  lakeFrame,
  lakeSampling,
  lakeScene,
} from '../../registries/featured/lake.ts';

const LAKE_LAYER = 1;
const DUSK_LAYER = 2;
const FOREGROUND_LAYER = 3;

export interface LakeBackdropRenderer {
  draw(width: number, height: number, night: number): boolean;
  close(): void;
}

export interface LakeCanvas {
  canvas: HTMLCanvasElement;
  draw(source: HTMLCanvasElement, night?: number): HTMLCanvasElement;
  close(): void;
}

function send(engine: WasmVoxletEngineInstance, packet: VoxletHostPacket) {
  engine.sendPacket(JSON.stringify(packet));
}

// A skipped surface still consumes dt. Re-submit the same pose without advancing the clock.
export function requireLakeFrame(submit: (dtMs: number) => VoxletObservedFrame | null, dtMs = 0) {
  if (!submit(dtMs) && !submit(0)) throw Error('Unable to render lake composition input');
}

export function renderLakeFrame(engine: WasmVoxletEngineInstance, dtMs = 0) {
  if (engine.stepObserved) {
    requireLakeFrame(dt => stepObserved(engine, dt).frame, dtMs);
    return;
  }
  if (engine.stepDeterministic) engine.stepDeterministic(dtMs);
  else engine.stepAndRender(dtMs);
}

async function uploadLakeOnce(
  compositor: VoxletCompositor,
  wasm: WasmVoxletModule,
  bytes: Uint8Array,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted();
  if (!wasm.WasmVoxletEngine?.createOnCanvas) throw Error('Missing native renderer');
  const [plateW, plateH] = lakeFrame;
  const source = document.createElement('canvas');
  source.width = plateW;
  source.height = plateH;
  let engine: WasmVoxletEngineInstance | undefined;
  try {
    engine = await wasm.WasmVoxletEngine.createOnCanvas(source, 1);
    signal?.throwIfAborted();
    engine.loadVxc(bytes);
    engine.resize(plateW, plateH);
    engine.setRawSurfelColor?.(true);
    engine.setSurfelSampling?.(lakeSampling.detail, lakeSampling.particleBudget);
    send(engine, {
      cmd: 'setRenderStyle',
      transparent_bg: true,
      sprite_lighting: 0,
      parallax_strength: 0,
      dof_strength: 0,
    });
    send(engine, { cmd: 'setSurfelStyle', outline: false, lod_bias: 1, use_compute_skin: true });
    send(engine, { cmd: 'setSecondaryMotion', enabled: false, breathing_amp: 0, sway_amp: 0 });
    send(engine, { cmd: 'setNightBlend', value: 0 });
    send(engine, { cmd: 'setCamera', ...lakeCamera });
    // Render the static native lake once and capture it before presenting the next frame.
    renderLakeFrame(engine);
    compositor.upload(LAKE_LAYER, source);
  } finally {
    engine?.free?.();
    source.remove?.();
  }
}

async function openLakeCompositor(
  canvas: HTMLCanvasElement,
  wasm: WasmVoxletModule,
  signal?: AbortSignal,
) {
  signal?.throwIfAborted();
  const bytes = await fetchVoxletBundle(lakeScene, signal);
  signal?.throwIfAborted();
  const compositor = await createVoxletCompositor(canvas, wasm);
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    compositor.free();
  };
  if (signal?.aborted) {
    close();
    signal.throwIfAborted();
  }
  signal?.addEventListener('abort', close, { once: true });
  try {
    await uploadLakeOnce(compositor, wasm, bytes, signal);
    signal?.throwIfAborted();
    compositor.upload(DUSK_LAYER, duskGrid);
  } catch (error) {
    close();
    throw error;
  } finally {
    signal?.removeEventListener('abort', close);
  }
  return {
    compositor,
    close,
    get closed() { return closed; },
  };
}

function drawLakeLayers(compositor: VoxletCompositor, width: number, height: number, night: number) {
  const cover = lakeCover(width, height);
  compositor.quad(0, 0, width, height, { color: lakeBaseColor });
  compositor.quad(cover.x, cover.y, cover.width, cover.height, { texture: LAKE_LAYER });
  const duskAlpha = Number.isFinite(night) ? Math.max(0, Math.min(1, 1 - night)) : 0;
  if (duskAlpha > 0) {
    // Premultiplied ramp scaled once by duskAlpha to avoid double premultiplication.
    compositor.quad(0, 0, width, height, { texture: DUSK_LAYER, uv: duskGrid.uv, alpha: duskAlpha });
  }
}

function present(compositor: VoxletCompositor): boolean {
  return compositor.draw() || compositor.draw();
}

// Live viewport backdrop backed by the native lake scene rendered once on WebGPU.
export async function createLakeBackdrop(
  canvas: HTMLCanvasElement,
  wasm: WasmVoxletModule,
  signal?: AbortSignal,
): Promise<LakeBackdropRenderer> {
  const backdrop = await openLakeCompositor(canvas, wasm, signal);
  return {
    draw(width: number, height: number, night: number) {
      if (backdrop.closed) throw Error('Lake backdrop closed');
      if (!(width > 0 && height > 0)) return false;
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      backdrop.compositor.frame(width, height);
      drawLakeLayers(backdrop.compositor, width, height, night);
      return present(backdrop.compositor);
    },
    close: backdrop.close,
  };
}

// Composite the native lake background at output resolution for opaque stills and timelines.
export async function lakeCanvas(
  { width, height }: { width: number; height: number },
  wasm: WasmVoxletModule,
  signal?: AbortSignal,
): Promise<LakeCanvas> {
  if (!(width > 0 && height > 0)) throw Error('Invalid lake export dimensions');
  signal?.throwIfAborted();
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  let backdrop: Awaited<ReturnType<typeof openLakeCompositor>>;
  try {
    backdrop = await openLakeCompositor(canvas, wasm, signal);
  } catch (error) {
    canvas.remove?.();
    throw error;
  }
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    backdrop.close();
    canvas.remove?.();
  };
  return {
    canvas,
    close,
    draw(source: HTMLCanvasElement, night?: number) {
      if (closed || backdrop.closed) throw Error('Lake canvas closed');
      if (!(source.width > 0 && source.height > 0)) throw Error('Invalid lake foreground dimensions');
      backdrop.compositor.frame(width, height);
      if (night !== undefined) drawLakeLayers(backdrop.compositor, width, height, night);
      backdrop.compositor.upload(FOREGROUND_LAYER, source);
      // Stills use the live stage's fitted dimensions. For a square export
      // the foreground may be wide, even though the backdrop fills the frame.
      const dx = Math.round((width - source.width) / 2);
      const dy = Math.round((height - source.height) / 2);
      backdrop.compositor.quad(dx, dy, source.width, source.height, {
        texture: FOREGROUND_LAYER,
        nearest: true,
      });
      if (!present(backdrop.compositor)) throw Error('Unable to present lake export frame');
      return canvas;
    },
  };
}
