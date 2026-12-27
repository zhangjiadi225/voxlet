import {
  ArrayBufferTarget as Mp4ArrayBufferTarget,
  Muxer as Mp4Muxer,
} from 'mp4-muxer';
import {
  ArrayBufferTarget as WebmArrayBufferTarget,
  Muxer as WebmMuxer,
} from 'webm-muxer';
import { sampleTimes } from '../../playback/index.ts';

export type ExportAspectRatio = '16:9' | '9:16' | '1:1';
export type DeterministicVideoFormat = 'mp4' | 'webm';

export interface RecordCanvasOptions {
  renderFrame?: (timeMs: number) => void;
  sourceCanvas: HTMLCanvasElement;
  width: number;
  height: number;
  fps: number;
  durationMs: number;
  transparent: boolean;
  onProgress?: (u: number) => void;
  signal?: AbortSignal;
}

export interface DeterministicVideoOptions {
  sourceCanvas: HTMLCanvasElement;
  width: number;
  height: number;
  fps: number;
  durationMs: number;
  format: DeterministicVideoFormat;
  transparent: boolean;
  renderFrameAt: (timeMs: number) => Promise<void>;
  onProgress?: (u: number) => void;
  signal?: AbortSignal;
}

export interface ProbedWebCodecsConfig {
  codec: string;
  config: VideoEncoderConfig;
}

export function isWebCodecsSupported(): boolean {
  return (
    typeof VideoEncoder !== 'undefined' &&
    typeof VideoFrame !== 'undefined' &&
    typeof VideoEncoder.isConfigSupported === 'function'
  );
}

function roundEven(value: number): number {
  const n = Math.max(16, Math.round(value));
  return n + (n % 2);
}

/**
 * Resolve export canvas dimensions with even pixel counts suitable for H.264/VP9 encoders.
 */
export function resolveExportDimensions(
  aspect: ExportAspectRatio,
  baseHeight: number
): { width: number; height: number } {
  const h = roundEven(baseHeight);
  switch (aspect) {
    case '16:9':
      return { width: roundEven((h * 16) / 9), height: h };
    case '9:16':
      return { width: h, height: roundEven((h * 16) / 9) };
    case '1:1':
      return { width: h, height: h };
  }
}

export function pickSupportedWebMMime(): string {
  if (typeof MediaRecorder === 'undefined') return '';
  const candidates = [
    'video/webm;codecs=vp9',
    'video/webm;codecs=vp8',
    'video/webm',
  ];
  for (const mime of candidates) {
    if (MediaRecorder.isTypeSupported(mime)) return mime;
  }
  return '';
}

function drawFittedFrame(
  ctx: CanvasRenderingContext2D,
  sourceCanvas: HTMLCanvasElement,
  targetW: number,
  targetH: number,
  transparent: boolean
): void {
  if (transparent) {
    ctx.clearRect(0, 0, targetW, targetH);
  } else {
    ctx.fillStyle = '#0b0e14';
    ctx.fillRect(0, 0, targetW, targetH);
  }

  const srcW = Math.max(1, sourceCanvas.width);
  const srcH = Math.max(1, sourceCanvas.height);
  const scale = Math.min(targetW / srcW, targetH / srcH);
  const drawW = Math.round(srcW * scale);
  const drawH = Math.round(srcH * scale);
  const dx = Math.round((targetW - drawW) / 2);
  const dy = Math.round((targetH - drawH) / 2);

  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(sourceCanvas, 0, 0, srcW, srcH, dx, dy, drawW, drawH);
}

/**
 * Record a live WebGPU/2D canvas to WebM via `captureStream` + `MediaRecorder`.
 * Reads strictly from the renderer `sourceCanvas`, excluding DOM editor overlays
 * (calibration reference artwork, anchors, and alignment guides).
 */
