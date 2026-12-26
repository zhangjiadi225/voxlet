import React, { useEffect, useImperativeHandle, useRef, useState } from 'react';
import {
  decodeVoxletEvents,
  encodeVoxletPacket,
  type VoxletAuthorRequest,
  type VoxletEngineEvent,
  type VoxletFrameParticles,
  type VoxletHostPacket,
  type VoxletInspectionMeta,
  type VoxletLayerInfo,
  type VoxletLayerOverride,
  type VoxletPlaybackTelemetry,
  type VoxletPoseResult,
  type VoxletRuntimeCapabilities,
  type VoxletTake,
  type VoxletTakeResult,
  type VoxletSpeechBubble,
  type VoxletViewPoseRequest,
  type WasmVoxletEngineInstance,
  type WasmVoxletModule,
} from '@voxlet/protocol';
import { authorEntity, type VoxletWebAuthoringOutput } from './authoring.js';
import { getLiveLayers, inspectTake, inspectView, runtimeCapabilities, setLayerOverride } from './inspection.js';
import { loadBundledVoxletWasm } from './wasmLoader.js';

export interface VoxletStageHandle {
  authorEntity: (request: VoxletAuthorRequest) => VoxletWebAuthoringOutput | null;
  sendPacket: (packet: VoxletHostPacket) => void;
  sendPackets: (packets: VoxletHostPacket[]) => void;
  loadVxcBytes: (bytes: Uint8Array) => void;
  morphToVxcBytes: (bytes: Uint8Array, durationMs?: number, style?: number) => void;
  setPixelUpscale: (upscale: number) => void;
  convertImageToVxc: (imageBytes: Uint8Array, configJson: string) => Uint8Array | null;
  convertMeshToVxc: (glbBytes: Uint8Array, id: string, resolution: number) => Uint8Array | null;
  convertMeshToSurfelVxc: (
    glbBytes: Uint8Array,
    id: string,
    resolution: number,
    outlineEnabled?: boolean,
    retargetPresets?: boolean
  ) => Uint8Array | null;
  getInspectionMeta: () => VoxletInspectionMeta | null;
  /** In back-to-front draw order. Empty for legacy scenes and runtimes. */
  getLiveLayers: (actorId: string) => VoxletLayerInfo[];
  /** Replaces one live edit. Pass null to restore one part, or ("*", null) to restore the actor.
   * Throws on invalid edits or when the requested scene is unavailable. */
  setLayerOverride: (actorId: string, part: string, edit: VoxletLayerOverride | null) => void;
  getPlaybackTelemetry: () => VoxletPlaybackTelemetry | null;
  getActorPose: (actorId: string, surfaceId?: string) => VoxletPoseResult;
  getActorPoseForView: (
    actorId: string,
    surfaceId?: string,
    /** Leave unset to query the camera that actually rendered the completed frame. */
    view?: VoxletViewPoseRequest
  ) => VoxletPoseResult;
  captureTake: (actorId: string, surfaceId?: string) => VoxletTakeResult;
  /** Pauses playback and presents the requested frame without an extra simulation tick. */
  replayTake: (actorId: string, take: VoxletTake, surfaceId?: string) => VoxletTakeResult;
  getRuntimeCapabilities: () => VoxletRuntimeCapabilities;
  resetPoseComparison: () => void;
  getFrameRgba: (frameIndex: number) => Uint8Array | null;
  getFrameParticles: (frameIndex: number) => VoxletFrameParticles | null;
  setInspectActor: (actorId: string) => void;
  pickActorAt: (ndcX: number, ndcY: number, aspect: number) => string | null;
  getSpeechBubbles: () => VoxletSpeechBubble[];
  getCanvasElement: () => HTMLCanvasElement | null;
  /** While paused for export, render into the output pixel bounds, preserving the view aspect. */
  setRenderLoopPaused: (paused: boolean, output?: { width: number; height: number }) => void;
  stepDeterministic: (dtMs: number) => void;
}

