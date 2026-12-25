import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  VoxletAgentState,
  VoxletAgentStateMachineSpec,
  VoxletEngineEvent,
  VoxletFrameParticles,
  VoxletInspectionMeta,
  VoxletPlaybackTelemetry,
  VoxletSpeechBubble,
  VoxletStageHandle,
  VoxletStoryboardEvent,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import { VideoExportModal } from './features/exporter';
import { TopBar, type ViewMode } from './features/header';
import { AssetImporterModal } from './features/importer';
import { InspectorPanel, type CubicBezierCurve } from './features/inspector';
import type { AgentStateMachinePresetId } from './features/inspector/InspectorPanel';
import { MaterialsPanel, type AssetFilter, type AssetViewMode } from './features/materials';
import { TimelineDock, type DockMode } from './features/timeline/TimelineDock';
import { StageViewport } from './features/viewport';
import {
  BUILTIN_ASSETS,
  createConvertedAsset,
  createImportedVxcAsset,
  defaultInspectorTabForCategory,
  formatClipLabel,
  loadFactoryAssets,
  type InspectorTabId,
  type StudioAsset,
} from './registries';
import { assetUrl, BORDER } from './shared';

function pickClipMatching(clips: string[], keywords: string[], fallbackIdx: number): string {
  if (clips.length === 0) return 'idle';
  for (const kw of keywords) {
    const found = clips.find((c) => c.toLowerCase().includes(kw));
    if (found) return found;
  }
  return clips[fallbackIdx % clips.length] ?? clips[0];
}

function buildAgentStateMachineSpec(
  preset: AgentStateMachinePresetId,
  clips: string[],
  defaultState: VoxletAgentState,
  secondaryMotionEnabled: boolean
): VoxletAgentStateMachineSpec {
  const transitionScale = preset === 'expressive' ? 0.72 : preset === 'calm' ? 1.45 : 1.0;
  const boostScale = preset === 'expressive' ? 1.35 : preset === 'calm' ? 0.72 : 1.0;

  const idleClip = pickClipMatching(clips, ['idle', 'stand', 'rest'], 0);
  const codingClip = pickClipMatching(clips, ['cod', 'work', 'type', 'walk'], 1);
  const eatOrTalkClip = pickClipMatching(clips, ['talk', 'eat', 'happy', 'cheer'], 2);
  const poutOrErrClip = pickClipMatching(clips, ['pout', 'err', 'angry', 'turn'], 3);

  const rule = (state: VoxletAgentState, clip_id: string, baseMs: number, baseBoost: number) => ({
    state,
    clip_id,
    transition_ms: Math.round(baseMs * transitionScale),
    motion_boost: Number((baseBoost * boostScale).toFixed(2)),
  });

  const baseSecondary =
    preset === 'expressive'
      ? {
          breathing_amp: 0.55,
          breathing_hz: 0.65,
          sway_amp_rad: 0.055,
          sway_hz: 0.48,
          squash_strength: 0.05,
          blink_interval_ms: 2200,
        }
      : preset === 'calm'
        ? {
            breathing_amp: 0.24,
            breathing_hz: 0.34,
            sway_amp_rad: 0.02,
            sway_hz: 0.22,
            squash_strength: 0.015,
            blink_interval_ms: 4200,
          }
        : {
            breathing_amp: 0.35,
            breathing_hz: 0.45,
            sway_amp_rad: 0.035,
            sway_hz: 0.32,
            squash_strength: 0.03,
            blink_interval_ms: 3000,
          };

  return {
    default_state: defaultState,
    rules: [
      rule('idle', idleClip, 280, 1.0),
      rule('thinking', idleClip, 260, 0.85),
      rule('coding', codingClip, 220, 1.25),
      rule('talking', eatOrTalkClip, 200, 1.2),
      rule('celebrate', eatOrTalkClip, 180, 1.45),
      rule('error', poutOrErrClip, 180, 1.15),
      rule('sleeping', idleClip, 420, 0.55),
    ],
    secondary_motion: secondaryMotionEnabled
      ? baseSecondary
      : {
          ...baseSecondary,
          breathing_amp: 0,
          sway_amp_rad: 0,
          squash_strength: 0,
        },
  };
}