export function recordCanvasToWebM(opts: RecordCanvasOptions): Promise<Blob> {
  const { sourceCanvas, width, height, fps, durationMs, transparent, onProgress, signal } = opts;

  if (typeof MediaRecorder === 'undefined') {
    return Promise.reject(new Error('MediaRecorder is unavailable in this browser.'));
  }
  if (signal?.aborted) {
    return Promise.reject(new DOMException('Recording cancelled.', 'AbortError'));
  }

  const outCanvas = document.createElement('canvas');
  outCanvas.width = roundEven(width);
  outCanvas.height = roundEven(height);
  const ctx = outCanvas.getContext('2d', { alpha: true });
  if (!ctx) {
    return Promise.reject(new Error('Failed to acquire 2D compositing context.'));
  }

  const safeFps = Math.max(1, Math.min(60, Math.round(fps)));
  const safeDuration = Math.max(1, Math.round(durationMs));
  const samples = sampleTimes(safeDuration, safeFps);
  const mimeType = pickSupportedWebMMime();
  const stream = outCanvas.captureStream(safeFps);
  const chunks: BlobPart[] = [];

  let recorder: MediaRecorder;
  try {
    recorder = new MediaRecorder(stream, {
      ...(mimeType ? { mimeType } : {}),
      videoBitsPerSecond: safeDuration > 6000 ? 6_000_000 : 8_000_000,
    });
  } catch (err) {
    stream.getTracks().forEach((t) => t.stop());
    return Promise.reject(err);
  }

  return new Promise<Blob>((resolve, reject) => {
    let rafId = 0;
    let settled = false;
    const startMs = performance.now();

    const cleanup = () => {
      if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
      signal?.removeEventListener('abort', onAbort);
      stream.getTracks().forEach((t) => t.stop());
    };

    const stopSafely = () => {
      if (recorder.state !== 'inactive') {
        try {
          recorder.stop();
        } catch {
          // ignore double-stop
        }
      }
    };

    const onAbort = () => {
      if (settled) return;
      settled = true;
      cleanup();
      stopSafely();
      reject(new DOMException('Recording cancelled.', 'AbortError'));
    };

    signal?.addEventListener('abort', onAbort, { once: true });

    recorder.ondataavailable = (ev) => {
      if (ev.data && ev.data.size > 0) {
        chunks.push(ev.data);
      }
    };

    recorder.onerror = () => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(new Error('MediaRecorder encountered an encoding error.'));
    };

    recorder.onstop = () => {
      if (settled) return;
      settled = true;
      cleanup();
      onProgress?.(1);
      resolve(new Blob(chunks, { type: mimeType || 'video/webm' }));
    };

    let index = 0;
    const paint = (elapsed: number) => {
      if (opts.renderFrame) {
        const next = index;
        while (index < samples.length && samples[index].time <= elapsed) {
          opts.renderFrame(samples[index++].time);
        }
        if (index === next) return;
      }
      drawFittedFrame(ctx, sourceCanvas, outCanvas.width, outCanvas.height, transparent);
    };
    const fail = (error: unknown) => {
      settled = true;
      cleanup();
      stopSafely();
      reject(error);
    };
    try { paint(0); recorder.start(100); } catch (error) { return fail(error); }

    const step = (now: number) => {
      if (settled) return;
      const elapsed = now - startMs;
      try { paint(elapsed); } catch (error) { return fail(error); }
      onProgress?.(Math.min(1, elapsed / safeDuration));
      if (elapsed >= safeDuration) {
        stopSafely();
        return;
      }
      rafId = requestAnimationFrame(step);
    };

    rafId = requestAnimationFrame(step);
  });
}

/**
 * Probe the first WebCodecs VideoEncoder configuration supported for the requested container.
 */
export async function probeWebCodecsCodec(
  format: DeterministicVideoFormat,
  width: number,
  height: number,
  fps: number
): Promise<ProbedWebCodecsConfig | null> {
  if (!isWebCodecsSupported()) return null;

  const outW = roundEven(width);
  const outH = roundEven(height);
  const safeFps = Math.max(1, Math.min(60, Math.round(fps)));
  const bitrate = outW * outH >= 1920 * 1080 ? 10_000_000 : 6_000_000;
  const candidates =
    format === 'mp4'
      ? ['avc1.42001f', 'avc1.420028', 'avc1.640028', 'avc1.64002a']
      : ['vp09.00.10.08', 'vp8'];

  for (const codec of candidates) {
    const config: VideoEncoderConfig = {
      codec,
      width: outW,
      height: outH,
      bitrate,
      framerate: safeFps,
    };
    try {
      const support = await VideoEncoder.isConfigSupported(config);
      if (support.supported) {
        return { codec, config: support.config ?? config };
      }
    } catch {
      // Try next fallback codec.
    }
  }
  return null;
}