export interface VoxletStageProps {
  /** Optional custom WASM glue loader. Omit to use the bundled `@voxlet/web/wasm` module automatically. */
  wasmModuleLoader?: () => Promise<WasmVoxletModule>;
  /** Optional custom URL/source for `voxlet_ffi_bg.wasm`. Omit to auto-resolve the bundled binary. */
  wasmBinaryUrl?: string;
  bundleUrl?: string;
  bundleBytes?: Uint8Array | null;
  /** Optional declarative command packet dispatched once ready (and on reference change). */
  packet?: VoxletHostPacket | null;
  /** Optional ordered batch of command packets dispatched once ready (and on reference change). */
  packets?: VoxletHostPacket[] | null;
  pixelUpscale?: number;
  /** Fixed physical pixel dimensions for a calibrated view, independent of layout and DPR. */
  renderSize?: readonly [number, number];
  /** Display surface particles in their original colors without material lighting. */
  rawSurfelColor?: boolean;
  /** Pin surface detail before applying the total point budget. Omit for automatic sampling. */
  surfelSampling?: { detail: 'full' | 'coarse'; particleBudget: number };
  transparent?: boolean;
  morphOnSwitch?: boolean;
  morphDurationMs?: number;
  morphStyle?: number;
  paused?: boolean;
  interactive?: boolean;
  defaultDragMode?: 'pan' | 'orbit';
  onEvents?: (events: VoxletEngineEvent[]) => void;
  onFpsSample?: (fps: number) => void;
  onError?: (message: string) => void;
  /**
   * Speech bubble rendering mode:
   * - `'auto'` (default): GPU renders crisp 5×7 ASCII bubbles; non-ASCII / CJK / Unicode bubbles automatically render as crisp pixel-styled HTML overlays at the exact projected screen anchor.
   * - `'html'`: Always render bubbles via crisp HTML overlay (full Unicode/CJK/Emoji support).
   * - `'gpu'`: Render bubbles strictly inside the GPU virtual pixel overlay.
   */
  speechBubbles?: 'auto' | 'html' | 'gpu';
  /** Optional fallback element rendered when WebGPU/WASM initialization fails. */
  fallback?: React.ReactNode;
  className?: string;
  style?: React.CSSProperties;
}

