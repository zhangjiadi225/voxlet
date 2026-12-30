import React, { useEffect, useImperativeHandle, useRef, useState } from 'react';
import {
  decodeVoxletEvents,
  encodeVoxletPacket,
  type VoxletActorJoints,
  type VoxletActorOverrides,
  type VoxletAuthorRequest,
  type VoxletController,
  type VoxletEffectCommand,
  type VoxletEngineEvent,
  type VoxletFrameParticles,
  type VoxletHostPacket,
  type VoxletInspectionMeta,
  type VoxletLayerInfo,
  type VoxletLayerOverride,
  type VoxletLiveLayerPick,
  type VoxletLiveLayerRegions,
  type VoxletObservedFrame,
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
import { actorJoints, getLiveLayers, inspectionMeta, inspectTake, inspectView, liveLayerHitRegions, pickActorAt, pickLiveLayerAt, runtimeCapabilities, setLayerOverride } from './inspection.js';
import { loadBundledVoxletWasm } from './wasmLoader.js';
import { stepObserved, type VoxletComposeEffects } from './frame.js';
import { createVoxletController } from './control.js';
import { FrameCadence } from './frameCadence.js';
import { StageSource } from './stageSource.js';
import { sendEffectCommand, type VoxletEffects } from './effects.js';

/** Scene data plus the mean interval between successful foreground render ticks.
 * Submitted surfels count instances. The memory estimate excludes browser/driver overhead. */
export interface VoxletStagePerformance {
  loadGeneration: number;
  residentSurfels: number;
  submittedSurfels: number | null;
  estimatedGpuBytes: number;
  fps: number | null;
  frameIntervalMs: number | null;
}

export interface VoxletStageHandle extends VoxletController {
  sendEffectCommand: (command: VoxletEffectCommand) => void;
  /** One ordered instance batch for the next frame, in logical viewport coordinates. */
  setViewEffects: (batch: VoxletEffects | null) => void;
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
  /** Read all explicit actor edits without selecting, sampling or advancing any actor. */
  getActorOverrides?: () => VoxletActorOverrides | null;
  /** In back-to-front draw order. Empty for legacy scenes and runtimes. */
  getLiveLayers: (actorId: string) => VoxletLayerInfo[];
  /** Replaces one live edit. Pass null to restore one part, or ("*", null) to restore the actor.
   * Throws on invalid edits or when the requested scene is unavailable. */
  setLayerOverride: (actorId: string, part: string, edit: VoxletLayerOverride | null) => void;
  getPlaybackTelemetry: () => VoxletPlaybackTelemetry | null;
  getPerformance: () => VoxletStagePerformance | null;
  /** Last completed world pose. Returns null after invalidation until the next frame. */
  getActorJoints: (actorId: string) => VoxletActorJoints | null;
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
  /** Coarse actor bounds. Exclude live layers when falling back after a transparent pixel. */
  pickActorAt: (ndcX: number, ndcY: number, aspect: number, options?: { excludeLiveLayers?: boolean }) => string | null;
  /** Topmost visible live layer under normalized device coordinates (left/top = -1/+1). */
  pickLiveLayerAt: (ndcX: number, ndcY: number) => VoxletLiveLayerPick;
  /** Exact visible spans around a cursor, normalized to the full canvas. */
  liveLayerHitRegions: (ndcX: number, ndcY: number) => VoxletLiveLayerRegions;
  getSpeechBubbles: () => VoxletSpeechBubble[];
  getCanvasElement: () => HTMLCanvasElement | null;
  /** While paused for export, render into the output pixel bounds, preserving the view aspect. */
  setRenderLoopPaused: (paused: boolean, output?: { width: number; height: number }) => void;
  stepDeterministic: (dtMs: number) => void;
  stepObserved: (dtMs: number, compose?: VoxletComposeEffects) => VoxletObservedFrame | null;
}

export interface VoxletStageProps {
  /** Optional custom WASM glue loader. Omit to use this package's bundled module. */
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
  /** Successfully decoded declarative source. Treat the shared bytes as immutable. */
  onSourceLoaded?: (bytes: Uint8Array) => void;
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

function readSpeechBubbles(engine: WasmVoxletEngineInstance | null): VoxletSpeechBubble[] {
  const raw = engine?.getSpeechBubblesJson?.();
  if (!raw || raw === '[]') return [];
  try {
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function stageStyle(transparent: boolean): VoxletHostPacket {
  return {
    cmd: 'setRenderStyle',
    transparent_bg: transparent,
    parallax_strength: 0,
    dof_strength: 0,
    sprite_lighting: 0,
  };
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
    const [initError, setInitError] = useState<string | null>(null);
    const [hasLiveLayers, setHasLiveLayers] = useState(false);
    const [htmlBubbles, setHtmlBubbles] = useState<VoxletSpeechBubble[]>([]);
    const lastHtmlBubblesSigRef = useRef<string>('');
    const speechBubblesModeRef = useRef(speechBubbles);
    speechBubblesModeRef.current = speechBubbles;
    const pausedRef = useRef(paused);
    pausedRef.current = paused;
    const renderLoopPausedRef = useRef(false);
    const [cadence] = useState(() => new FrameCadence());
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
    const transparentRef = useRef(transparent);
    transparentRef.current = transparent;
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
    const onSourceLoadedRef = useRef(props.onSourceLoaded);
    onSourceLoadedRef.current = props.onSourceLoaded;
    const input = bundleBytes ?? (bundleUrl || null);
    const source = React.useMemo(() => new StageSource(input), [input]);
    const sourceRef = useRef({ source, sampling: props.surfelSampling });
    // Commit the selection before exposing the handle to a parent's layout
    // effects. A discarded render must not cancel a download or move packets.
    React.useLayoutEffect(() => {
      const previous = sourceRef.current.source;
      if (previous !== source) previous.reset(hasLoadedOnceRef.current ? undefined : source);
      sourceRef.current = { source, sampling: props.surfelSampling };
    }, [source, props.surfelSampling]);
    const loaded = () => sourceRef.current.source.ready ? engineRef.current : null;
    // Both automatic and manually stepped frames own the displayed anchors.
    const syncHtmlBubbles = (engine: WasmVoxletEngineInstance | null) => {
      const mode = speechBubblesModeRef.current;
      const list = mode === 'gpu' ? [] : readSpeechBubbles(engine);
      const active = mode === 'auto' && list.length
        ? list.filter(b => b.has_non_ascii || /[^\x00-\x7F]/.test(b.text))
        : list;
      const sig = active.length ? active.map(b =>
        `${b.actor_id}|${b.text}|${b.emoji ?? ''}|${Math.round((b.screen_x ?? 0.5) * 200)}|${Math.round((b.screen_y ?? 0.25) * 200)}`
      ).join(';') : '';
      if (sig !== lastHtmlBubblesSigRef.current) {
        lastHtmlBubblesSigRef.current = sig;
        setHtmlBubbles(active);
      }
    };
    useEffect(() => {
      syncHtmlBubbles(loaded());
    }, [source, speechBubbles]);

    const deliver = (engine: WasmVoxletEngineInstance, pkt: VoxletHostPacket) => {
      try {
        engine.sendPacket(encodeVoxletPacket(pkt));
      } catch (err) {
        onErrorRef.current?.(engineMessage(err));
      }
    };

    // A prop packet belongs to the selected source, including during initial
    // download. Imperative runtime edits require an already installed scene.
    const routePacket = (pkt: VoxletHostPacket, declarative: boolean) => {
      const engine = loaded();
      if (engine) return deliver(engine, pkt);
      if (!declarative && (
        pkt.cmd === 'spawnActor' || pkt.cmd === 'despawnActor' || pkt.cmd === 'setActorTransform' ||
        pkt.cmd === 'resetActorTransform' || pkt.cmd === 'playActorSequence' ||
        pkt.cmd === 'setActorPoseLayer' || pkt.cmd === 'setActorPoseLayers' ||
        pkt.cmd === 'setActorJointSprings' || pkt.cmd === 'setClipMarkers'
      )) {
        onErrorRef.current?.('Runtime commands require a loaded scene');
        return;
      }
      if (!declarative && (pkt.cmd === 'seekActorTimeMs' || pkt.cmd === 'seekTimeline') && engineRef.current) {
        onErrorRef.current?.('An exact seek requires a loaded scene');
        return;
      }
      if (!sourceRef.current.source.defer(pkt, declarative) && !declarative) {
        onErrorRef.current?.('Scene load failed');
      }
    };

    const getInspectionMeta = () => inspectionMeta(loaded());

    const sendPacket = (pkt: VoxletHostPacket) => routePacket(pkt, false);
    const sendPackets = (batch: VoxletHostPacket[]) => {
      for (const pkt of batch) sendPacket(pkt);
    };

    const applyUpscale = (engine: WasmVoxletEngineInstance, upscale: number) => {
      if (engine.setPixelUpscale) engine.setPixelUpscale(upscale);
      else deliver(engine, { cmd: 'setPixelUpscale', upscale });
    };

    const finishLoad = (engine: WasmVoxletEngineInstance, direct = false) => {
      cadence.reset();
      applyUpscale(engine, pixelUpscaleRef.current);
      if (transparentRef.current) deliver(engine, stageStyle(true));
      const initial = sourceRef.current.source.finish(pausedRef.current, direct);
      if (direct) {
        syncHtmlBubbles(null);
        setInitError(null);
      }
      setHasLiveLayers(Boolean(engine.getLiveLayersJson && getInspectionMeta()?.actors?.some(a => a.layerCanvas)));
      hasLoadedOnceRef.current = true;
      for (const pkt of initial) deliver(engine, pkt);
    };

    const loadSource = async (engine: WasmVoxletEngineInstance) => {
      const { source: selected, sampling } = sourceRef.current;
      const current = () => engineRef.current === engine && sourceRef.current.source === selected;
      try {
        const ready = await selected.load(data => {
          if (!current()) return;
          if (sampling && !engine.setSurfelSampling) throw Error('This runtime cannot lock surface sampling');
          if (sampling && (!Number.isInteger(sampling.particleBudget) ||
              sampling.particleBudget <= 0 || sampling.particleBudget > 0xffffffff)) {
            throw Error('Invalid surface point budget');
          }
          engine.setSurfelSampling?.(sampling?.detail, sampling?.particleBudget);
          if (!data) return;
          if (hasLoadedOnceRef.current && morphOnSwitchRef.current && engine.morphToVxc) {
            engine.morphToVxc(data, morphDurationMsRef.current, morphStyleRef.current);
          } else {
            engine.loadVxc(data);
          }
          finishLoad(engine);
          onSourceLoadedRef.current?.(data);
        }, packet, packets);
        if (ready && current()) setInitError(null);
      } catch (err) {
        if (!current()) return;
        const message = engineMessage(err);
        setInitError(message);
        onErrorRef.current?.(message);
      }
    };

    useImperativeHandle(ref, (): VoxletStageHandle => ({
      sendPacket,
      sendPackets,
      observeActors: (options) => {
        const engine = loaded();
        return engine ? createVoxletController(engine).observeActors(options) : { ok: false, reason: 'noScene' };
      },
      checkActions: (cursor, packets) => {
        const engine = loaded();
        return engine ? createVoxletController(engine).checkActions(cursor, packets) : { ok: false, reason: 'noScene' };
      },
      act: (cursor, packets) => {
        const engine = loaded();
        return engine ? createVoxletController(engine).act(cursor, packets) : { ok: false, reason: 'noScene' };
      },
      setViewEffects: (batch) => {
        const engine = loaded();
        if (!engine) return;
        if (batch) batch.submit(engine);
        else engine.setViewEffects?.(new Float32Array(0));
      },
      sendEffectCommand: (command) => {
        const engine = loaded();
        if (!engine) throw new Error('Effects require a loaded scene');
        sendEffectCommand(engine, command);
      },
      loadVxcBytes: (bytes: Uint8Array) => {
        try {
          const engine = engineRef.current;
          if (!engine) return;
          engine.loadVxc(bytes);
          finishLoad(engine, true);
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
          finishLoad(engine, true);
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
      getActorOverrides: () => {
        const raw = loaded()?.getActorOverridesJson?.();
        if (!raw || raw === '{}') return null;
        return JSON.parse(raw) as VoxletActorOverrides;
      },
      getLiveLayers: actorId => getLiveLayers(loaded(), actorId),
      setLayerOverride: (actorId, part, edit) => setLayerOverride(loaded(), actorId, part, edit),
      getPerformance: () => {
        const raw = loaded()?.getPerformanceJson?.();
        if (!raw) return null;
        const frameIntervalMs = cadence.meanMs;
        return { ...JSON.parse(raw), frameIntervalMs, fps: frameIntervalMs ? 1000 / frameIntervalMs : null };
      },
      getPlaybackTelemetry: () => {
        const raw = loaded()?.getPlaybackTelemetryJson?.();
        if (!raw || raw === '{}') return null;
        try {
          return JSON.parse(raw) as VoxletPlaybackTelemetry;
        } catch {
          return null;
        }
      },
      getActorJoints: actorId => actorJoints(loaded(), actorId),
      getActorPose: (actorId: string, surfaceId = ''): VoxletPoseResult => {
        const engine = loaded();
        if (!engine) return { ok: false, reason: 'noScene' };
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
      resetPoseComparison: () => loaded()?.resetPoseComparison?.(),
      getFrameRgba: (frameIndex: number) => {
        try {
          return loaded()?.getFrameRgba?.(frameIndex) ?? null;
        } catch {
          return null;
        }
      },
      getFrameParticles: (frameIndex: number) => {
        const raw = loaded()?.getFrameParticlesJson?.(frameIndex);
        if (!raw || raw === 'null') return null;
        try {
          return JSON.parse(raw) as VoxletFrameParticles;
        } catch {
          return null;
        }
      },
      setInspectActor: (actorId: string) => {
        try {
          loaded()?.setInspectActor?.(actorId);
        } catch (err) {
          onError?.(engineMessage(err));
        }
      },
      pickLiveLayerAt: (ndcX, ndcY) => pickLiveLayerAt(loaded(), ndcX, ndcY),
      liveLayerHitRegions: (ndcX, ndcY) => liveLayerHitRegions(loaded(), ndcX, ndcY),
      pickActorAt: (ndcX, ndcY, aspect, options) => pickActorAt(loaded(), ndcX, ndcY, aspect, options),
      getSpeechBubbles: () => readSpeechBubbles(loaded()),
      getCanvasElement: () => canvasRef.current,
      setRenderLoopPaused: (nextPaused, output) => {
        exportSize.current = nextPaused ? output : undefined;
        cadence.reset();
        renderLoopPausedRef.current = nextPaused;
        resizeCanvas();
      },
      stepObserved: (dtMs, compose) => {
        const engine = loaded();
        if (!engine) return null;
        try {
          const { frame, events } = stepObserved(engine, dtMs, compose);
          if (frame) syncHtmlBubbles(engine);
          if (events.length) onEventsRef.current?.(events);
          return frame;
        } catch (err) {
          onErrorRef.current?.(err instanceof Error ? err.message : String(err));
          return null;
        }
      },
      stepDeterministic: (dtMs: number) => {
        const engine = loaded();
        if (!engine) return;
        try {
          const evJson =
            typeof engine.stepDeterministic === 'function'
              ? engine.stepDeterministic(dtMs)
              : engine.stepAndRender?.(dtMs);
          syncHtmlBubbles(engine);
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
      if (loaded()) sendPacket({ cmd: 'setPaused', paused });
    }, [paused]);

    useEffect(() => {
      const engine = loaded();
      if (engine) applyUpscale(engine, pixelUpscale);
    }, [pixelUpscale]);

    useEffect(() => {
      engineRef.current?.setRawSurfelColor?.(rawSurfelColor);
    }, [rawSurfelColor]);

    useEffect(() => {
      if (loaded()) sendPacket(stageStyle(transparent));
    }, [transparent]);

    useEffect(() => {
      if (packet) routePacket(packet, true);
    }, [packet, source]);

    useEffect(() => {
      for (const pkt of packets ?? []) routePacket(pkt, true);
    }, [packets, source]);

    useEffect(() => {
      let cancelled = false;
      let rafId = 0;
      const resetCadence = () => cadence.reset();
      document.addEventListener('visibilitychange', resetCadence);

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

          const tick = (nowMs: number) => {
            if (cancelled) return;
            if (renderLoopPausedRef.current || !loaded()) {
              lastMs = nowMs;
              rafId = requestAnimationFrame(tick);
              return;
            }
            const rawDtMs = nowMs - lastMs;
            const simDtMs = Math.min(50, Math.max(1, rawDtMs));
            lastMs = nowMs;
            try {
              const evJson = engine.stepAndRender(simDtMs);
              if (document.hidden) cadence.reset();
              else {
                const fps = cadence.sample(nowMs);
                if (fps !== undefined) onFpsSample?.(fps);
              }
              syncHtmlBubbles(engine);
              if (evJson && onEventsRef.current) {
                const parsed = decodeVoxletEvents(evJson);
                if (parsed.length > 0) onEventsRef.current(parsed);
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
        document.removeEventListener('visibilitychange', resetCadence);
        sourceRef.current.source.reset();
        cadence.reset();
        renderLoopPausedRef.current = false;
        if (rafId) cancelAnimationFrame(rafId);
        engineRef.current?.free?.();
        engineRef.current = null;
        hasLoadedOnceRef.current = false;
      };
    }, []);

    useEffect(() => {
      if (engineRef.current) void loadSource(engineRef.current);
    }, [source, props.surfelSampling?.detail, props.surfelSampling?.particleBudget]);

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

    // A replacement may fail after WebGPU has attached. Keep that exact
    // canvas mounted for the next successful load or direct import.
    const showFallback = !!initError && fallback !== undefined;
    if (showFallback && !engineRef.current) return <>{fallback}</>;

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
            visibility: showFallback ? 'hidden' : undefined,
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
          onPointerCancel={() => { draggingRef.current.active = false; }}
          onLostPointerCapture={() => { draggingRef.current.active = false; }}
          onWheel={(e) => {
            if (!interactive) return;
            e.preventDefault();
            const factor = e.deltaY > 0 ? 1.08 : 0.92;
            sendPacket({ cmd: 'zoomCamera', factor });
          }}
        />
        {showFallback && <div style={{ position: 'absolute', inset: 0 }}>{fallback}</div>}
        {!showFallback && htmlBubbles.length > 0 && (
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