// webm-muxer 5.1 writes the last timestamp as the duration and discards
// EncodedVideoChunk.duration. Patch only its own non-streaming Segment/Info
// element. Do not search encoded frame bytes or add a duplicate final frame.
function finishWebmDuration(buffer: ArrayBuffer, durationMs: number) {
  const view = new DataView(buffer);
  const field = (parent: { start: number; end: number }, id: number) => {
    let cursor = parent.start;
    const read = (size: boolean) => {
      const first = view.getUint8(cursor++);
      // EBML variable-width integers use the first set bit as a length marker.
      const width = Math.clz32(first) - 23;
      if (!first || cursor + width - 1 > parent.end) throw Error('Invalid WebM header');
      let value = size ? first & (0xff >> width) : first;
      for (let i = 1; i < width; i++) value = value * 256 + view.getUint8(cursor++);
      return value;
    };
    while (cursor < parent.end) {
      const key = read(false);
      const length = read(true);
      const end = cursor + length;
      if (end > parent.end) throw Error('Invalid WebM field');
      if (key === id) return { start: cursor, end };
      cursor = end;
    }
    throw Error('Missing WebM timing metadata');
  };
  const segment = field({ start: 0, end: buffer.byteLength }, 0x18538067);
  const info = field(segment, 0x1549a966);
  const scale = field(info, 0x2ad7b1);
  const duration = field(info, 0x4489);
  let nanos = 0;
  for (let i = scale.start; i < scale.end; i++) nanos = nanos * 256 + view.getUint8(i);
  if (duration.end - duration.start !== 8 || !nanos) throw Error('Unexpected WebM timing format');
  view.setFloat64(duration.start, durationMs * 1_000_000 / nanos);
}

/**
 * Deterministically step and encode frames via WebCodecs + mp4-muxer / webm-muxer.
 */