// wasm-bindgen also throws string values for rejected runtime requests.
function engineMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const VoxletStage = React.forwardRef<VoxletStageHandle, VoxletStageProps>(
  function VoxletStage(props, ref) {
    const {
      wasmModuleLoader,
      wasmBinaryUrl,
      bundleUrl,
      bundleBytes,
      packet,
      packets,
      pixelUpscale = 2,
      rawSurfelColor = false,
      transparent = false,
      morphOnSwitch = false,
      morphDurationMs = 650,
      morphStyle = 0,
      paused = false,
      interactive = true,
      defaultDragMode = 'pan',
      onEvents,
      onFpsSample,
      onError,
      speechBubbles = 'auto',
      fallback,
      className,
      style,
    } = props;

    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const engineRef = useRef<WasmVoxletEngineInstance | null>(null);
    const moduleRef = useRef<WasmVoxletModule | null>(null);
    const pendingPacketsRef = useRef<VoxletHostPacket[]>([]);
    const [initError, setInitError] = useState<string | null>(null);
    const [hasLiveLayers, setHasLiveLayers] = useState(false);
    const [htmlBubbles, setHtmlBubbles] = useState<VoxletSpeechBubble[]>([]);
    const lastHtmlBubblesSigRef = useRef<string>('');
    const speechBubblesModeRef = useRef(speechBubbles);
    speechBubblesModeRef.current = speechBubbles;
    const pausedRef = useRef(paused);
    pausedRef.current = paused;
    const renderLoopPausedRef = useRef(false);
    const exportSize = useRef<{ width: number; height: number } | undefined>(undefined);
    const renderSize = useRef(props.renderSize);
    renderSize.current = props.renderSize;
    const resizeCanvas = () => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const target = exportSize.current;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const [w, h] = renderSize.current ?? [
        Math.max(64, Math.floor(canvas.clientWidth * dpr)),
        Math.max(64, Math.floor(canvas.clientHeight * dpr)),
      ];
      const scale = target ? Math.min(target.width / w, target.height / h) : 1;
      const width = Math.max(16, Math.round(w * scale));
      const height = Math.max(16, Math.round(h * scale));
      if (canvas.width === width && canvas.height === height) return;
      canvas.width = width;
      canvas.height = height;
      engineRef.current?.resize(width, height);
    };
    const pixelUpscaleRef = useRef(pixelUpscale);
    pixelUpscaleRef.current = pixelUpscale;
    const rawSurfelColorRef = useRef(rawSurfelColor);
    rawSurfelColorRef.current = rawSurfelColor;
    const morphOnSwitchRef = useRef(morphOnSwitch);
    morphOnSwitchRef.current = morphOnSwitch;
    const morphDurationMsRef = useRef(morphDurationMs);
    morphDurationMsRef.current = morphDurationMs;
    const morphStyleRef = useRef(morphStyle);
    morphStyleRef.current = morphStyle;
    const onEventsRef = useRef(onEvents);
    onEventsRef.current = onEvents;
    const onErrorRef = useRef(onError);
    onErrorRef.current = onError;
    const hasLoadedOnceRef = useRef(false);
    const lastLoadedUrlRef = useRef<string | undefined>(undefined);
    const lastLoadedBytesRef = useRef<Uint8Array | null | undefined>(undefined);
    const sourceRef = useRef({ bundleUrl, bundleBytes, surfelSampling: props.surfelSampling });
    sourceRef.current = { bundleUrl, bundleBytes, surfelSampling: props.surfelSampling };
    const pendingLoadRef = useRef<AbortController | null>(null);

    const flushPendingPackets = (engine: WasmVoxletEngineInstance) => {
      if (pendingPacketsRef.current.length === 0) return;
      const queued = pendingPacketsRef.current.splice(0, pendingPacketsRef.current.length);
      for (const pkt of queued) {
        try {
          engine.sendPacket(encodeVoxletPacket(pkt));
        } catch (err) {
          onErrorRef.current?.(engineMessage(err));
        }
      }
    };

    const sendPacket = (pkt: VoxletHostPacket) => {
      const engine = engineRef.current;
      if (pkt.cmd === 'seekActorTimeMs' && pendingLoadRef.current) {
        onErrorRef.current?.('An exact seek requires a loaded scene');
        return;
      }
      if (!engine) {
        if (pendingPacketsRef.current.length >= 256) {
          pendingPacketsRef.current.shift();
        }
        pendingPacketsRef.current.push(pkt);
        return;
      }
      try {
        engine.sendPacket(encodeVoxletPacket(pkt));
      } catch (err) {
        onErrorRef.current?.(engineMessage(err));
      }
    };

    const sendPackets = (batch: VoxletHostPacket[]) => {
      for (const pkt of batch) {
        sendPacket(pkt);
      }
    };

    const getInspectionMeta = (): VoxletInspectionMeta | null => {
      if (pendingLoadRef.current) return null;
      const raw = engineRef.current?.getInspectionMetaJson?.();
      if (!raw || raw === '{}') return null;
      try {
        return JSON.parse(raw) as VoxletInspectionMeta;
      } catch {
        return null;
      }
    };

    const finishLoad = (engine: WasmVoxletEngineInstance, bytes?: Uint8Array | null, url?: string) => {
      pendingLoadRef.current?.abort();
      pendingLoadRef.current = null;
      setInitError(null);
      setHasLiveLayers(Boolean(engine.getLiveLayersJson && getInspectionMeta()?.actors?.some(a => a.layerCanvas)));
      hasLoadedOnceRef.current = true;
      lastLoadedUrlRef.current = bytes ? undefined : url;
      lastLoadedBytesRef.current = bytes;
      flushPendingPackets(engine);
    };

    // A slow initial URL must not replace a later prop change or direct import.
    const loadSource = async (engine: WasmVoxletEngineInstance) => {
      const replacedPending = pendingLoadRef.current !== null;
      pendingLoadRef.current?.abort();
      const request = new AbortController();
      pendingLoadRef.current = request;
      const { bundleUrl: url, bundleBytes: bytes } = sourceRef.current;
      const superseded = () => request.signal.aborted || engineRef.current !== engine ||
        sourceRef.current.bundleBytes !== bytes || sourceRef.current.bundleUrl !== url;
      try {
        let data = bytes;
        if (!data && url && (replacedPending || url !== lastLoadedUrlRef.current)) {
          const response = await fetch(url, { signal: request.signal });
          if (!response.ok) throw new Error(`HTTP ${response.status} loading ${url}`);
          data = new Uint8Array(await response.arrayBuffer());
        }
        if (superseded()) return;
        const sampling = sourceRef.current.surfelSampling;
        if (sampling && !engine.setSurfelSampling) throw Error('This runtime cannot lock surface sampling');
        if (sampling && (!Number.isInteger(sampling.particleBudget) ||
            sampling.particleBudget <= 0 || sampling.particleBudget > 0xffffffff)) {
          throw Error('Invalid surface point budget');
        }
        engine.setSurfelSampling?.(sampling?.detail, sampling?.particleBudget);
        if (data && (replacedPending || data !== lastLoadedBytesRef.current)) {
          if (hasLoadedOnceRef.current && morphOnSwitchRef.current && engine.morphToVxc) {
            engine.morphToVxc(data, morphDurationMsRef.current, morphStyleRef.current);
          } else {
            engine.loadVxc(data);
          }
          finishLoad(engine, bytes, url);
        } else {
          flushPendingPackets(engine);
        }
      } catch (err) {
        if (superseded()) return;
        const message = engineMessage(err);
        setInitError(message);
        onErrorRef.current?.(message);
      } finally {
        if (pendingLoadRef.current === request) pendingLoadRef.current = null;
      }
    };

    const loaded = () => pendingLoadRef.current ? null : engineRef.current;

    useImperativeHandle(ref, () => ({
      sendPacket,
      sendPackets,
      loadVxcBytes: (bytes: Uint8Array) => {
        try {
          const engine = engineRef.current;
          if (!engine) return;
          engine.loadVxc(bytes);
          finishLoad(engine, bytes);
        } catch (err) {
          onError?.(engineMessage(err));
        }
      },
      morphToVxcBytes: (bytes: Uint8Array, durationMs?: number, style?: number) => {
        try {
          const engine = engineRef.current;
          if (!engine) return;
          if (engine.morphToVxc) {
            engine.morphToVxc(
              bytes,
              durationMs ?? morphDurationMsRef.current ?? 650,
              style ?? morphStyleRef.current ?? 0
            );
          } else {
            engine.loadVxc(bytes);
          }
          finishLoad(engine, bytes);
        } catch (err) {
          onError?.(engineMessage(err));
        }
      },
      setPixelUpscale: (upscale: number) => {
        try {
          engineRef.current?.setPixelUpscale?.(upscale);
          sendPacket({ cmd: 'setPixelUpscale', upscale });
        } catch (err) {
          onError?.(engineMessage(err));
        }
      },
      authorEntity: (request: VoxletAuthorRequest) => {
        if (!moduleRef.current?.authorEntity) return null;
        try {
          return authorEntity(moduleRef.current, request);
        } catch (err) {
          onError?.(err instanceof Error ? err.message : String(err));
          return null;
        }
      },
      convertImageToVxc: (imageBytes: Uint8Array, configJson: string) => {
        const fn = moduleRef.current?.convertImageToVxc;
        if (typeof fn !== 'function') return null;
        try {
          return fn(imageBytes, configJson);
        } catch (err) {
          onError?.(engineMessage(err));
          return null;
        }
      },
      convertMeshToVxc: (glbBytes: Uint8Array, id: string, resolution: number) => {
        const fn = moduleRef.current?.convertMeshToVxc;
        if (typeof fn !== 'function') return null;
        try {
          return fn(glbBytes, id, resolution);
        } catch (err) {
          onError?.(engineMessage(err));
          return null;
        }
      },
      convertMeshToSurfelVxc: (
        glbBytes: Uint8Array,
        id: string,
        resolution: number,
        outlineEnabled = false,
        retargetPresets = false
      ) => {
        const fn = moduleRef.current?.convertMeshToSurfelVxc;
        if (typeof fn !== 'function') return null;
        try {
          return fn(glbBytes, id, resolution, outlineEnabled, retargetPresets);
        } catch (err) {
          onError?.(engineMessage(err));
          return null;
        }
      },
      getInspectionMeta,
      getLiveLayers: actorId => getLiveLayers(loaded(), actorId),
      setLayerOverride: (actorId, part, edit) => setLayerOverride(loaded(), actorId, part, edit),
      getPlaybackTelemetry: () => {
        if (pendingLoadRef.current) return null;
        const raw = engineRef.current?.getPlaybackTelemetryJson?.();
        if (!raw || raw === '{}') return null;
        try {
          return JSON.parse(raw) as VoxletPlaybackTelemetry;
        } catch {
          return null;
        }
      },
      getActorPose: (actorId: string, surfaceId = ''): VoxletPoseResult => {
        const engine = engineRef.current;
        if (!engine || pendingLoadRef.current) return { ok: false, reason: 'noScene' };
        if (!engine.getActorPoseJson) return { ok: false, reason: 'unsupported' };
        try {
          const pose = JSON.parse(engine.getActorPoseJson(actorId, surfaceId)) as VoxletPoseResult;
          if (typeof pose.ok !== 'boolean') return { ok: false, reason: 'invalidResponse' };
          if (pose.ok && (pose.actorId !== actorId || pose.surfaceId !== surfaceId)) {
            return { ok: false, reason: 'staleSample' };
          }
          return pose;
        } catch {
          return { ok: false, reason: 'invalidResponse' };
        }
      },
      getActorPoseForView: (actorId, surfaceId = '', view) => inspectView(loaded(), actorId, surfaceId, view),
      captureTake: (actorId, surfaceId = '') => inspectTake(loaded(), actorId, surfaceId),
      replayTake: (actorId, take, surfaceId = '') => inspectTake(loaded(), actorId, surfaceId, take),
      getRuntimeCapabilities: () => runtimeCapabilities(engineRef.current, moduleRef.current),
      resetPoseComparison: () => engineRef.current?.resetPoseComparison?.(),
      getFrameRgba: (frameIndex: number) => {
        if (pendingLoadRef.current) return null;
        try {
          return engineRef.current?.getFrameRgba?.(frameIndex) ?? null;
        } catch {
          return null;
        }
      },
      getFrameParticles: (frameIndex: number) => {
        if (pendingLoadRef.current) return null;
        const raw = engineRef.current?.getFrameParticlesJson?.(frameIndex);
        if (!raw || raw === 'null') return null;
        try {
          return JSON.parse(raw) as VoxletFrameParticles;
        } catch {
          return null;
        }
      },
      setInspectActor: (actorId: string) => {
        try {
          engineRef.current?.setInspectActor?.(actorId);
        } catch (err) {
          onError?.(engineMessage(err));
        }
      },
      pickActorAt: (ndcX: number, ndcY: number, aspect: number) => {
        try {
          return engineRef.current?.pickActorAt?.(ndcX, ndcY, aspect) ?? null;
        } catch {
          return null;
        }
      },
      getSpeechBubbles: () => {
        const raw = engineRef.current?.getSpeechBubblesJson?.();
        if (!raw || raw === '[]') return [];
        try {
          const parsed = JSON.parse(raw);
          return Array.isArray(parsed) ? (parsed as VoxletSpeechBubble[]) : [];
        } catch {
          return [];
        }
      },
      getCanvasElement: () => canvasRef.current,
      setRenderLoopPaused: (nextPaused, output) => {
        exportSize.current = nextPaused ? output : undefined;
        renderLoopPausedRef.current = nextPaused;
        resizeCanvas();
      },
      stepDeterministic: (dtMs: number) => {
        const engine = engineRef.current;
        if (!engine) return;
        try {
          const evJson =
            typeof engine.stepDeterministic === 'function'
              ? engine.stepDeterministic(dtMs)
              : engine.stepAndRender?.(dtMs);
          if (evJson && onEventsRef.current) {
            const parsed = decodeVoxletEvents(evJson);
            if (parsed.length > 0) onEventsRef.current(parsed);
          }
        } catch (err) {
          onError?.(engineMessage(err));
        }
      },
    }));

    useEffect(() => {
      sendPacket({ cmd: 'setPaused', paused });
    }, [paused]);

    useEffect(() => {
      engineRef.current?.setPixelUpscale?.(pixelUpscale);
      sendPacket({ cmd: 'setPixelUpscale', upscale: pixelUpscale });
    }, [pixelUpscale]);

    useEffect(() => {
      engineRef.current?.setRawSurfelColor?.(rawSurfelColor);
    }, [rawSurfelColor]);

    useEffect(() => {
      if (!transparent && !engineRef.current) return;
      sendPacket({
        cmd: 'setRenderStyle',
        transparent_bg: transparent,
        parallax_strength: 0,
        dof_strength: 0,
        sprite_lighting: 0,
      });
    }, [transparent]);

    useEffect(() => {
      if (packet) sendPacket(packet);
    }, [packet]);

    useEffect(() => {
      if (packets && packets.length > 0) sendPackets(packets);
    }, [packets]);

    useEffect(() => {
      let cancelled = false;
      let rafId = 0;

      (async () => {
        const canvas = canvasRef.current;
        if (!canvas) return;
        try {
          const loader = wasmModuleLoader ?? loadBundledVoxletWasm;
          const mod = await loader();
          if (mod.default) {
            await (wasmBinaryUrl !== undefined ? mod.default(wasmBinaryUrl) : mod.default());
          }
          if (cancelled) return;
          moduleRef.current = mod;

          resizeCanvas();

          const engine = await mod.WasmVoxletEngine.createOnCanvas(canvas, pixelUpscaleRef.current);
          if (cancelled) {
            engine.free?.();
            return;
          }
          setInitError(null);
          engineRef.current = engine;

          engine.setRawSurfelColor?.(rawSurfelColorRef.current);
          await loadSource(engine);
          if (cancelled) return;

          let lastMs = performance.now();
          let fpsAccum = 0;
          let fpsFrames = 0;

          const tick = (nowMs: number) => {
            if (cancelled) return;
            if (renderLoopPausedRef.current || pendingLoadRef.current) {
              lastMs = nowMs;
              rafId = requestAnimationFrame(tick);
              return;
            }
            const rawDtMs = nowMs - lastMs;
            const simDtMs = Math.min(50, Math.max(1, rawDtMs));
            lastMs = nowMs;
            fpsFrames += 1;
            fpsAccum += Math.max(0.1, rawDtMs);
            if (fpsAccum >= 500) {
              onFpsSample?.(Math.round((fpsFrames * 1000) / fpsAccum));
              fpsFrames = 0;
              fpsAccum = 0;
            }

            try {
              const evJson = engine.stepAndRender(simDtMs);
              if (evJson && onEventsRef.current) {
                const parsed = decodeVoxletEvents(evJson);
                if (parsed.length > 0) onEventsRef.current(parsed);
              }
              const bubbleMode = speechBubblesModeRef.current;
              if (bubbleMode !== 'gpu' && engine.getSpeechBubblesJson) {
                const rawBubbles = engine.getSpeechBubblesJson();
                if (!rawBubbles || rawBubbles === '[]') {
                  if (lastHtmlBubblesSigRef.current !== '') {
                    lastHtmlBubblesSigRef.current = '';
                    setHtmlBubbles([]);
                  }
                } else {
                  const list = JSON.parse(rawBubbles) as VoxletSpeechBubble[];
                  const active =
                    bubbleMode === 'html'
                      ? list
                      : list.filter((b) => b.has_non_ascii || /[^\x00-\x7F]/.test(b.text));
                  const sig = active
                    .map(
                      (b) =>
                        `${b.actor_id}|${b.text}|${b.emoji ?? ''}|${Math.round((b.screen_x ?? 0.5) * 200)}|${Math.round((b.screen_y ?? 0.25) * 200)}`
                    )
                    .join(';');
                  if (sig !== lastHtmlBubblesSigRef.current) {
                    lastHtmlBubblesSigRef.current = sig;
                    setHtmlBubbles(active);
                  }
                }
              }
            } catch (err) {
              onErrorRef.current?.(engineMessage(err));
              return;
            }
            rafId = requestAnimationFrame(tick);
          };
          rafId = requestAnimationFrame(tick);
        } catch (err) {
          if (!cancelled) {
            const message = engineMessage(err) || 'Voxlet WebGPU initialization failed';
            setInitError(message);
            onErrorRef.current?.(message);
          }
        }
      })();

      return () => {
        cancelled = true;
        pendingLoadRef.current?.abort();
        pendingLoadRef.current = null;
        renderLoopPausedRef.current = false;
        if (rafId) cancelAnimationFrame(rafId);
        engineRef.current?.free?.();
        engineRef.current = null;
        hasLoadedOnceRef.current = false;
        lastLoadedUrlRef.current = undefined;
        lastLoadedBytesRef.current = undefined;
      };
    }, []);

    useEffect(() => {
      if (engineRef.current) void loadSource(engineRef.current);
    }, [bundleUrl, bundleBytes, props.surfelSampling?.detail, props.surfelSampling?.particleBudget]);

    useEffect(() => {
      resizeCanvas();
      const canvas = canvasRef.current;
      if (!canvas || typeof ResizeObserver === 'undefined') return;
      const obs = new ResizeObserver(() => {
        if (!exportSize.current) resizeCanvas();
      });
      obs.observe(canvas);
      return () => obs.disconnect();
    }, [props.renderSize?.[0], props.renderSize?.[1]]);

    const draggingRef = useRef<{ active: boolean; x: number; y: number; orbit: boolean }>({
      active: false,
      x: 0,
      y: 0,
      orbit: false,
    });

    if (initError && fallback !== undefined) {
      return <>{fallback}</>;
    }

    return (
      <div
        className={className}
        style={{
          position: 'relative',
          width: '100%',
          height: '100%',
          background: transparent ? 'transparent' : undefined,
          ...style,
        }}
      >
        <canvas
          ref={canvasRef}
          style={{
            width: '100%',
            height: '100%',
            display: 'block',
            imageRendering: style?.imageRendering ?? (hasLiveLayers ? 'auto' : 'pixelated'),
            background: transparent ? 'transparent' : undefined,
            cursor: interactive ? 'grab' : 'default',
            touchAction: 'none',
          }}
          onContextMenu={(e) => e.preventDefault()}
          onPointerDown={(e) => {
            if (!interactive) return;
            const altToggle = e.shiftKey || e.button === 2;
            const orbit = defaultDragMode === 'orbit' ? !altToggle : altToggle;
            draggingRef.current = {
              active: true,
              x: e.clientX,
              y: e.clientY,
              orbit,
            };
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onPointerMove={(e) => {
            if (!interactive || !draggingRef.current.active) return;
            const dx = e.clientX - draggingRef.current.x;
            const dy = e.clientY - draggingRef.current.y;
            draggingRef.current.x = e.clientX;
            draggingRef.current.y = e.clientY;
            if (draggingRef.current.orbit) {
              sendPacket({ cmd: 'orbitCamera', dyaw: dx * 0.006, dpitch: dy * 0.005 });
            } else {
              sendPacket({ cmd: 'panCamera', dx: -dx * 0.18, dy: dy * 0.18 });
            }
          }}
          onPointerUp={() => {
            draggingRef.current.active = false;
          }}
          onWheel={(e) => {
            if (!interactive) return;
            e.preventDefault();
            const factor = e.deltaY > 0 ? 1.08 : 0.92;
            sendPacket({ cmd: 'zoomCamera', factor });
          }}
        />
        {htmlBubbles.length > 0 && (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              pointerEvents: 'none',
              overflow: 'hidden',
              zIndex: 20,
            }}
          >
            {htmlBubbles.map((b) => (
              <div
                key={b.actor_id}
                style={{
                  position: 'absolute',
                  left: `${((b.screen_x ?? 0.5) * 100).toFixed(2)}%`,
                  top: `${((b.screen_y ?? 0.25) * 100).toFixed(2)}%`,
                  transform: 'translate(-50%, calc(-100% - 8px))',
                  maxWidth: '72%',
                  padding: '4px 8px',
                  borderRadius: 4,
                  background: '#fcf6e4',
                  color: '#241e26',
                  border: '2px solid #221c24',
                  boxShadow: '0 2px 0 rgba(34,28,36,0.28)',
                  fontFamily:
                    'ui-monospace, SFMono-Regular, Menlo, Monaco, "PingFang SC", "Microsoft YaHei", sans-serif',
                  fontSize: 12,
                  fontWeight: 600,
                  lineHeight: 1.35,
                  whiteSpace: 'pre-wrap',
                  wordBreak: 'break-word',
                  textAlign: 'center',
                }}
              >
                {b.emoji ? `${b.emoji} ` : ''}
                {b.text}
              </div>
            ))}
          </div>
        )}
      </div>
    );
  }
);