export const App: React.FC = () => {
  const stageRef = useRef<VoxletStageHandle | null>(null);

  // Asset library state (driven by unified assetRegistry)
  const [assets, setAssets] = useState<StudioAsset[]>(BUILTIN_ASSETS);
  const [selectedAssetId, setSelectedAssetId] = useState<string>(BUILTIN_ASSETS[0].id);
  const [assetFilter, setAssetFilter] = useState<AssetFilter>('all');
  const [assetSearch, setAssetSearch] = useState<string>('');
  const [assetViewMode, setAssetViewMode] = useState<AssetViewMode>('grid2');
  const [clipPickerOpen, setClipPickerOpen] = useState<boolean>(false);
  const [importerOpen, setImporterOpen] = useState<boolean>(false);
  const [exporterOpen, setExporterOpen] = useState<boolean>(false);
  const [inspectorTab, setInspectorTab] = useState<InspectorTabId>('motion');
  const [cacheEpoch, setCacheEpoch] = useState(1);
  const [dockMode, setDockMode] = useState<DockMode>('frames');

  const selectedAsset = useMemo(
    () => assets.find((a) => a.id === selectedAssetId) ?? assets[0],
    [assets, selectedAssetId]
  );

  const assetCounts = useMemo(() => {
    const counts: Record<AssetFilter, number> = {
      all: assets.length,
      '2d-sprite': 0,
      '2.5d-layer': 0,
      '3d-voxel': 0,
    };
    for (const a of assets) {
      counts[a.category] = (counts[a.category] ?? 0) + 1;
    }
    return counts;
  }, [assets]);

  const filteredAssets = useMemo(() => {
    const q = assetSearch.trim().toLowerCase();
    return assets.filter((a) => {
      if (assetFilter !== 'all' && a.category !== assetFilter) return false;
      if (!q) return true;
      return (
        a.label.toLowerCase().includes(q) ||
        a.specBadge.toLowerCase().includes(q) ||
        a.notice.toLowerCase().includes(q)
      );
    });
  }, [assets, assetFilter, assetSearch]);

  // Engine & viewport state
  const [viewMode, setViewMode] = useState<ViewMode>('live');
  const [fallbackReason, setFallbackReason] = useState<string | null>(null);
  const [fps, setFps] = useState(60);
  const [paused, setPaused] = useState(false);
  const [nightBlend, setNightBlend] = useState(0);
  const [timeScale, setTimeScale] = useState(1);
  const [activeClipId, setActiveClipId] = useState<string>('idle');
  const [prevClipId, setPrevClipId] = useState<string>('');
  const [statusText, setStatusText] = useState<string>('initializing wgpu...');
  const [inspectionMeta, setInspectionMeta] = useState<VoxletInspectionMeta | null>(null);
  const [telemetry, setTelemetry] = useState<VoxletPlaybackTelemetry | null>(null);
  const [frameParticles, setFrameParticles] = useState<VoxletFrameParticles | null>(null);
  const particlesCacheRef = useRef<Map<number, VoxletFrameParticles>>(new Map());
  const lastTelemetryKeyRef = useRef<string>('');
  const [timelineHeight, setTimelineHeight] = useState<number>(252);

  // Transition / Morph / Curve / Deformer / Camera state
  const [curve, setCurve] = useState<CubicBezierCurve>({ p1x: 0.22, p1y: 1.0, p2x: 0.36, p2y: 1.0 });
  const [durationMs, setDurationMs] = useState<number>(480);
  const [arcStrength, setArcStrength] = useState<number>(0.42);
  const [subframeSmooth, setSubframeSmooth] = useState<boolean>(true);
  const [clipMorph, setClipMorph] = useState<boolean>(true);
  const [morphOnSwitch, setMorphOnSwitch] = useState<boolean>(true);
  const [morphStyle, setMorphStyle] = useState<number>(0);
  const [pixelUpscaleOverride, setPixelUpscaleOverride] = useState<number | null>(null);
  const [playheadT, setPlayheadT] = useState<number>(-1);
  const animTimerRef = useRef<number | null>(null);
  const [deformAmount, setDeformAmount] = useState<number>(0);
  const [effectMode, setEffectMode] = useState<'shatter' | 'implode'>('shatter');
  const [dragMode, setDragMode] = useState<'pan' | 'orbit'>('pan');
  const [tourPlaying, setTourPlaying] = useState<boolean>(false);
  const [activePresetId, setActivePresetId] = useState<string>('sprite_overview');

  // HD-2D Look & Pixel Agent state
  const [transparentBg, setTransparentBg] = useState<boolean>(false);
  const [spriteLighting, setSpriteLighting] = useState<number>(0.5);
  const [parallaxStrength, setParallaxStrength] = useState<number>(0.0);
  const [dofStrength, setDofStrength] = useState<number>(0.0);
  const [agentState, setAgentState] = useState<VoxletAgentState>('idle');
  const [audioLevel, setAudioLevel] = useState<number>(0);
  const [secondaryMotionEnabled, setSecondaryMotionEnabled] = useState<boolean>(true);
  const [lastEmotion, setLastEmotion] = useState<string | null>(null);
  const [stateMachinePreset, setStateMachinePreset] =
    useState<AgentStateMachinePresetId>('standard');
  const [stateMachineActive, setStateMachineActive] = useState<boolean>(false);
  const [localBubble, setLocalBubble] = useState<{ bubble: VoxletSpeechBubble; expiresAt: number } | null>(null);
  const [engineBubble, setEngineBubble] = useState<VoxletSpeechBubble | null>(null);

  // Storyboard director sequence state
  const [storyboard, setStoryboard] = useState<VoxletStoryboardSequence>(() => ({
    id: 'demo_showcase',
    title: 'Demo Showcase',
    fps: 30,
    duration_ms: 4000,
    aspect: 'landscape16x9',
    transparent_bg: false,
    events: [
      {
        time_ms: 0,
        event: { kind: 'play_clip', actor_id: BUILTIN_ASSETS[0].actorId, clip_id: 'idle' },
      },
      {
        time_ms: 800,
        event: { kind: 'agent_state', actor_id: BUILTIN_ASSETS[0].actorId, state: 'talking' },
      },
      {
        time_ms: 900,
        event: {
          kind: 'speech_bubble',
          actor_id: BUILTIN_ASSETS[0].actorId,
          text: 'Hello! Voxlet Studio ready.',
          emoji: '✨',
          duration_ms: 2000,
        },
      },
      { time_ms: 2200, event: { kind: 'night_blend', value: 0.85 } },
      { time_ms: 3400, event: { kind: 'night_blend', value: 0.0 } },
    ],
  }));
  const [storyboardPlaying, setStoryboardPlaying] = useState<boolean>(false);
  const [storyboardPlayheadMs, setStoryboardPlayheadMs] = useState<number>(0);
  const storyboardRafRef = useRef<number | null>(null);
  const lastLookAtAtRef = useRef<number>(0);
  const morphBytesCacheRef = useRef<Map<string, Uint8Array>>(new Map());
  const pausedRef = useRef<boolean>(paused);
  pausedRef.current = paused;
  const storyboardRef = useRef<VoxletStoryboardSequence>(storyboard);
  storyboardRef.current = storyboard;
  const exportSavedPausedRef = useRef<boolean>(false);
  const exportStateRef = useRef<{
    sorted: VoxletStoryboardEvent[];
    cursor: number;
    lastTimeMs: number;
    frameIndex: number;
  }>({
    sorted: [],
    cursor: 0,
    lastTimeMs: 0,
    frameIndex: 0,
  });

  const effectivePixelUpscale = pixelUpscaleOverride ?? selectedAsset.upscale;

  const activeInspectionClip = useMemo(() => {
    const clips = inspectionMeta?.clips ?? [];
    return clips.find((c) => c.id === activeClipId) ?? clips[0] ?? null;
  }, [inspectionMeta, activeClipId]);

  const animatePlayhead = useCallback((ms: number) => {
    if (animTimerRef.current !== null) cancelAnimationFrame(animTimerRef.current);
    const t0 = performance.now();
    const tick = (now: number) => {
      const u = (now - t0) / Math.max(ms, 80);
      if (u >= 1) {
        setPlayheadT(-1);
        animTimerRef.current = null;
        return;
      }
      setPlayheadT(u);
      animTimerRef.current = requestAnimationFrame(tick);
    };
    animTimerRef.current = requestAnimationFrame(tick);
  }, []);

  const pushTransitionConfig = useCallback(
    (
      nextCurve: CubicBezierCurve,
      nextDur: number,
      nextSub: boolean,
      nextMorph: boolean,
      nextArc: number
    ) => {
      stageRef.current?.sendPacket({
        cmd: 'setTransitionConfig',
        p1x: nextCurve.p1x,
        p1y: nextCurve.p1y,
        p2x: nextCurve.p2x,
        p2y: nextCurve.p2y,
        duration_ms: nextDur,
        subframe_smooth: nextSub,
        clip_morph: nextMorph,
        arc_strength: nextArc,
      });
    },
    []
  );

  useEffect(() => {
    pushTransitionConfig(curve, durationMs, subframeSmooth, clipMorph, arcStrength);
  }, [curve, durationMs, subframeSmooth, clipMorph, arcStrength, pushTransitionConfig]);

  useEffect(() => {
    stageRef.current?.sendPacket({
      cmd: 'setRenderStyle',
      transparent_bg: transparentBg,
      parallax_strength: parallaxStrength,
      dof_strength: dofStrength,
      sprite_lighting: spriteLighting,
    });
  }, [transparentBg, parallaxStrength, dofStrength, spriteLighting]);

  useEffect(() => {
    stageRef.current?.sendPacket({
      cmd: 'setSecondaryMotion',
      enabled: secondaryMotionEnabled,
      breathing_amp: secondaryMotionEnabled ? 0.35 : 0,
      sway_amp: secondaryMotionEnabled ? 0.035 : 0,
    });
  }, [secondaryMotionEnabled]);

  useEffect(() => {
    if (!localBubble) return;
    const remain = Math.max(0, localBubble.expiresAt - Date.now());
    const id = window.setTimeout(() => setLocalBubble(null), remain);
    return () => window.clearTimeout(id);
  }, [localBubble]);

  const stopStoryboard = useCallback(() => {
    if (storyboardRafRef.current !== null) {
      cancelAnimationFrame(storyboardRafRef.current);
      storyboardRafRef.current = null;
    }
    setStoryboardPlaying(false);
  }, []);

  const showSpeechBubble = useCallback(
    (text: string, emoji: string | null = null, durationMsVal = 2200, actorOverride?: string) => {
      const actorId = actorOverride || inspectionMeta?.actorId || selectedAsset.actorId;
      stageRef.current?.sendPacket({
        cmd: 'setSpeechBubble',
        actor_id: actorId,
        text,
        emoji,
        duration_ms: durationMsVal,
      });
      setLocalBubble({
        bubble: {
          actor_id: actorId,
          text,
          emoji,
          remaining_ms: durationMsVal,
          world_pos: [0, 0, 0],
        },
        expiresAt: Date.now() + durationMsVal,
      });
    },
    [inspectionMeta?.actorId, selectedAsset.actorId]
  );

  const dispatchStoryboardEvent = useCallback(
    async (item: VoxletStoryboardEvent): Promise<void> => {
      const ev = item.event;
      const defaultActor = inspectionMeta?.actorId || selectedAsset.actorId;
      switch (ev.kind) {
        case 'play_clip': {
          const actorId = ev.actor_id || defaultActor;
          setActiveClipId(ev.clip_id);
          stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: ev.clip_id });
          break;
        }
        case 'camera_preset':
          setTourPlaying(false);
          setActivePresetId(ev.id);
          stageRef.current?.sendPacket({ cmd: 'selectPreset', id: ev.id });
          break;
        case 'night_blend':
          setNightBlend(ev.value);
          stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: ev.value });
          break;
        case 'pixel_upscale':
          setPixelUpscaleOverride(ev.upscale);
          stageRef.current?.setPixelUpscale(ev.upscale);
          break;
        case 'agent_state': {
          const actorId = ev.actor_id || defaultActor;
          setAgentState(ev.state);
          stageRef.current?.sendPacket({ cmd: 'setAgentState', actor_id: actorId, state: ev.state });
          break;
        }
        case 'speech_bubble':
          showSpeechBubble(ev.text, ev.emoji ?? null, ev.duration_ms, ev.actor_id || defaultActor);
          break;
        case 'trigger_shatter':
          setEffectMode('shatter');
          setDeformAmount(0);
          stageRef.current?.sendPacket({ cmd: 'triggerShatter' });
          animatePlayhead(2800);
          break;
        case 'trigger_implode':
          setEffectMode('implode');
          setDeformAmount(0);
          stageRef.current?.sendPacket({ cmd: 'triggerImplode' });
          animatePlayhead(2800);
          break;
        case 'set_shatter':
          setEffectMode('shatter');
          setDeformAmount(ev.amount);
          stageRef.current?.sendPacket({ cmd: 'setShatter', amount: ev.amount });
          break;
        case 'cross_form_morph': {
          const targetPath = ev.target_bundle_path.trim();
          if (!targetPath) break;
          const matched = assets.find(
            (a) => a.bundleUrl === targetPath || a.id === targetPath || a.label === targetPath
          );
          try {
            let bytes: Uint8Array | null = matched?.bundleBytes ?? null;
            if (!bytes) {
              const url = matched?.bundleUrl || targetPath;
              const cached = morphBytesCacheRef.current.get(url);
              if (cached) {
                bytes = cached;
              } else {
                const resp = await fetch(url);
                if (!resp.ok) throw new Error(`HTTP ${resp.status} loading ${url}`);
                bytes = new Uint8Array(await resp.arrayBuffer());
                morphBytesCacheRef.current.set(url, bytes);
              }
            }
            if (bytes && bytes.byteLength > 0) {
              stageRef.current?.morphToVxcBytes(bytes, ev.duration_ms, ev.style);
            }
          } catch (err) {
            setStatusText(`morph error: ${(err as Error).message}`);
          }
          break;
        }
      }
    },
    [animatePlayhead, assets, inspectionMeta?.actorId, selectedAsset.actorId, showSpeechBubble]
  );

  const playStoryboard = useCallback(() => {
    stopStoryboard();
    const sorted = [...storyboard.events].sort((a, b) => a.time_ms - b.time_ms);
    const totalMs = Math.max(500, storyboard.duration_ms || 4000);
    let cursor = 0;
    const t0 = performance.now();
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
    setStoryboardPlayheadMs(0);
    setStoryboardPlaying(true);

    const step = (now: number) => {
      const elapsed = now - t0;
      while (cursor < sorted.length && sorted[cursor].time_ms <= elapsed) {
        void dispatchStoryboardEvent(sorted[cursor]);
        cursor += 1;
      }
      if (elapsed >= totalMs) {
        setStoryboardPlayheadMs(totalMs);
        setStoryboardPlaying(false);
        storyboardRafRef.current = null;
        return;
      }
      setStoryboardPlayheadMs(elapsed);
      storyboardRafRef.current = requestAnimationFrame(step);
    };
    storyboardRafRef.current = requestAnimationFrame(step);
  }, [dispatchStoryboardEvent, stopStoryboard, storyboard.duration_ms, storyboard.events]);

  const beginDeterministicExport = useCallback(() => {
    stopStoryboard();
    exportSavedPausedRef.current = pausedRef.current;
    setPaused(true);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: true });
    stageRef.current?.setRenderLoopPaused(true);
    stageRef.current?.sendPacket({ cmd: 'seekTimeMs', time_ms: 0 });
    const sorted = [...storyboardRef.current.events].sort((a, b) => a.time_ms - b.time_ms);
    exportStateRef.current = {
      sorted,
      cursor: 0,
      lastTimeMs: 0,
      frameIndex: 0,
    };
  }, [stopStoryboard]);

  const renderFrameAt = useCallback(
    async (timeMs: number): Promise<void> => {
      const state = exportStateRef.current;
      while (state.cursor < state.sorted.length && state.sorted[state.cursor].time_ms <= timeMs) {
        const item = state.sorted[state.cursor];
        state.cursor += 1;
        await dispatchStoryboardEvent(item);
      }
      const dtMs = state.frameIndex === 0 ? 0 : Math.max(0, timeMs - state.lastTimeMs);
      state.lastTimeMs = timeMs;
      state.frameIndex += 1;
      stageRef.current?.stepDeterministic(dtMs);
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    },
    [dispatchStoryboardEvent]
  );

  const endDeterministicExport = useCallback(() => {
    stageRef.current?.setRenderLoopPaused(false);
    const restorePaused = exportSavedPausedRef.current;
    setPaused(restorePaused);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: restorePaused });
  }, []);

  useEffect(() => {
    let cancelled = false;
    loadFactoryAssets().then((factoryAssets) => {
      if (factoryAssets.length === 0 || cancelled) return;
      setAssets((prev) => {
        const existingIds = new Set(prev.map((a) => a.id));
        const fresh = factoryAssets.filter((a) => !existingIds.has(a.id));
        return fresh.length > 0 ? [...prev, ...fresh] : prev;
      });
    });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      if (typeof navigator === 'undefined' || !('gpu' in navigator)) {
        if (!cancelled) {
          setViewMode('preview');
          setFallbackReason('Browser lacks WebGPU; showing native Metal GPU renders.');
        }
        return;
      }
      try {
        const res = await fetch(assetUrl('voxlet-wasm/voxlet_ffi.js'), { method: 'HEAD' });
        if (!res.ok || (res.headers.get('content-type') ?? '').includes('text/html')) {
          if (!cancelled) {
            setViewMode('preview');
            setFallbackReason('WASM glue missing (/voxlet-wasm/voxlet_ffi.js).');
          }
        }
      } catch {
        if (!cancelled) {
          setViewMode('preview');
          setFallbackReason('WASM glue unreachable.');
        }
      }
    })();
    return () => {
      cancelled = true;
      if (animTimerRef.current !== null) cancelAnimationFrame(animTimerRef.current);
      if (storyboardRafRef.current !== null) cancelAnimationFrame(storyboardRafRef.current);
    };
  }, []);

  const syncTelemetry = useCallback((force = false) => {
    const t = stageRef.current?.getPlaybackTelemetry();
    if (t) {
      const key = `${t.clipId}:${t.localFrameIdx}:${t.globalFrameIdx}:${t.morphActive ? 1 : 0}:${Math.round(t.progress * 400)}`;
      if (force || key !== lastTelemetryKeyRef.current) {
        lastTelemetryKeyRef.current = key;
        setTelemetry(t);
      }
    }
    const bubbles = stageRef.current?.getSpeechBubbles() ?? [];
    setEngineBubble(bubbles.length > 0 ? bubbles[0] : null);
  }, []);

  useEffect(() => {
    if (viewMode !== 'live' || paused) return;
    const id = window.setInterval(() => syncTelemetry(false), 50);
    return () => window.clearInterval(id);
  }, [viewMode, paused, syncTelemetry]);

  useEffect(() => {
    particlesCacheRef.current.clear();
    setFrameParticles(null);
    lastTelemetryKeyRef.current = '';
  }, [cacheEpoch]);

  useEffect(() => {
    const gIdx = telemetry?.globalFrameIdx;
    if (gIdx === undefined || viewMode !== 'live') return;
    const cached = particlesCacheRef.current.get(gIdx);
    if (cached) {
      setFrameParticles(cached);
      return;
    }
    const fetched = stageRef.current?.getFrameParticles(gIdx) ?? null;
    if (fetched) {
      particlesCacheRef.current.set(gIdx, fetched);
      setFrameParticles(fetched);
    }
  }, [telemetry?.globalFrameIdx, viewMode, cacheEpoch]);

  const refreshInspection = useCallback(() => {
    const meta = stageRef.current?.getInspectionMeta() ?? null;
    if (meta) {
      setInspectionMeta(meta);
      setCacheEpoch((e) => e + 1);
      if (meta.clips.length > 0 && !meta.clips.some((c) => c.id === activeClipId)) {
        setActiveClipId(meta.clips[0].id);
      }
    }
    syncTelemetry(true);
  }, [activeClipId, syncTelemetry]);

  const handleSelectInspectActor = useCallback(
    (actorId: string) => {
      stageRef.current?.setInspectActor(actorId);
      const nextMeta = stageRef.current?.getInspectionMeta() ?? null;
      if (nextMeta) {
        setInspectionMeta(nextMeta);
        setCacheEpoch((e) => e + 1);
        if (nextMeta.clips.length > 0) {
          setActiveClipId(nextMeta.clips[0].id);
        }
      }
      syncTelemetry(true);
    },
    [syncTelemetry]
  );

  const triggerClip = useCallback(
    (clipId: string) => {
      if (clipId !== activeClipId) setPrevClipId(activeClipId);
      setActiveClipId(clipId);
      setDeformAmount(0);
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: clipId });
      if (clipMorph) animatePlayhead(durationMs);
      setClipPickerOpen(false);
      syncTelemetry(true);
    },
    [activeClipId, animatePlayhead, clipMorph, durationMs, inspectionMeta?.actorId, selectedAsset.actorId, syncTelemetry]
  );

  const seekFrame = useCallback(
    (localIdx: number, autoPause = false) => {
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      const clipId = activeInspectionClip?.id || activeClipId;
      const maxIdx = Math.max(0, (activeInspectionClip?.frameCount ?? 1) - 1);
      const clamped = Math.max(0, Math.min(maxIdx, localIdx));
      if (autoPause) {
        setPaused(true);
        stageRef.current?.sendPacket({ cmd: 'setPaused', paused: true });
      }
      setDeformAmount(0);
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({
        cmd: 'seekActorClip',
        actor_id: actorId,
        clip_id: clipId,
        progress: maxIdx > 0 ? clamped / maxIdx : 0,
        frame_index: clamped,
      });
      syncTelemetry(true);
    },
    [activeClipId, activeInspectionClip, inspectionMeta?.actorId, selectedAsset.actorId, syncTelemetry]
  );

  const seekProgress = useCallback(
    (progress: number) => {
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      const clipId = activeInspectionClip?.id || activeClipId;
      setPaused(true);
      stageRef.current?.sendPacket({ cmd: 'setPaused', paused: true });
      setDeformAmount(0);
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({
        cmd: 'seekActorClip',
        actor_id: actorId,
        clip_id: clipId,
        progress: Math.max(0, Math.min(0.9999, progress)),
        frame_index: null,
      });
      syncTelemetry(true);
    },
    [activeClipId, activeInspectionClip, inspectionMeta?.actorId, selectedAsset.actorId, syncTelemetry]
  );

  const resetCamera = useCallback(() => {
    const p =
      selectedAsset.defaultPreset ??
      (selectedAsset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview');
    setTourPlaying(false);
    setActivePresetId(p);
    stageRef.current?.sendPacket({ cmd: 'selectPreset', id: p });
  }, [selectedAsset.category, selectedAsset.defaultPreset]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (importerOpen || exporterOpen) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.code === 'Space') {
        e.preventDefault();
        setPaused((p) => {
          const next = !p;
          stageRef.current?.sendPacket({ cmd: 'setPaused', paused: next });
          return next;
        });
      } else if (e.code === 'ArrowLeft') {
        e.preventDefault();
        seekFrame(Math.max(0, (telemetry?.localFrameIdx ?? 0) - 1), true);
      } else if (e.code === 'ArrowRight') {
        e.preventDefault();
        const maxIdx = Math.max(0, (activeInspectionClip?.frameCount ?? 1) - 1);
        seekFrame(Math.min(maxIdx, (telemetry?.localFrameIdx ?? 0) + 1), true);
      } else if (e.code === 'KeyW') {
        stageRef.current?.sendPacket({ cmd: 'panCamera', dx: 0, dy: 6 });
      } else if (e.code === 'KeyS') {
        stageRef.current?.sendPacket({ cmd: 'panCamera', dx: 0, dy: -6 });
      } else if (e.code === 'KeyA') {
        stageRef.current?.sendPacket({ cmd: 'panCamera', dx: -6, dy: 0 });
      } else if (e.code === 'KeyD') {
        stageRef.current?.sendPacket({ cmd: 'panCamera', dx: 6, dy: 0 });
      } else if (e.code === 'KeyQ') {
        stageRef.current?.sendPacket({ cmd: 'orbitCamera', dyaw: -0.09, dpitch: 0 });
      } else if (e.code === 'KeyE') {
        stageRef.current?.sendPacket({ cmd: 'orbitCamera', dyaw: 0.09, dpitch: 0 });
      } else if (e.code === 'KeyC') {
        setClipPickerOpen((open) => !open);
      } else if (e.code === 'Escape') {
        setClipPickerOpen(false);
      } else if (e.code === 'KeyR') {
        resetCamera();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeInspectionClip?.frameCount, exporterOpen, importerOpen, resetCamera, seekFrame, telemetry?.localFrameIdx]);

  const replayMorph = () => {
    const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
    const clips = inspectionMeta?.clips ?? [];
    const prevValid = prevClipId !== '' && prevClipId !== activeClipId && clips.some((c) => c.id === prevClipId);
    const altClip = clips.find((c) => c.id !== activeClipId)?.id ?? clips[0]?.id ?? 'idle';
    const a = prevValid ? prevClipId : altClip;
    const b = activeClipId;
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
    stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
    stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: a });
    setTimeout(() => {
      stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: b });
      animatePlayhead(durationMs);
    }, 60);
  };

  const handleImportVxc = async (file: File) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const imported = createImportedVxcAsset(file.name, bytes, selectedAsset);
    setAssets((prev) => [...prev, imported]);
    setSelectedAssetId(imported.id);
    setParallaxStrength(0.0);
    setViewMode('live');
    setFallbackReason(null);
    setTimeout(refreshInspection, 120);
  };

  const selectAsset = useCallback((asset: StudioAsset) => {
    const hasBundle = Boolean(asset.bundleUrl || asset.bundleBytes);
    setSelectedAssetId(asset.id);
    setViewMode(hasBundle ? 'live' : 'preview');
    setFallbackReason(hasBundle ? null : 'No .vxc bundle attached; showing preview/placeholder.');
    setInspectionMeta(null);
    setTelemetry(null);
    setFrameParticles(null);
    setDeformAmount(0);
    setActiveClipId(asset.clips[0]?.id ?? 'idle');
    setPrevClipId('');
    setPaused(false);
    setTourPlaying(false);
    setClipPickerOpen(false);
    setDragMode(asset.category === '3d-voxel' ? 'orbit' : 'pan');
    setParallaxStrength(asset.category === '2.5d-layer' ? 0.35 : 0.0);
    setInspectorTab(defaultInspectorTabForCategory(asset.category));
    setActivePresetId(
      asset.defaultPreset ?? (asset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview')
    );
    particlesCacheRef.current.clear();
    lastTelemetryKeyRef.current = '';
    setCacheEpoch((e) => e + 1);
  }, []);

  const convertImageToVxc = useCallback(
    (bytes: Uint8Array, configJson: string) =>
      stageRef.current?.convertImageToVxc(bytes, configJson) ?? null,
    []
  );

  const convertMeshToVxc = useCallback(
    (bytes: Uint8Array, id: string, resolution: number) =>
      stageRef.current?.convertMeshToVxc(bytes, id, resolution) ?? null,
    []
  );

  const handleConvertImage = useCallback(
    (
      name: string,
      vxcBytes: Uint8Array | null,
      previewDataUrl: string,
      specBadge: string,
      cliCmd: string
    ) => {
      const converted = createConvertedAsset({
        label: name,
        category: '2d-sprite',
        specBadge: vxcBytes ? specBadge : `${specBadge} (preview)`,
        bundleBytes: vxcBytes ?? undefined,
        previewUrl: previewDataUrl,
        notice: vxcBytes
          ? `Converted image in-browser: ${name} · ${(vxcBytes.byteLength / 1024).toFixed(1)} KB .vxc`
          : `Preview only · Run CLI: ${cliCmd}`,
        upscale: 2,
      });
      setAssets((prev) => [...prev, converted]);
      selectAsset(converted);
      if (vxcBytes) {
        setStatusText(`${name} | converting...`);
        setTimeout(refreshInspection, 160);
      } else {
        setFallbackReason('WASM converter unavailable; showing pixelized preview.');
        setStatusText(`${name} | preview only`);
      }
    },
    [refreshInspection, selectAsset]
  );

  const handleConvertMesh = useCallback(
    (name: string, vxcBytes: Uint8Array | null, specBadge: string, cliCmd: string) => {
      const converted = createConvertedAsset({
        label: name,
        category: '3d-voxel',
        specBadge: vxcBytes ? specBadge : `${specBadge} (placeholder)`,
        bundleBytes: vxcBytes ?? undefined,
        previewUrl: selectedAsset.dayImage,
        notice: vxcBytes
          ? `Baked 3D mesh in-browser: ${name} · ${(vxcBytes.byteLength / 1024).toFixed(1)} KB .vxc`
          : `CLI required · Run: ${cliCmd}`,
        upscale: 1,
      });
      setAssets((prev) => [...prev, converted]);
      selectAsset(converted);
      if (vxcBytes) {
        setStatusText(`${name} | 3D baked`);
        setTimeout(refreshInspection, 160);
      } else {
        setFallbackReason('WASM 3D baker unavailable; copy CLI command from importer.');
        setStatusText(`${name} | CLI required`);
      }
    },
    [refreshInspection, selectAsset, selectedAsset.dayImage]
  );

  const handleEvents = (events: VoxletEngineEvent[]) => {
    for (const ev of events) {
      if (ev.event === 'ready') {
        setStatusText(`${ev.bundle_id} | chunks=${ev.chunks} bricks=${ev.bricks} actors=${ev.actors}`);
        pushTransitionConfig(curve, durationMs, subframeSmooth, clipMorph, arcStrength);
        stageRef.current?.sendPacket({
          cmd: 'setRenderStyle',
          transparent_bg: transparentBg,
          parallax_strength: parallaxStrength,
          dof_strength: dofStrength,
          sprite_lighting: spriteLighting,
        });
        stageRef.current?.sendPacket({
          cmd: 'setSecondaryMotion',
          enabled: secondaryMotionEnabled,
          breathing_amp: secondaryMotionEnabled ? 0.35 : 0,
          sway_amp: secondaryMotionEnabled ? 0.035 : 0,
        });
        if (stateMachineActive) {
          const meta = stageRef.current?.getInspectionMeta();
          const readyClips = meta?.clips?.map((c) => c.id) ?? selectedAsset.clips.map((c) => c.id);
          const spec = buildAgentStateMachineSpec(
            stateMachinePreset,
            readyClips,
            agentState,
            secondaryMotionEnabled
          );
          stageRef.current?.sendPacket({ cmd: 'setAgentStateMachine', spec });
        }
        refreshInspection();
      }
    }
  };

  const getFrameRgba = useCallback(
    (gIdx: number) => stageRef.current?.getFrameRgba(gIdx) ?? null,
    []
  );

  const previewMedia = useMemo(() => {
    if (nightBlend >= 0.5) return selectedAsset.nightImage;
    const clip = selectedAsset.clips.find((c) => c.id === activeClipId) ?? selectedAsset.clips[0];
    return paused || !clip ? selectedAsset.dayImage : clip.previewGif;
  }, [activeClipId, nightBlend, paused, selectedAsset]);

  const clipList = useMemo(() => {
    if (inspectionMeta?.clips && inspectionMeta.clips.length > 0) {
      return inspectionMeta.clips.map((c) => ({
        id: c.id,
        label: formatClipLabel(c.id),
        frames: c.frameCount,
      }));
    }
    return selectedAsset.clips.map((c) => ({ id: c.id, label: c.label, frames: c.frames }));
  }, [inspectionMeta?.clips, selectedAsset.clips]);

  const availableClipIds = useMemo(() => clipList.map((c) => c.id), [clipList]);
  const availablePresetIds = useMemo(() => {
    const ids = (selectedAsset.cameraPresets ?? []).map((p) => p.id);
    return ids.length > 0 ? ids : ['sprite_overview', 'surface_overview'];
  }, [selectedAsset.cameraPresets]);
  const availableAssetsForStoryboard = useMemo(
    () =>
      assets.map((a) => ({
        id: a.id,
        title: a.label,
        bundleUrl: a.bundleUrl,
      })),
    [assets]
  );
  const defaultActorId = inspectionMeta?.actorId || selectedAsset.actorId;
  const activeBubble = engineBubble ?? localBubble?.bubble ?? null;

  const handleTriggerEmotion = useCallback(
    (emotion: string) => {
      setLastEmotion(emotion);
      stageRef.current?.sendPacket({
        cmd: 'setEmotion',
        actor_id: defaultActorId,
        emotion,
        intensity: 1.0,
      });
    },
    [defaultActorId]
  );

  const handleApplyStateMachine = useCallback(
    (preset: AgentStateMachinePresetId, enable: boolean) => {
      setStateMachinePreset(preset);
      setStateMachineActive(enable);
      if (enable) {
        const spec = buildAgentStateMachineSpec(
          preset,
          availableClipIds,
          agentState,
          secondaryMotionEnabled
        );
        stageRef.current?.sendPacket({ cmd: 'setAgentStateMachine', spec });
        setStatusText(`state machine applied (${preset} · ${spec.rules.length} rules)`);
      } else {
        stageRef.current?.sendPacket({
          cmd: 'setAgentStateMachine',
          spec: {
            default_state: 'idle',
            rules: [],
            secondary_motion: {
              breathing_amp: 0.35,
              breathing_hz: 0.45,
              sway_amp_rad: 0.035,
              sway_hz: 0.32,
              squash_strength: 0.025,
              blink_interval_ms: 3600,
            },
          },
        });
        setStatusText('state machine custom rules disabled');
      }
    },
    [agentState, availableClipIds, secondaryMotionEnabled]
  );

  const handleSelectStateMachinePreset = useCallback(
    (preset: AgentStateMachinePresetId) => {
      setStateMachinePreset(preset);
      if (stateMachineActive) {
        const spec = buildAgentStateMachineSpec(
          preset,
          availableClipIds,
          agentState,
          secondaryMotionEnabled
        );
        stageRef.current?.sendPacket({ cmd: 'setAgentStateMachine', spec });
        setStatusText(`state machine updated (${preset} · ${spec.rules.length} rules)`);
      }
    },
    [agentState, availableClipIds, secondaryMotionEnabled, stateMachineActive]
  );

  return (
    <div
      style={{
        display: 'grid',
        gridTemplateRows: `42px 1fr ${timelineHeight}px`,
        height: '100vh',
        width: '100vw',
        background: '#0b0e14',
        color: '#e2e8f0',
        fontFamily: 'system-ui, -apple-system, BlinkMacSystemFont, sans-serif',
        overflow: 'hidden',
      }}
    >
      <TopBar
        selectedAsset={selectedAsset}
        inspectionMeta={inspectionMeta}
        viewMode={viewMode}
        fps={fps}
        onChangeViewMode={(m) => {
          setViewMode(m);
          if (m === 'live') setFallbackReason(null);
        }}
        onOpenExporter={() => setExporterOpen(true)}
      />

      <div
        style={{
          display: 'grid',
          gridTemplateColumns: '264px 1fr 284px',
          minHeight: 0,
          overflow: 'hidden',
          borderBottom: BORDER,
        }}
      >
        <MaterialsPanel
          totalCount={assets.length}
          filteredAssets={filteredAssets}
          assetCounts={assetCounts}
          selectedAssetId={selectedAsset.id}
          assetFilter={assetFilter}
          assetSearch={assetSearch}
          viewMode={assetViewMode}
          onFilterChange={setAssetFilter}
          onSearchChange={setAssetSearch}
          onViewModeChange={setAssetViewMode}
          onSelectAsset={selectAsset}
          onOpenImporter={() => setImporterOpen(true)}
        />

        <StageViewport
          stageRef={stageRef}
          selectedAsset={selectedAsset}
          viewMode={viewMode}
          previewMedia={previewMedia}
          nightBlend={nightBlend}
          transparentBg={transparentBg}
          activeBubble={activeBubble}
          paused={paused}
          pixelUpscale={effectivePixelUpscale}
          morphOnSwitch={morphOnSwitch}
          morphDurationMs={durationMs}
          morphStyle={morphStyle}
          dragMode={dragMode}
          tourPlaying={tourPlaying}
          statusText={statusText}
          fallbackReason={fallbackReason}
          activeClipId={activeClipId}
          telemetry={telemetry}
          frameParticles={frameParticles}
          clips={clipList}
          clipPickerOpen={clipPickerOpen}
          onEvents={handleEvents}
          onFpsSample={setFps}
          onError={(msg) => {
            setFallbackReason(msg);
            setViewMode('preview');
          }}
          onToggleDragMode={() => setDragMode((m) => (m === 'orbit' ? 'pan' : 'orbit'))}
          onToggleTour={() => {
            setTourPlaying((t) => {
              const next = !t;
              stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: next });
              return next;
            });
          }}
          onToggleDayNight={() => {
            const next = nightBlend >= 0.5 ? 0 : 1;
            setNightBlend(next);
            stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: next });
          }}
          onResetCam={resetCamera}
          onToggleClipPicker={() => setClipPickerOpen((open) => !open)}
          onCloseClipPicker={() => setClipPickerOpen(false)}
          onSelectClip={triggerClip}
          onLookAt={(x, y) => {
            const now = performance.now();
            if (x !== 0 || y !== 0) {
              if (now - lastLookAtAtRef.current < 32) return;
            }
            lastLookAtAtRef.current = now;
            stageRef.current?.sendPacket({
              cmd: 'setLookAt',
              actor_id: defaultActorId,
              x,
              y,
            });
          }}
        />

        <InspectorPanel
          activeTab={inspectorTab}
          onChangeTab={setInspectorTab}
          selectedAsset={selectedAsset}
          nightBlend={nightBlend}
          dragMode={dragMode}
          tourPlaying={tourPlaying}
          activePresetId={activePresetId}
          pixelUpscale={effectivePixelUpscale}
          pixelUpscaleOverridden={pixelUpscaleOverride !== null}
          subframeSmooth={subframeSmooth}
          clipMorph={clipMorph}
          morphOnSwitch={morphOnSwitch}
          morphStyle={morphStyle}
          durationMs={durationMs}
          arcStrength={arcStrength}
          effectMode={effectMode}
          deformAmount={deformAmount}
          curve={curve}
          playheadT={playheadT}
          activeClipId={activeClipId}
          clipCount={clipList.length}
          onSetNightBlend={(v) => {
            setNightBlend(v);
            stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: v });
          }}
          onSelectPreset={(presetId) => {
            setTourPlaying(false);
            setActivePresetId(presetId);
            stageRef.current?.sendPacket({ cmd: 'selectPreset', id: presetId });
          }}
          onSetPixelUpscale={(u) => setPixelUpscaleOverride(u)}
          onToggleDragMode={() => setDragMode((m) => (m === 'orbit' ? 'pan' : 'orbit'))}
          onToggleTour={() => {
            setTourPlaying((t) => {
              const next = !t;
              stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: next });
              return next;
            });
          }}
          onResetCam={resetCamera}
          onSetSubframeSmooth={setSubframeSmooth}
          onSetClipMorph={setClipMorph}
          onSetMorphOnSwitch={setMorphOnSwitch}
          onSetMorphStyle={setMorphStyle}
          onSetDurationMs={setDurationMs}
          onSetArcStrength={setArcStrength}
          onTriggerShatter={() => {
            setEffectMode('shatter');
            setDeformAmount(0);
            stageRef.current?.sendPacket({ cmd: 'triggerShatter' });
            animatePlayhead(2800);
          }}
          onTriggerImplode={() => {
            setEffectMode('implode');
            setDeformAmount(0);
            stageRef.current?.sendPacket({ cmd: 'triggerImplode' });
            animatePlayhead(2800);
          }}
          onSetDeformAmount={(v) => {
            setDeformAmount(v);
            stageRef.current?.sendPacket(
              effectMode === 'implode'
                ? { cmd: 'setImplode', amount: v }
                : { cmd: 'setShatter', amount: v }
            );
          }}
          onCurveChange={setCurve}
          onReplayMorph={replayMorph}
          onOpenClipPicker={() => setClipPickerOpen(true)}
          transparentBg={transparentBg}
          spriteLighting={spriteLighting}
          parallaxStrength={parallaxStrength}
          dofStrength={dofStrength}
          onSetTransparentBg={(v) => {
            setTransparentBg(v);
            setStoryboard((prev) => ({ ...prev, transparent_bg: v }));
          }}
          onSetSpriteLighting={setSpriteLighting}
          onSetParallaxStrength={setParallaxStrength}
          onSetDofStrength={setDofStrength}
          agentState={agentState}
          audioLevel={audioLevel}
          secondaryMotionEnabled={secondaryMotionEnabled}
          lastEmotion={lastEmotion}
          stateMachinePreset={stateMachinePreset}
          stateMachineActive={stateMachineActive}
          onSetAgentState={(st) => {
            setAgentState(st);
            stageRef.current?.sendPacket({
              cmd: 'setAgentState',
              actor_id: defaultActorId,
              state: st,
            });
          }}
          onTriggerEmotion={handleTriggerEmotion}
          onSendSpeechBubble={(text) => showSpeechBubble(text, '💬', 2400)}
          onSetAudioLevel={(level) => {
            setAudioLevel(level);
            stageRef.current?.sendPacket({
              cmd: 'setAudioLevel',
              actor_id: defaultActorId,
              level,
            });
          }}
          onSetSecondaryMotionEnabled={setSecondaryMotionEnabled}
          onSelectStateMachinePreset={handleSelectStateMachinePreset}
          onApplyStateMachine={handleApplyStateMachine}
        />
      </div>

      <TimelineDock
        height={timelineHeight}
        onResizeHeight={setTimelineHeight}
        selectedAsset={selectedAsset}
        meta={inspectionMeta}
        activeClip={activeInspectionClip}
        telemetry={telemetry}
        frameParticles={frameParticles}
        paused={paused}
        timeScale={timeScale}
        subframeSmooth={subframeSmooth}
        clipMorph={clipMorph}
        effectMode={effectMode}
        deformAmount={deformAmount}
        onTogglePause={() => {
          setPaused((p) => {
            const next = !p;
            stageRef.current?.sendPacket({ cmd: 'setPaused', paused: next });
            return next;
          });
        }}
        onSetTimeScale={(s) => {
          setTimeScale(s);
          stageRef.current?.sendPacket({ cmd: 'setTimeScale', scale: s });
        }}
        onSeekFrame={seekFrame}
        onSeekProgress={seekProgress}
        getFrameRgba={getFrameRgba}
        cacheEpoch={cacheEpoch}
        dockMode={dockMode}
        onChangeDockMode={setDockMode}
        storyboard={storyboard}
        storyboardPlaying={storyboardPlaying}
        storyboardPlayheadMs={storyboardPlayheadMs}
        availableClips={availableClipIds}
        availablePresets={availablePresetIds}
        availableAssets={availableAssetsForStoryboard}
        defaultActorId={defaultActorId}
        onSelectInspectActor={handleSelectInspectActor}
        onChangeStoryboard={setStoryboard}
        onPlayStoryboard={playStoryboard}
        onStopStoryboard={stopStoryboard}
      />

      <AssetImporterModal
        open={importerOpen}
        onClose={() => setImporterOpen(false)}
        onImportVxc={handleImportVxc}
        onConvertImage={handleConvertImage}
        onConvertMesh={handleConvertMesh}
        convertImageToVxc={convertImageToVxc}
        convertMeshToVxc={convertMeshToVxc}
      />

      <VideoExportModal
        open={exporterOpen}
        onClose={() => setExporterOpen(false)}
        getSourceCanvas={() => stageRef.current?.getCanvasElement() ?? null}
        storyboard={storyboard}
        bundleName={selectedAsset.label || selectedAsset.id}
        transparentBg={transparentBg}
        onTransparentBgChange={(next) => {
          setTransparentBg(next);
          setStoryboard((prev) => ({ ...prev, transparent_bg: next }));
        }}
        onStartReplay={playStoryboard}
        onStopReplay={stopStoryboard}
        renderFrameAt={renderFrameAt}
        onBeginDeterministicExport={beginDeterministicExport}
        onEndDeterministicExport={endDeterministicExport}
        onExportDone={(summary) => setStatusText(summary)}
      />
    </div>
  );
};