export async function exportDeterministicVideoWebCodecs(
  opts: DeterministicVideoOptions
): Promise<Blob> {
  const {
    sourceCanvas,
    width,
    height,
    fps,
    durationMs,
    format,
    transparent,
    renderFrameAt,
    onProgress,
    signal,
  } = opts;

  if (!isWebCodecsSupported()) {
    throw new Error('WebCodecs VideoEncoder is unavailable in this browser.');
  }
  if (signal?.aborted) {
    throw new DOMException('Export cancelled.', 'AbortError');
  }

  const outW = roundEven(width);
  const outH = roundEven(height);
  const safeFps = Math.max(1, Math.min(60, Math.round(fps)));
  const safeDuration = Math.max(1, Math.round(durationMs));
  const samples = sampleTimes(safeDuration, safeFps);
  const totalFrames = samples.length;

  const probed = await probeWebCodecsCodec(format, outW, outH, safeFps);
  if (!probed) {
    throw new Error(
      `No supported WebCodecs encoder for ${format.toUpperCase()} (${outW}×${outH} @ ${safeFps}fps).`
    );
  }

  const outCanvas = document.createElement('canvas');
  outCanvas.width = outW;
  outCanvas.height = outH;
  const ctx = outCanvas.getContext('2d', { alpha: true });
  if (!ctx) {
    throw new Error('Failed to acquire 2D compositing context.');
  }

  let mp4Target: Mp4ArrayBufferTarget | null = null;
  let mp4Muxer: Mp4Muxer<Mp4ArrayBufferTarget> | null = null;
  let webmTarget: WebmArrayBufferTarget | null = null;
  let webmMuxer: WebmMuxer<WebmArrayBufferTarget> | null = null;

  if (format === 'mp4') {
    mp4Target = new Mp4ArrayBufferTarget();
    // mp4-muxer quantizes to the supplied frame rate, and its non-fragmented
    // timing table repeats the penultimate delta for the last sample. A short
    // final frame needs the finer timebase and per-sample fragment durations.
    const shortTail = (safeDuration * safeFps) % 1000 !== 0;
    mp4Muxer = new Mp4Muxer({
      target: mp4Target,
      video: {
        codec: 'avc',
        width: outW,
        height: outH,
        frameRate: shortTail ? undefined : safeFps,
      },
      fastStart: shortTail ? 'fragmented' : 'in-memory',
    });
  } else {
    webmTarget = new WebmArrayBufferTarget();
    const muxCodec = probed.codec.startsWith('vp09') ? 'V_VP9' : 'V_VP8';
    webmMuxer = new WebmMuxer({
      target: webmTarget,
      video: {
        codec: muxCodec,
        width: outW,
        height: outH,
        frameRate: safeFps,
      },
    });
  }

  let encoderError: Error | null = null;
  const encoder = new VideoEncoder({
    output: (chunk, meta) => {
      if (mp4Muxer) {
        mp4Muxer.addVideoChunk(chunk, meta);
      } else if (webmMuxer) {
        webmMuxer.addVideoChunk(chunk, meta);
      }
    },
    error: (err) => {
      encoderError = err instanceof Error ? err : new Error(String(err));
    },
  });

  try {
    encoder.configure(probed.config);
    const timestampUs = (index: number) => Math.round(index * 1_000_000 / safeFps);
    const keyframeInterval = Math.max(1, safeFps * 2);

    for (let frameIdx = 0; frameIdx < totalFrames; frameIdx++) {
      if (signal?.aborted) {
        throw new DOMException('Export cancelled.', 'AbortError');
      }
      if (encoderError) {
        throw encoderError;
      }

      while (encoder.encodeQueueSize > 8) {
        if (signal?.aborted) {
          throw new DOMException('Export cancelled.', 'AbortError');
        }
        if (encoderError) {
          throw encoderError;
        }
        await new Promise<void>((resolve) => setTimeout(resolve, 4));
      }

      await renderFrameAt(samples[frameIdx].time);

      if (signal?.aborted) {
        throw new DOMException('Export cancelled.', 'AbortError');
      }
      if (encoderError) {
        throw encoderError;
      }

      drawFittedFrame(ctx, sourceCanvas, outW, outH, transparent);

      const frame = new VideoFrame(outCanvas, {
        timestamp: timestampUs(frameIdx),
        duration: Math.min(safeDuration * 1000, timestampUs(frameIdx + 1)) - timestampUs(frameIdx),
      });
      try {
        encoder.encode(frame, { keyFrame: frameIdx % keyframeInterval === 0 });
      } finally {
        frame.close();
      }

      onProgress?.((frameIdx + 1) / totalFrames);
    }

    if (encoderError) {
      throw encoderError;
    }
    await encoder.flush();
    if (encoderError) {
      throw encoderError;
    }
  } finally {
    if (encoder.state !== 'closed') {
      try {
        encoder.close();
      } catch {
        // ignore close errors
      }
    }
  }

  if (mp4Muxer && mp4Target) {
    mp4Muxer.finalize();
    return new Blob([mp4Target.buffer], { type: 'video/mp4' });
  }
  if (webmMuxer && webmTarget) {
    webmMuxer.finalize();
    finishWebmDuration(webmTarget.buffer, safeDuration);
    return new Blob([webmTarget.buffer], { type: 'video/webm' });
  }
  throw new Error('Muxer failed to initialize.');
}

/**
 * Capture a single PNG snapshot of the canvas with optional alpha preservation.
 */
export function captureCanvasPng(
  sourceCanvas: HTMLCanvasElement,
  width: number,
  height: number,
  transparent: boolean
): Promise<Blob> {
  const outCanvas = document.createElement('canvas');
  // Video encoders require even dimensions. Still images keep the exact
  // rendered pixels, including odd-sized layer canvases.
  outCanvas.width = width;
  outCanvas.height = height;
  const ctx = outCanvas.getContext('2d', { alpha: true });
  if (!ctx) {
    return Promise.reject(new Error('Failed to acquire 2D compositing context.'));
  }

  drawFittedFrame(ctx, sourceCanvas, outCanvas.width, outCanvas.height, transparent);

  return new Promise<Blob>((resolve, reject) => {
    outCanvas.toBlob((blob) => {
      if (blob) {
        resolve(blob);
      } else {
        reject(new Error('Failed to encode PNG snapshot.'));
      }
    }, 'image/png');
  });
}
