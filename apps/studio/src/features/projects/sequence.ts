import type { VoxletCamera, VoxletStoryboardSequence as Board } from '@voxlet/web';
import { sampleTimes } from '../../playback/index.ts';
import type { Performance } from './performance.ts';
import type { StudioProject } from './sources.ts';

export function frameSize(aspect: Board['aspect']) {
  return aspect === 'portrait9x16' ? { width: 360, height: 640 }
    : aspect === 'landscape16x9' ? { width: 640, height: 360 } : { width: 512, height: 512 };
}

export type ParticleSelection = number | 'track';

// A single blank stage cannot reproduce a bundle switch or a camera preset.
export function canExportTrack(board: Board) {
  return board.events.some(({ event }) => event.kind === 'spawn_particle_burst' ||
    (event.kind === 'set_particle_emitter' && event.enabled)) &&
    !board.events.some(({ event }) => event.kind === 'camera_preset' || event.kind === 'cross_form_morph');
}

export function transparentPass(project: StudioProject, burstIndex?: ParticleSelection, camera?: VoxletCamera): StudioProject {
  const { board, scene } = project;
  if (burstIndex === 'track' && !canExportTrack(board)) throw Error('Particle tracks require a fixed camera');
  if (burstIndex == null || burstIndex === 'track') {
    // Preserve every boundary even on the blank stage. Dropping non-visual
    // cues here changes the integration steps of particles that are in flight.
    const events = board.events.map(item => item.event.kind === 'set_render_style'
      ? { ...item, event: { ...item.event, transparent_bg: true } } : item);
    return { ...project, board: { ...board, events, transparent_bg: true } };
  }
  const burst = board.events[burstIndex]?.event;
  if (burst?.kind !== 'spawn_particle_burst') throw Error('Select a burst');
  const duration = Math.floor((Math.ceil(burst.lifetime_sec * board.fps) + 2) * 1000 / board.fps);
  return {
    ...project, targets: [],
    scene: { ...scene, camera: { ...(camera ?? scene.camera), target: burst.origin } },
    board: { ...board, duration_ms: duration, transparent_bg: true, events: [{ time_ms: 0, event: burst }] },
  };
}

// This is a conservative check on an already transparent frame, never another
// playback timer. The emitter can create its first particle only after a step.
export function outsideParticleLifetime(board: Board, time: number) {
  let until = 0;
  let emitter: { start: number; lifetime: number } | undefined;
  for (const { time_ms: at, event } of board.events) {
    if (at > time) break;
    if (event.kind === 'spawn_particle_burst') until = Math.max(until, at + event.lifetime_sec * 1000);
    if (event.kind === 'set_particle_emitter') {
      if (emitter && at > emitter.start) until = Math.max(until, at + emitter.lifetime);
      emitter = event.enabled ? { start: at, lifetime: event.lifetime_sec * 1000 } : undefined;
    }
  }
  return (!emitter || time === emitter.start) && time >= until;
}

/** Edge contact is useful for framing review. It is not evidence of a dropped frame. */
export function frameAlpha(data: Uint8ClampedArray, width: number, expectedEmpty: () => boolean) {
  const stride = width * 4;
  for (let i = 3; i < data.length; i += stride) {
    if (data[i] || data[i + stride - 4]) return 'touching_edge';
  }
  for (let i = 3; i < stride; i += 4) {
    if (data[i] || data[data.length - stride + i]) return 'touching_edge';
  }
  for (let i = stride + 3; i < data.length - stride; i += 4) {
    if (data[i]) return 'visible';
  }
  return expectedEmpty() ? 'expected_empty' : 'review_empty';
}

export async function exportFrames(
  player: Performance, board: Board, signal: AbortSignal, progress: (completed: number, total: number) => void,
  particlesOnly = false,
) {
  const { Zip, ZipPassThrough } = await import('fflate');
  const { width, height } = player.canvas;
  const copy = document.createElement('canvas');
  copy.width = width;
  copy.height = height;
  const ctx = copy.getContext('2d', { alpha: true, willReadFrequently: true });
  if (!ctx) throw Error('Canvas unavailable');
  const frames = sampleTimes(board.duration_ms, board.fps).map((sample, i) => ({
    file: `frames/${String(i).padStart(4, '0')}.png`, time_ms: sample.time, duration_ms: sample.duration,
  }));
  const review = { touching_edge: [] as number[], expected_empty: [] as number[], review_empty: [] as number[] };
  const chunks: BlobPart[] = [];
  const zip = new Zip((error, bytes) => {
    if (error) throw error;
    chunks.push(bytes as Uint8Array<ArrayBuffer>);
  });
  const add = (path: string, bytes: Uint8Array) => {
    const file = new ZipPassThrough(path);
    zip.add(file);
    file.push(bytes, true);
  };
  try {
    for (const [i, frame] of frames.entries()) {
      signal.throwIfAborted();
      await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
      signal.throwIfAborted();
      player.render(frame.time_ms);
      // WebGPU presents at the end of this task. Copy before any asynchronous encoding.
      ctx.clearRect(0, 0, width, height);
      ctx.drawImage(player.canvas, 0, 0);
      const alpha = frameAlpha(ctx.getImageData(0, 0, width, height).data, width, () =>
        particlesOnly ? outsideParticleLifetime(board, frame.time_ms) : !!player.allLayersHidden?.());
      if (alpha !== 'visible') review[alpha].push(i);
      const png = await new Promise<Blob>((resolve, reject) =>
        copy.toBlob(blob => blob ? resolve(blob) : reject(Error(`PNG · ${i}`)), 'image/png'));
      const buffer = await png.arrayBuffer();
      signal.throwIfAborted();
      add(frame.file, new Uint8Array(buffer));
      progress(i + 1, frames.length);
    }
    signal.throwIfAborted();
    add('animation.json', new TextEncoder().encode(JSON.stringify({
      version: 1, width, height, fps: board.fps, duration_ms: board.duration_ms, frames, review,
    })));
    zip.end();
    return { blob: new Blob(chunks, { type: 'application/zip' }), review };
  } finally {
    zip.terminate();
  }
}
