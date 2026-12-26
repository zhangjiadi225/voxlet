import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  VoxletAgentState,
  VoxletAgentStateMachineSpec,
  VoxletEngineEvent,
  VoxletSpeechBubble,
  VoxletStageHandle,
  VoxletStoryboardEvent,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import { supportsVoxletExport } from '@voxlet/web';
import { VideoExportModal } from './features/exporter';
import { TopBar, type ShowcaseId, type ViewMode } from './features/header';
import { AssetImporterModal } from './features/importer';
import { InspectorPanel, McpSpatialModal, type CubicBezierCurve } from './features/inspector';
import type { AgentStateMachinePresetId } from './features/inspector/InspectorPanel';
import { MaterialsPanel, type AssetFilter, type AssetViewMode } from './features/materials';
import { TimelineDock, useActorInspection, type DockMode } from './features/timeline';
import {
  StageViewport,
  LayerPanel, useLayerPreview,
  useCalibration, captureTake, renderTake, takeAt, type Take,
} from './features/viewport';
import {
  BUILTIN_ASSETS,
  VOXEL_3D_PLACEHOLDER_SVG,
  createConvertedAsset,
  createImportedVxcAsset,
  defaultInspectorTabForCategory,
  formatClipLabel,
  loadFactoryAssets,
  loadVideoShowcaseAssets,
  type InspectorTabId,
  type StudioAsset,
} from './registries';
import {
  assetUrl,
  BORDER,
  COLORS,
  SANS,
  localizeAssetLabel,
  localizeClipFriendly,
  useI18n,
} from './shared';

function pickClipMatching(clips: string[], keywords: string[], fallback: string): string {
  if (clips.length === 0) return fallback;
  for (const kw of keywords) {
    const found = clips.find((c) => c.toLowerCase().includes(kw));
    if (found) return found;
  }
  return fallback;
}

const PREFERRED_ACTION_ORDER = [
  'idle',
  'thinking',
  'working',
  'coding',
  'talking',
  'eat_rice',
  'celebrate',
  'pout',
  'sleep',
  'error',
] as const;

function pickActionsSequence(clipIds: string[], maxCount = 6): string[] {
  const unique = Array.from(new Set(clipIds.filter(Boolean)));
  const ordered: string[] = [];
  for (const pref of PREFERRED_ACTION_ORDER) {
    if (unique.includes(pref) && !ordered.includes(pref)) {
      ordered.push(pref);
    }
  }
  for (const id of unique) {
    if (!ordered.includes(id)) ordered.push(id);
  }
  return ordered.slice(0, maxCount);
}

function captureStageThumbnail(canvas: HTMLCanvasElement | null): string | null {
  if (!canvas || canvas.width < 4 || canvas.height < 4) return null;
  try {
    const side = Math.min(canvas.width, canvas.height);
    const sx = Math.floor((canvas.width - side) / 2);
    const sy = Math.floor((canvas.height - side) / 2);
    const size = Math.max(16, Math.min(192, side));
    const scratch = document.createElement('canvas');
    scratch.width = size;
    scratch.height = size;
    const ctx = scratch.getContext('2d', { willReadFrequently: true });
    if (!ctx) return null;
    ctx.drawImage(canvas, sx, sy, side, side, 0, 0, size, size);
    const data = ctx.getImageData(0, 0, size, size).data;
    let firstR = -1;
    let firstG = -1;
    let firstB = -1;
    let opaqueCount = 0;
    let variedCount = 0;
    for (let i = 0; i < data.length; i += 12) {
      const a = data[i + 3];
      if (a <= 16) continue;
      opaqueCount += 1;
      const r = data[i];
      const g = data[i + 1];
      const b = data[i + 2];
      if (firstR === -1) {
        firstR = r;
        firstG = g;
        firstB = b;
      } else if (Math.abs(r - firstR) + Math.abs(g - firstG) + Math.abs(b - firstB) > 24) {
        variedCount += 1;
        if (variedCount >= 20) break;
      }
    }
    if (opaqueCount === 0 || variedCount < 20) return null;
    return scratch.toDataURL('image/png');
  } catch {
    return null;
  }
}

function buildAgentStateMachineSpec(
  preset: AgentStateMachinePresetId,
  clips: string[],
  defaultState: VoxletAgentState,
  secondaryMotionEnabled: boolean
): VoxletAgentStateMachineSpec {
  const transitionScale = preset === 'expressive' ? 0.72 : preset === 'calm' ? 1.45 : 1.0;
  const boostScale = preset === 'expressive' ? 1.35 : preset === 'calm' ? 0.72 : 1.0;

  const firstClip = clips[0] ?? 'idle';
  const idleClip = pickClipMatching(clips, ['idle', 'stand', 'rest'], firstClip);
  const thinkingClip = pickClipMatching(clips, ['think', 'ponder', 'idle'], idleClip);
  const codingClip = pickClipMatching(clips, ['cod', 'work', 'type', 'walk'], idleClip);
  const talkingClip = pickClipMatching(
    clips,
    ['talk', 'speak', 'eat', 'happy', 'celebrat', 'idle'],
    idleClip
  );
  const celebrateClip = pickClipMatching(
    clips,
    ['celebrat', 'happy', 'cheer', 'eat', 'jump'],
    idleClip
  );
  const errorClip = pickClipMatching(clips, ['err', 'pout', 'angry', 'shock', 'sad'], idleClip);
  const sleepingClip = pickClipMatching(clips, ['sleep', 'nap', 'rest', 'idle'], idleClip);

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
      rule('thinking', thinkingClip, 260, 0.85),
      rule('coding', codingClip, 220, 1.25),
      rule('talking', talkingClip, 200, 1.2),
      rule('celebrate', celebrateClip, 180, 1.45),
      rule('error', errorClip, 180, 1.15),
      rule('sleeping', sleepingClip, 420, 0.55),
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
  const { lang } = useI18n();
  const langRef = useRef(lang);
  langRef.current = lang;
  const stageRef = useRef<VoxletStageHandle | null>(null);

  // Asset library state (driven by unified assetRegistry)
  const [assets, setAssets] = useState<StudioAsset[]>(BUILTIN_ASSETS);
  const [selectedAssetId, setSelectedAssetId] = useState<string>(BUILTIN_ASSETS[0].id);
  const [assetFilter, setAssetFilter] = useState<AssetFilter>('all');
  const [assetSearch, setAssetSearch] = useState<string>('');
  const [assetViewMode, setAssetViewMode] = useState<AssetViewMode>('grid2');
  const [clipPickerOpen, setClipPickerOpen] = useState<boolean>(false);
  const [importerOpen, setImporterOpen] = useState<boolean>(false);
  const [importerAutoSample, setImporterAutoSample] = useState<'image' | 'glb' | null>(null);
  const [exporterOpen, setExporterOpen] = useState<boolean>(false);
  const [mcpModalOpen, setMcpModalOpen] = useState<boolean>(false);
  const [activeShowcase, setActiveShowcase] = useState<Exclude<ShowcaseId, 'density'> | null>(null);
  const [showcaseCaption, setShowcaseCaption] = useState<string>('');
  const [inspectorTab, setInspectorTab] = useState<InspectorTabId>(() =>
    defaultInspectorTabForCategory(BUILTIN_ASSETS[0].category)
  );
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
      'video-particle': 0,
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
        localizeAssetLabel(a.id, a.label, 'zh').toLowerCase().includes(q) ||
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
  const activeClipIdRef = useRef<string>(activeClipId);
  activeClipIdRef.current = activeClipId;
  const [statusText, setStatusText] = useState<string>('initializing wgpu...');
  const [socketSelections, setSocketSelections] = useState<Record<string, string | null>>({});
  const [timelineHeight, setTimelineHeight] = useState<number>(172);

  // Transition / Morph / Curve / Deformer / Camera state
  const [curve, setCurve] = useState<CubicBezierCurve>({ p1x: 0.22, p1y: 1.0, p2x: 0.36, p2y: 1.0 });
  const curveRef = useRef<CubicBezierCurve>(curve);
  curveRef.current = curve;
  const [durationMs, setDurationMs] = useState<number>(480);
  const [arcStrength, setArcStrength] = useState<number>(0.42);
  const arcStrengthRef = useRef<number>(arcStrength);
  arcStrengthRef.current = arcStrength;
  const [subframeSmooth, setSubframeSmooth] = useState<boolean>(false);
  const subframeSmoothRef = useRef<boolean>(subframeSmooth);
  subframeSmoothRef.current = subframeSmooth;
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
  const [surfelOutlineOverride, setSurfelOutlineOverride] = useState<boolean | null>(null);
  const [surfelLodBias, setSurfelLodBias] = useState<number>(1.0);
  const [surfelComputeSkin, setSurfelComputeSkin] = useState<boolean>(false);
  const [agentState, setAgentState] = useState<VoxletAgentState>('idle');
  const [audioLevel, setAudioLevel] = useState<number>(0);
  const [secondaryMotionEnabled, setSecondaryMotionEnabled] = useState<boolean>(false);
  const secondaryMotionEnabledRef = useRef<boolean>(secondaryMotionEnabled);
  secondaryMotionEnabledRef.current = secondaryMotionEnabled;
  const [lastEmotion, setLastEmotion] = useState<string | null>(null);
  const [stateMachinePreset, setStateMachinePreset] =
    useState<AgentStateMachinePresetId>('standard');
  const [stateMachineActive, setStateMachineActive] = useState<boolean>(false);
  const [localBubble, setLocalBubble] = useState<{ bubble: VoxletSpeechBubble; expiresAt: number } | null>(null);
  const [engineBubble, setEngineBubble] = useState<VoxletSpeechBubble | null>(null);
  const inspection = useActorInspection({
    stage: stageRef,
    live: viewMode === 'live',
    paused,
    timelineVisible: dockMode === 'frames' && !exporterOpen,
    onBubble: setEngineBubble,
    onClip: (clipId) => {
      if (clipId === activeClipIdRef.current) return;
      if (activeClipIdRef.current) setPrevClipId(activeClipIdRef.current);
      setActiveClipId(clipId);
    },
  });
  const {
    meta: inspectionMeta, telemetry, frameParticles, cacheEpoch, surfaceView,
    sync: syncTelemetry, clear: clearInspection, refresh: refreshInspection,
  } = inspection;
  const layerView = useLayerPreview(inspectionMeta);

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
  // Async imports, storyboard morphs and delayed replays share the same selection.
  const selectionRequestRef = useRef(0);
  const showcaseTimersRef = useRef<number[]>([]);
  const showcaseRafRef = useRef<number | null>(null);
  const showcaseRunIdRef = useRef<number>(0);
  const activeShowcaseRef = useRef<Exclude<ShowcaseId, 'density'> | null>(null);
  activeShowcaseRef.current = activeShowcase;
  const capturedThumbIdsRef = useRef<Set<string>>(new Set());
  const thumbCaptureTimersRef = useRef<number[]>([]);
  const assetsRef = useRef<StudioAsset[]>(assets);
  assetsRef.current = assets;
  const selectedAssetRef = useRef<StudioAsset>(selectedAsset);
  selectedAssetRef.current = selectedAsset;
  const viewModeRef = useRef<ViewMode>(viewMode);
  viewModeRef.current = viewMode;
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
    const clock = clips.find((c) => c.id === activeClipId);
    if (!clock) return null;
    // Keep thumbnails on the displayed drawing and seeks on the logical action.
    if (telemetry?.clockClipId === clock.id && telemetry.resolvedClipId !== clock.id) {
      const drawing = clips.find((c) => c.id === telemetry.resolvedClipId);
      if (drawing) return { ...drawing, durationMs: clock.durationMs, loopMode: clock.loopMode };
    }
    return clock;
  }, [inspectionMeta, activeClipId, telemetry?.clockClipId, telemetry?.resolvedClipId]);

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
      cmd: 'setSurfelStyle',
      outline: surfelOutlineOverride,
      lod_bias: surfelLodBias,
      use_compute_skin: surfelComputeSkin,
    });
  }, [surfelOutlineOverride, surfelLodBias, surfelComputeSkin]);

  useEffect(() => {
    stageRef.current?.sendPacket({
      cmd: 'setSecondaryMotion',
      enabled: secondaryMotionEnabled,
      breathing_amp: secondaryMotionEnabled ? 0.35 : 0,
      sway_amp: secondaryMotionEnabled ? 0.035 : 0,
    });
    if (!secondaryMotionEnabled) {
      stageRef.current?.sendPacket({
        cmd: 'setLookAt',
        actor_id: '*',
        x: 0,
        y: 0,
      });
    }
  }, [secondaryMotionEnabled]);

  useEffect(() => {
    if (!localBubble) return;
    const remain = Math.max(0, localBubble.expiresAt - Date.now());
    const id = window.setTimeout(() => setLocalBubble(null), remain);
    return () => window.clearTimeout(id);
  }, [localBubble]);

  const stopShowcase = useCallback(() => {
    showcaseRunIdRef.current += 1;
    for (const id of showcaseTimersRef.current) {
      window.clearTimeout(id);
    }
    showcaseTimersRef.current = [];
    if (showcaseRafRef.current !== null) {
      cancelAnimationFrame(showcaseRafRef.current);
      showcaseRafRef.current = null;
    }
    if (activeShowcaseRef.current === 'hd2d') {
      setTourPlaying(false);
      stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: false });
    }
    setActiveShowcase(null);
    setShowcaseCaption('');
  }, []);

  const clearThumbCaptureTimers = useCallback(() => {
    for (const id of thumbCaptureTimersRef.current) {
      window.clearTimeout(id);
    }
    thumbCaptureTimersRef.current = [];
  }, []);

  const scheduleThumbnailCapture = useCallback(
    (assetId: string) => {
      if (!assetId.startsWith('converted-') && !assetId.startsWith('import-')) return;
      if (capturedThumbIdsRef.current.has(assetId)) return;
      clearThumbCaptureTimers();
      for (const delayMs of [250, 600, 1100]) {
        const timerId = window.setTimeout(() => {
          requestAnimationFrame(() => {
            if (
              selectedAssetRef.current.id !== assetId ||
              viewModeRef.current !== 'live' ||
              capturedThumbIdsRef.current.has(assetId)
            ) {
              return;
            }
            const dataUrl = captureStageThumbnail(stageRef.current?.getCanvasElement() ?? null);
            if (!dataUrl) return;
            capturedThumbIdsRef.current.add(assetId);
            clearThumbCaptureTimers();
            setAssets((prev) =>
              prev.map((a) =>
                a.id === assetId ? { ...a, dayImage: dataUrl, nightImage: dataUrl } : a
              )
            );
          });
        }, delayMs);
        thumbCaptureTimersRef.current.push(timerId);
      }
    },
    [clearThumbCaptureTimers]
  );

  const stopStoryboard = useCallback(() => {
    selectionRequestRef.current += 1;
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
          if (viewModeRef.current !== 'live') setActiveClipId(ev.clip_id);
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
          const request = ++selectionRequestRef.current;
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
            if (request === selectionRequestRef.current && bytes && bytes.byteLength > 0) {
              stageRef.current?.morphToVxcBytes(bytes, ev.duration_ms, ev.style);
            }
          } catch (err) {
            if (request === selectionRequestRef.current) setStatusText(`morph error: ${(err as Error).message}`);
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

  const calibration = useCalibration({
    stage: stageRef, asset: selectedAsset, meta: inspectionMeta, active: inspectorTab === 'calibration',
    editing: paused && !exporterOpen,
    sync: syncTelemetry, selection: selectionRequestRef,
    select: asset => {
      stopShowcase();
      stopStoryboard();
      setAssets(prev => [asset, ...prev.filter(a => a.id !== asset.id)]);
      setDockMode('frames');
      inspection.setPoseScope('');
      selectAsset(asset);
    },
    pause: () => { setPaused(true); setTourPlaying(false); },
  });
  // Re-selecting a saved project from the asset list must also clear demo effects.
  const calibrating = Boolean(calibration.project);
  useEffect(() => {
    if (!calibrating) return;
    setSecondaryMotionEnabled(false);
    setStateMachineActive(false);
    setNightBlend(0);
    setDofStrength(0);
    setSurfelLodBias(1);
    setSurfelOutlineOverride(false);
    setPixelUpscaleOverride(null);
  }, [calibrating, selectedAsset.bundleBytes]);
  const restoreTake = useRef<Take | null>(null);
  const beginDeterministicExport = useCallback((size: { width: number; height: number }, snapshot: boolean) => {
    if (!snapshot) stopStoryboard();
    exportSavedPausedRef.current = pausedRef.current;
    const stage = stageRef.current;
    if (!stage) throw Error('No active stage');
    if (calibration.project?.clip === 'turn_live') {
      const model = calibration.project.source.representations.solid;
      const hasShapes = model.kind === 'surface' && Object.keys(model.morph_targets ?? {}).length > 0;
      if (!supportsVoxletExport(stage.getRuntimeCapabilities(), hasShapes ? 'sparseMorph' : 'rigDrivers')) {
        throw Error('The loaded runtime cannot export this calibration');
      }
    }
    restoreTake.current = calibration.project ? captureTake(stage, calibration.project.source.entity_id) : null;
    if (restoreTake.current && restoreTake.current.clip !== calibration.project?.clip) {
      restoreTake.current = null;
      throw Error('Reselect the calibration clip before exporting');
    }
    setPaused(true);
    stage.sendPacket({ cmd: 'setPaused', paused: true });
    stage.setRenderLoopPaused(true, size);
    if (snapshot || restoreTake.current) return;
    stageRef.current?.sendPacket({ cmd: 'seekTimeMs', time_ms: 0 });
    const sorted = [...storyboardRef.current.events].sort((a, b) => a.time_ms - b.time_ms);
    exportStateRef.current = {
      sorted,
      cursor: 0,
      lastTimeMs: 0,
      frameIndex: 0,
    };
  }, [stopStoryboard, calibration.project]);

  const renderFrameAt = useCallback(
    async (timeMs: number): Promise<void> => {
      if (calibration.project && restoreTake.current) {
        const stage = stageRef.current;
        const take = restoreTake.current;
        const clip = inspectionMeta?.clips.find(c => c.id === take.clip);
        if (!stage || !clip) throw Error('Missing calibration playback');
        await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
        // Only the runtime wraps or holds the pose. Recorded input can change after the last key.
        renderTake(stage, calibration.project, takeAt(calibration.project, clip.id, timeMs));
        return;
      }
      const state = exportStateRef.current;
      while (state.cursor < state.sorted.length && state.sorted[state.cursor].time_ms <= timeMs) {
        const item = state.sorted[state.cursor];
        state.cursor += 1;
        await dispatchStoryboardEvent(item);
      }
      const dtMs = state.frameIndex === 0 ? 0 : Math.max(0, timeMs - state.lastTimeMs);
      state.lastTimeMs = timeMs;
      state.frameIndex += 1;
      // Copy the WebGPU texture in the same frame, before the browser presents it.
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      stageRef.current?.stepDeterministic(dtMs);
    },
    [dispatchStoryboardEvent, calibration.project, inspectionMeta]
  );

  const endDeterministicExport = useCallback(() => {
    stageRef.current?.setRenderLoopPaused(false);
    const restorePaused = exportSavedPausedRef.current;
    setPaused(restorePaused);
    if (calibration.project && stageRef.current && restoreTake.current) {
      try { renderTake(stageRef.current, calibration.project, restoreTake.current); }
      catch (error) { setStatusText(String(error)); }
      finally { restoreTake.current = null; }
    }
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: restorePaused });
    syncTelemetry();
  }, [calibration.project, syncTelemetry]);

  useEffect(() => {
    let cancelled = false;
    loadVideoShowcaseAssets().then((videoAssets) => {
      if (videoAssets.length === 0 || cancelled) return;
      setAssets((prev) => {
        const withoutPlaceholder = prev.filter((a) => a.id !== 'video-particle-compare');
        const existingIds = new Set(withoutPlaceholder.map((a) => a.id));
        const fresh = videoAssets.filter((a) => !existingIds.has(a.id));
        return fresh.length === 0 ? withoutPlaceholder : [...withoutPlaceholder, ...fresh];
      });
    });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    loadFactoryAssets().then((factoryAssets) => {
      if (factoryAssets.length === 0 || cancelled) return;
      const featuredOrder = [
        'deepseek-whale-stage',
        'factory-deepseek_whale_3d',
        'factory-deepseek_chibi_3d',
        'factory-nailong_3d',
        'factory-car_concept_3d',
        'factory-claude_pet',
        'factory-gemini_pet',
        'factory-qwen_pet',
        'factory-gpt_pet',
        'factory-kimi_pet',
        'factory-glm_pet',
        'factory-grok_pet',
        'voxbot-turntable-stage',
      ];
      const rankOf = (id: string) => {
        const idx = featuredOrder.indexOf(id);
        return idx === -1 ? featuredOrder.length : idx;
      };
      setAssets((prev) => {
        const existingIds = new Set(prev.map((a) => a.id));
        const fresh = factoryAssets.filter((a) => !existingIds.has(a.id));
        if (fresh.length === 0) return prev;
        const merged = [...prev, ...fresh];
        return merged.sort((a, b) => rankOf(a.id) - rankOf(b.id));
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
      stopShowcase();
      clearThumbCaptureTimers();
    };
  }, [clearThumbCaptureTimers, stopShowcase]);

  useEffect(() => {
    if (viewMode !== 'live') return;
    if (selectedAssetId.startsWith('converted-') || selectedAssetId.startsWith('import-')) {
      scheduleThumbnailCapture(selectedAssetId);
    }
  }, [selectedAssetId, viewMode, scheduleThumbnailCapture]);

  useEffect(() => {
    const next: Record<string, string | null> = {};
    for (const sock of inspectionMeta?.sockets ?? []) {
      next[sock.id] = sock.activePartId ?? null;
    }
    setSocketSelections(next);
  }, [inspectionMeta]);

  const handleSelectInspectActor = useCallback((actorId: string) => {
    selectionRequestRef.current += 1;
    stopShowcase();
    setPrevClipId('');
    setActiveClipId('');
    refreshInspection(actorId);
  }, [refreshInspection, stopShowcase]);

  const handleSetSocketPart = useCallback(
    (socketId: string, partId: string | null) => {
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      setSocketSelections((prev) => ({ ...prev, [socketId]: partId }));
      stageRef.current?.sendPacket({
        cmd: 'setSocketPart',
        actor_id: actorId,
        socket_id: socketId,
        part_id: partId,
      });
      if (pausedRef.current) stageRef.current?.stepDeterministic(0);
      syncTelemetry();
    },
    [inspectionMeta?.actorId, selectedAsset.actorId, syncTelemetry]
  );

  const triggerAssetClip = useCallback(
    (clipId: string) => {
      selectionRequestRef.current += 1;
      if (activeShowcaseRef.current === 'actions') {
        stopShowcase();
      }
      const prev = activeClipIdRef.current;
      if (prev && clipId !== prev) setPrevClipId(prev);
      if (viewModeRef.current !== 'live' || !inspectionMeta) setActiveClipId(clipId);
      setDeformAmount(0);
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: clipId });
      if (clipMorph) animatePlayhead(durationMs);
      setClipPickerOpen(false);
      if (pausedRef.current) stageRef.current?.stepDeterministic(0);
      syncTelemetry();
    },
    [animatePlayhead, clipMorph, durationMs, inspectionMeta, selectedAsset.actorId, stopShowcase, syncTelemetry]
  );

  const triggerClip = calibrating ? (id: string) => {
    stopShowcase();
    calibration.selectClip(id);
    setClipPickerOpen(false);
  } : triggerAssetClip;

  const handleTriggerShatter = useCallback(() => {
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
    setEffectMode('shatter');
    setDeformAmount(0);
    stageRef.current?.sendPacket({ cmd: 'triggerShatter' });
    animatePlayhead(2800);
  }, [animatePlayhead]);

  const handleTriggerImplode = useCallback(() => {
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
    setEffectMode('implode');
    setDeformAmount(0);
    stageRef.current?.sendPacket({ cmd: 'triggerImplode' });
    animatePlayhead(2800);
  }, [animatePlayhead]);

  const seekFrame = useCallback(
    (localIdx: number, autoPause = false) => {
      if (!activeInspectionClip?.frameCount || surfaceView) return;
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      const maxIdx = activeInspectionClip.frameCount - 1;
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
        clip_id: activeClipId,
        progress: maxIdx > 0 ? clamped / maxIdx : 0,
        frame_index: clamped,
      });
      if (activeClipId !== activeInspectionClip.id) stageRef.current?.stepDeterministic(0);
      syncTelemetry();
    },
    [activeClipId, activeInspectionClip, inspectionMeta?.actorId, selectedAsset.actorId, surfaceView, syncTelemetry]
  );

  const seekTime = useCallback((timeMs: number) => {
    const stage = stageRef.current;
    const ms = Math.round(Math.max(0, timeMs));
    if (!stage || !inspectionMeta?.actorId || !activeInspectionClip || !Number.isSafeInteger(ms)) return;
    calibration.resetPreview.current?.();
    setPaused(true);
    stage.sendPacket({ cmd: 'setPaused', paused: true });
    stage.sendPacket({
      cmd: 'seekActorTimeMs',
      actor_id: inspectionMeta.actorId,
      clip_id: activeClipId,
      time_ms: ms,
    });
    // Evaluate the new pose while paused, without advancing any actor or the scene.
    stage.stepDeterministic(0);
    syncTelemetry();
  }, [activeClipId, activeInspectionClip, inspectionMeta?.actorId, syncTelemetry, calibration.resetPreview]);

  const stepTrack = useCallback((delta: number) => {
    if (surfaceView) {
      const t = stageRef.current?.getPlaybackTelemetry();
      if (t?.resolvedClipId && t.sampledTimeMs !== undefined && t.actorId === inspectionMeta?.actorId &&
          t.loadGeneration === inspectionMeta?.loadGeneration) {
        const mode = activeInspectionClip?.loopMode;
        const requested = t.requestedTimeMs ?? t.sampledTimeMs;
        const time = mode === 'Once' || mode === 'Hold' ? Math.min(requested, t.durationMs) : requested;
        seekTime(time + delta);
      }
    } else {
      seekFrame((telemetry?.localFrameIdx ?? 0) + delta, true);
    }
  }, [surfaceView, inspectionMeta, activeInspectionClip, seekFrame, seekTime, telemetry?.localFrameIdx]);

  const seekProgress = useCallback(
    (progress: number) => {
      if (!activeInspectionClip?.frameCount || surfaceView) return;
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      setPaused(true);
      stageRef.current?.sendPacket({ cmd: 'setPaused', paused: true });
      setDeformAmount(0);
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({
        cmd: 'seekActorClip',
        actor_id: actorId,
        clip_id: activeClipId,
        progress: Math.max(0, Math.min(0.9999, progress)),
        frame_index: null,
      });
      if (activeClipId !== activeInspectionClip.id) stageRef.current?.stepDeterministic(0);
      syncTelemetry();
    },
    [activeClipId, activeInspectionClip, inspectionMeta?.actorId, selectedAsset.actorId, surfaceView, syncTelemetry]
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
      if (importerOpen || exporterOpen || mcpModalOpen) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (calibration.view?.locked && ['KeyW','KeyS','KeyA','KeyD','KeyQ','KeyE','KeyR'].includes(e.code)) return;
      if (e.code === 'Space') {
        e.preventDefault();
        setPaused((p) => {
          const next = !p;
          stageRef.current?.sendPacket({ cmd: 'setPaused', paused: next });
          return next;
        });
      } else if (e.code === 'ArrowLeft' || e.code === 'ArrowRight') {
        e.preventDefault();
        stepTrack(e.code === 'ArrowLeft' ? -1 : 1);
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
  }, [
    calibration.view?.locked,
    exporterOpen,
    importerOpen,
    mcpModalOpen,
    resetCamera,
    stepTrack,
  ]);

  const replayMorph = () => {
    const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
    const clips = inspectionMeta?.clips ?? [];
    const prevValid = prevClipId !== '' && prevClipId !== activeClipId && clips.some((c) => c.id === prevClipId);
    const altClip = clips.find((c) => c.id !== activeClipId)?.id ?? clips[0]?.id ?? 'idle';
    const a = prevValid ? prevClipId : altClip;
    const b = activeClipId;
    const request = ++selectionRequestRef.current;
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
    stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
    stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: a });
    setTimeout(() => {
      if (request !== selectionRequestRef.current) return;
      if (a !== b) setPrevClipId(a);
      setActiveClipId(b);
      stageRef.current?.sendPacket({ cmd: 'playActorClip', actor_id: actorId, clip_id: b });
      animatePlayhead(durationMs);
      syncTelemetry();
    }, 60);
  };

  const selectAsset = useCallback((asset: StudioAsset) => {
    selectionRequestRef.current += 1;
    const hasBundle = Boolean(asset.bundleUrl || asset.bundleBytes);
    const isVideoCompare = asset.category === 'video-particle';
    setSelectedAssetId(asset.id);
    setViewMode(hasBundle ? 'live' : 'preview');
    setFallbackReason(
      hasBundle || isVideoCompare ? null : 'No .vxc bundle attached; showing preview/placeholder.'
    );
    if (asset.id === selectedAssetRef.current.id && asset.bundleBytes === selectedAssetRef.current.bundleBytes && hasBundle && viewModeRef.current === 'live') {
      refreshInspection();
      return;
    }
    clearInspection();
    setSocketSelections({});
    setSurfelOutlineOverride(null);
    setDeformAmount(0);
    setActiveClipId(asset.clips[0]?.id ?? 'idle');
    setPrevClipId('');
    setPaused(false);
    setTourPlaying(false);
    setClipPickerOpen(false);
    setDragMode(asset.defaultDragMode ?? (asset.category === '3d-voxel' ? 'orbit' : 'pan'));
    setParallaxStrength(asset.category === '2.5d-layer' ? 0.35 : 0.0);
    setActivePresetId(
      asset.defaultPreset ?? (asset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview')
    );
  }, [clearInspection, refreshInspection]);

  const handleUserSelectAsset = useCallback(
    (asset: StudioAsset) => {
      stopShowcase();
      selectAsset(asset);
    },
    [selectAsset, stopShowcase]
  );

  const handleImportVxc = async (file: File) => {
    stopShowcase();
    const request = ++selectionRequestRef.current;
    const bytes = new Uint8Array(await file.arrayBuffer());
    const imported = createImportedVxcAsset(file.name, bytes);
    setAssets((prev) => [...prev, imported]);
    if (request === selectionRequestRef.current) selectAsset(imported);
  };

  const handleMorphNext = useCallback(() => {
    stopShowcase();
    const list = assetsRef.current.filter((a) => Boolean(a.bundleUrl || a.bundleBytes));
    if (list.length < 2) return;
    const idx = list.findIndex((a) => a.id === selectedAssetRef.current.id);
    const next = list[(idx + 1) % list.length];
    if (!next) return;
    setMorphOnSwitch(true);
    selectAsset(next);
  }, [selectAsset, stopShowcase]);

  const runShowcase = useCallback(
    (id: ShowcaseId) => {
      stopShowcase();
      stopStoryboard();

      if (id === 'density') {
        setImporterAutoSample('image');
        setImporterOpen(true);
        return;
      }

      const runId = showcaseRunIdRef.current;
      const schedule = (delayMs: number, fn: () => void) => {
        const timerId = window.setTimeout(() => {
          if (showcaseRunIdRef.current !== runId) return;
          fn();
        }, delayMs);
        showcaseTimersRef.current.push(timerId);
      };

      setActiveShowcase(id);
      setPaused(false);
      stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });

      if (id === 'actions') {
        const current = selectedAssetRef.current;
        const currentLiveClipIds =
          stageRef.current?.getInspectionMeta()?.clips?.map((c) => c.id) ?? [];
        const currentClipIds =
          currentLiveClipIds.length > 0 ? currentLiveClipIds : current.clips.map((c) => c.id);
        const target =
          currentClipIds.length >= 2
            ? current
            : assetsRef.current.find((a) => a.id === 'shanhai-jiuwei') ?? current;
        const switched = target.id !== current.id;
        if (switched) {
          selectAsset(target);
        }

        const actionDurMs = 680;
        const beatMs = 1400;
        const targetClipIds = switched
          ? target.clips.map((c) => c.id)
          : currentClipIds;
        const sequence = pickActionsSequence(targetClipIds, 6);
        const totalBeats = sequence.length;

        setInspectorTab('motion');
        setClipMorph(true);
        setDurationMs(actionDurMs);
        setDeformAmount(0);
        stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
        pushTransitionConfig(
          curveRef.current,
          actionDurMs,
          subframeSmoothRef.current,
          true,
          arcStrengthRef.current
        );

        const resolveActor = () =>
          stageRef.current?.getInspectionMeta()?.actorId || target.actorId || 'hero_sprite';
        const t0 = switched ? 700 : 40;

        if (totalBeats > 0) {
          schedule(t0, () => {
            const actorId = resolveActor();
            const firstClip = sequence[0];
            const priorClip = activeClipIdRef.current;
            pushTransitionConfig(
              curveRef.current,
              actionDurMs,
              subframeSmoothRef.current,
              true,
              arcStrengthRef.current
            );
            stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
            if (priorClip && priorClip !== firstClip) {
              setPrevClipId(priorClip);
              setShowcaseCaption(
                langRef.current === 'zh'
                  ? `动作连播 1/${totalBeats} · ${priorClip} → ${firstClip} (${actionDurMs} ms)`
                  : `Action Chain 1/${totalBeats} · ${priorClip} → ${firstClip} (${actionDurMs} ms)`
              );
            } else {
              setPrevClipId('');
              setShowcaseCaption(
                langRef.current === 'zh'
                  ? `动作连播 1/${totalBeats} · ${firstClip} (${actionDurMs} ms 平滑切入)`
                  : `Action Chain 1/${totalBeats} · ${firstClip} (${actionDurMs} ms smooth lead-in)`
              );
            }
            setActiveClipId(firstClip);
            activeClipIdRef.current = firstClip;
            stageRef.current?.sendPacket({
              cmd: 'playActorClip',
              actor_id: actorId,
              clip_id: firstClip,
            });
            animatePlayhead(actionDurMs);
            syncTelemetry();
          });

          for (let i = 1; i < totalBeats; i++) {
            const prev = sequence[i - 1];
            const next = sequence[i];
            const stepNo = i + 1;
            schedule(t0 + i * beatMs, () => {
              const actorId = resolveActor();
              pushTransitionConfig(
                curveRef.current,
                actionDurMs,
                subframeSmoothRef.current,
                true,
                arcStrengthRef.current
              );
              setDeformAmount(0);
              stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
              setPrevClipId(prev);
              setActiveClipId(next);
              activeClipIdRef.current = next;
              stageRef.current?.sendPacket({
                cmd: 'playActorClip',
                actor_id: actorId,
                clip_id: next,
              });
              animatePlayhead(actionDurMs);
              syncTelemetry();
              setShowcaseCaption(
                langRef.current === 'zh'
                  ? `动作连播 ${stepNo}/${totalBeats} · ${prev} → ${next} (${actionDurMs} ms)`
                  : `Action Chain ${stepNo}/${totalBeats} · ${prev} → ${next} (${actionDurMs} ms)`
              );
            });
          }
        }

        const fxStart = t0 + Math.max(1, totalBeats) * beatMs;
        schedule(fxStart, () => {
          setEffectMode('shatter');
          setDeformAmount(0);
          stageRef.current?.sendPacket({ cmd: 'triggerShatter' });
          animatePlayhead(2800);
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '粒子炸开 · 全素材通用 GPU 特效（2D / 2.5D / 3D）'
              : 'Particle Shatter · Universal GPU VFX (2D / 2.5D / 3D)'
          );
        });

        schedule(fxStart + 3000, () => {
          setEffectMode('implode');
          setDeformAmount(0);
          stageRef.current?.sendPacket({ cmd: 'triggerImplode' });
          animatePlayhead(2800);
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '归于一点 · 全素材通用粒子聚拢特效'
              : 'Singularity Implode · Universal particle convergence VFX'
          );
        });

        schedule(fxStart + 6000, () => {
          setActiveShowcase(null);
          setShowcaseCaption('');
          setStatusText('Showcase complete · Multi-action chaining + particle VFX');
        });
        return;
      }

      if (id === 'morph') {
        setMorphOnSwitch(true);
        setDurationMs(720);
        setNightBlend(0);
        stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: 0 });
        const findById = (targetId: string) =>
          assetsRef.current.find((a) => a.id === targetId);

        const stepTo = (targetId: string, style: number, caption: string) => {
          const target = findById(targetId);
          setMorphStyle(style);
          setShowcaseCaption(caption);
          if (target) {
            if (selectedAssetRef.current.id !== target.id) {
              selectAsset(target);
            } else {
              setNightBlend(0);
              stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: 0 });
            }
          }
        };

        stepTo(
          'shanhai-jiuwei',
          0,
          langRef.current === 'zh'
            ? '1/4 · 九尾小灵狐 (2.5D) — 流散粒子过渡'
            : '1/4 · Nine-Tailed Fox (2.5D) — Flow particle stream'
        );
        schedule(1800, () =>
          stepTo(
            'shanhai-yinglong',
            1,
            langRef.current === 'zh'
              ? '2/4 · 云翼小应龙 (2.5D) — 旋涡螺旋变形'
              : '2/4 · Winged Yinglong (2.5D) — Vortex spiral morph'
          )
        );
        schedule(4400, () =>
          stepTo(
            'factory-nailong_3d',
            2,
            langRef.current === 'zh'
              ? '3/4 · 3D 奶龙 (3D PBR) — 2.5D → 3D 粒子重构'
              : '3/4 · 3D Nailong (3D PBR) — Reform 2.5D → 3D'
          )
        );
        schedule(7000, () =>
          stepTo(
            'shanhai-baize',
            0,
            langRef.current === 'zh'
              ? '4/4 · 白泽小玉兽 (2.5D) — 3D → 2.5D 流散回归'
              : '4/4 · Jade Baize (2.5D) — Flow 3D → 2.5D return'
          )
        );
        schedule(9300, () => {
          setActiveShowcase(null);
          setShowcaseCaption('');
          setStatusText('Showcase complete · Cross-asset particle morph');
        });
        return;
      }

      if (id === 'agent') {
        const current = selectedAssetRef.current;
        const hasAgentClips = current.id.startsWith('shanhai-');
        const target =
          hasAgentClips
            ? current
            : assetsRef.current.find((a) => a.id === 'shanhai-jiuwei') ?? current;
        const switched = target.id !== current.id;
        if (switched) {
          selectAsset(target);
        }
        setInspectorTab('motion');
        requestAnimationFrame(() => {
          document
            .getElementById('voxlet-pixel-agent-section')
            ?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
        });

        const resolveActor = () =>
          stageRef.current?.getInspectionMeta()?.actorId || target.actorId || 'hero_sprite';
        const t0 = switched ? 700 : 40;

        schedule(t0, () => {
          const meta = stageRef.current?.getInspectionMeta();
          const clipIds = meta?.clips?.map((c) => c.id) ?? target.clips.map((c) => c.id);
          const spec = buildAgentStateMachineSpec(
            'expressive',
            clipIds,
            'thinking',
            secondaryMotionEnabledRef.current
          );
          setStateMachinePreset('expressive');
          setStateMachineActive(true);
          stageRef.current?.sendPacket({ cmd: 'setAgentStateMachine', spec });
          setNightBlend(0);
          stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: 0 });
          setAudioLevel(0);
          stageRef.current?.sendPacket({ cmd: 'setAudioLevel', actor_id: resolveActor(), level: 0 });

          const actorId = resolveActor();
          setAgentState('thinking');
          stageRef.current?.sendPacket({ cmd: 'setAgentState', actor_id: actorId, state: 'thinking' });
          setLastEmotion('idea');
          stageRef.current?.sendPacket({
            cmd: 'setEmotion',
            actor_id: actorId,
            emotion: 'idea',
            intensity: 1.0,
          });
          showSpeechBubble(
            langRef.current === 'zh' ? '正在分析体素场景...' : 'Analyzing voxel scene...',
            '💡',
            2100,
            actorId
          );
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '智能体 1/5 · 思考 — 灵感粒子与气泡'
              : 'Agent 1/5 · Thinking — Idea burst & speech bubble'
          );
        });

        schedule(t0 + 2300, () => {
          const actorId = resolveActor();
          setAgentState('coding');
          stageRef.current?.sendPacket({ cmd: 'setAgentState', actor_id: actorId, state: 'coding' });
          showSpeechBubble(
            langRef.current === 'zh' ? '正在编译 .vxc...' : 'Compiling .vxc...',
            '⚡',
            2100,
            actorId
          );
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '智能体 2/5 · 编程 — 编译 .vxc 场景包'
              : 'Agent 2/5 · Coding — Compiling .vxc bundle'
          );
        });

        schedule(t0 + 4600, () => {
          const actorId = resolveActor();
          setAgentState('talking');
          stageRef.current?.sendPacket({ cmd: 'setAgentState', actor_id: actorId, state: 'talking' });
          setAudioLevel(0.75);
          stageRef.current?.sendPacket({ cmd: 'setAudioLevel', actor_id: actorId, level: 0.75 });
          showSpeechBubble(
            langRef.current === 'zh' ? '你好，欢迎使用 Voxlet！' : 'Hello from Voxlet!',
            '💬',
            2100,
            actorId
          );
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '智能体 3/5 · 说话 — 75% 口型同步与对话气泡'
              : 'Agent 3/5 · Talking — 75% lip-sync audio & speech bubble'
          );
        });

        schedule(t0 + 6900, () => {
          const actorId = resolveActor();
          setAudioLevel(0);
          stageRef.current?.sendPacket({ cmd: 'setAudioLevel', actor_id: actorId, level: 0 });
          setAgentState('celebrate');
          stageRef.current?.sendPacket({ cmd: 'setAgentState', actor_id: actorId, state: 'celebrate' });
          setLastEmotion('sparkle');
          stageRef.current?.sendPacket({
            cmd: 'setEmotion',
            actor_id: actorId,
            emotion: 'sparkle',
            intensity: 1.0,
          });
          showSpeechBubble(
            langRef.current === 'zh' ? '发布完成！✨' : 'Ship it! ✨',
            '🎉',
            1900,
            actorId
          );
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '智能体 4/5 · 庆祝 — 闪耀与爱心粒子爆发'
              : 'Agent 4/5 · Celebrate — Sparkle & love emotion burst'
          );
        });

        schedule(t0 + 7550, () => {
          const actorId = resolveActor();
          setLastEmotion('love');
          stageRef.current?.sendPacket({
            cmd: 'setEmotion',
            actor_id: actorId,
            emotion: 'love',
            intensity: 1.0,
          });
        });

        schedule(t0 + 9100, () => {
          const actorId = resolveActor();
          setAgentState('sleeping');
          stageRef.current?.sendPacket({ cmd: 'setAgentState', actor_id: actorId, state: 'sleeping' });
          setLastEmotion('sleepy');
          stageRef.current?.sendPacket({
            cmd: 'setEmotion',
            actor_id: actorId,
            emotion: 'sleepy',
            intensity: 1.0,
          });
          setNightBlend(1.0);
          stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: 1.0 });
          showSpeechBubble(
            langRef.current === 'zh' ? '晚安... 夜间微光已开启' : 'Zzz... night aura on',
            '💤',
            2200,
            actorId
          );
          setShowcaseCaption(
            langRef.current === 'zh'
              ? '智能体 5/5 · 休眠 — 夜间自发光与静息状态'
              : 'Agent 5/5 · Sleeping — Night emissive aura & rest'
          );
        });

        schedule(t0 + 11500, () => {
          setActiveShowcase(null);
          setShowcaseCaption('');
          setStatusText('Showcase complete · Agent interaction flow');
        });
        return;
      }

      if (id === 'hd2d') {
        const current = selectedAssetRef.current;
        const target =
          current.category === '2.5d-layer'
            ? current
            : assetsRef.current.find((a) => a.id === 'shanhai-jiuwei') ?? current;
        const switched = target.id !== current.id;
        if (switched) {
          selectAsset(target);
        }
        setInspectorTab('stage');
        setTransparentBg(false);
        setSpriteLighting(0.85);
        setParallaxStrength(0.45);
        setDofStrength(0.42);
        setNightBlend(0);
        stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: 0 });
        setShowcaseCaption(
          langRef.current === 'zh'
            ? 'HD-2D · 光照 85% · 视差 45% · 景深 42% · 渐入夜景'
            : 'HD-2D · Lighting 85% · Parallax 45% · DoF 42% · Transitioning to Night'
        );

        const startDelay = switched ? 450 : 60;
        schedule(startDelay, () => {
          setParallaxStrength(0.45);
          setTourPlaying(true);
          stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: true });

          const rampStart = performance.now();
          const rampMs = 3200;
          const stepNight = (now: number) => {
            if (showcaseRunIdRef.current !== runId) return;
            const u = Math.min(1, (now - rampStart) / rampMs);
            const eased = u < 0.5 ? 2 * u * u : 1 - Math.pow(-2 * u + 2, 2) / 2;
            setNightBlend(eased);
            stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: eased });
            if (u < 1) {
              showcaseRafRef.current = requestAnimationFrame(stepNight);
            } else {
              showcaseRafRef.current = null;
              setShowcaseCaption(
                langRef.current === 'zh'
                  ? 'HD-2D 夜景巡航 · 2.5D 景深视差与夜间自发光'
                  : 'HD-2D Night Tour · 2.5D depth parallax & night emissive glow'
              );
            }
          };
          showcaseRafRef.current = requestAnimationFrame(stepNight);
        });

        schedule(startDelay + 9200, () => {
          setTourPlaying(false);
          stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: false });
          setActiveShowcase(null);
          setShowcaseCaption('');
          setStatusText('Showcase complete · HD-2D night tour');
        });
      }
    },
    [
      animatePlayhead,
      pushTransitionConfig,
      selectAsset,
      showSpeechBubble,
      stopShowcase,
      stopStoryboard,
      syncTelemetry,
    ]
  );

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

  const convertMeshToSurfelVxc = useCallback(
    (
      bytes: Uint8Array,
      id: string,
      resolution: number,
      outlineEnabled: boolean,
      retargetPresets = false
    ) =>
      stageRef.current?.convertMeshToSurfelVxc(
        bytes,
        id,
        resolution,
        outlineEnabled,
        retargetPresets
      ) ?? null,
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
      stopShowcase();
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
      } else {
        setFallbackReason('WASM converter unavailable; showing pixelized preview.');
        setStatusText(`${name} | preview only`);
      }
    },
    [selectAsset, stopShowcase]
  );

  const handleConvertMesh = useCallback(
    (name: string, vxcBytes: Uint8Array | null, specBadge: string, cliCmd: string) => {
      stopShowcase();
      const converted = createConvertedAsset({
        label: name,
        category: '3d-voxel',
        specBadge: vxcBytes ? specBadge : `${specBadge} (placeholder)`,
        bundleBytes: vxcBytes ?? undefined,
        previewUrl: VOXEL_3D_PLACEHOLDER_SVG,
        notice: vxcBytes
          ? `Baked 3D mesh in-browser: ${name} · ${(vxcBytes.byteLength / 1024).toFixed(1)} KB .vxc`
          : `CLI required · Run: ${cliCmd}`,
        upscale: 1,
      });
      setAssets((prev) => [...prev, converted]);
      selectAsset(converted);
      if (vxcBytes) {
        setStatusText(`${name} | 3D baked`);
      } else {
        setFallbackReason('WASM 3D baker unavailable; copy CLI command from importer.');
        setStatusText(`${name} | CLI required`);
      }
    },
    [selectAsset, stopShowcase]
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
          cmd: 'setSurfelStyle',
          outline: surfelOutlineOverride,
          lod_bias: surfelLodBias,
          use_compute_skin: surfelComputeSkin,
        });
        stageRef.current?.sendPacket({
          cmd: 'setSecondaryMotion',
          enabled: secondaryMotionEnabled,
          breathing_amp: secondaryMotionEnabled ? 0.35 : 0,
          sway_amp: secondaryMotionEnabled ? 0.035 : 0,
        });
        if (!secondaryMotionEnabled) {
          stageRef.current?.sendPacket({
            cmd: 'setLookAt',
            actor_id: '*',
            x: 0,
            y: 0,
          });
        }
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
        const ready = refreshInspection();
        if (ready?.actors?.some(actor => actor.layerCanvas)) {
          setInspectorTab('motion');
          const selected = selectedAssetRef.current;
          if (!selected.hasLiveLayers) {
            setAssets(prev => prev.map(a => a.id === selected.id ? { ...a, hasLiveLayers: true } : a));
          }
        }
        scheduleThumbnailCapture(selectedAssetRef.current.id);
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
    if (inspectionMeta) {
      return inspectionMeta.clips.map((c) => ({
        id: c.id,
        label: localizeClipFriendly(c.id, formatClipLabel(c.id), lang),
        lengthLabel: surfaceView || !c.frameCount ? `${c.durationMs} ms` : `${c.frameCount}f`,
      }));
    }
    return selectedAsset.clips.map((c) => ({
      id: c.id,
      label: localizeClipFriendly(c.id, c.label, lang),
      lengthLabel: `${c.frames}f`,
    }));
  }, [inspectionMeta, surfaceView, lang, selectedAsset.clips]);

  const availableClipIds = useMemo(() => clipList.map((c) => c.id), [clipList]);
  const availablePresetIds = useMemo(() => {
    const ids = (selectedAsset.cameraPresets ?? []).map((p) => p.id);
    return ids.length > 0 ? ids : ['sprite_overview', 'surface_overview'];
  }, [selectedAsset.cameraPresets]);
  const availableAssetsForStoryboard = useMemo(
    () =>
      assets.map((a) => ({
        id: a.id,
        title: localizeAssetLabel(a.id, a.label, lang),
        bundleUrl: a.bundleUrl,
      })),
    [assets, lang]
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
              breathing_amp: secondaryMotionEnabled ? 0.35 : 0,
              breathing_hz: 0.45,
              sway_amp_rad: secondaryMotionEnabled ? 0.035 : 0,
              sway_hz: 0.32,
              squash_strength: secondaryMotionEnabled ? 0.025 : 0,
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
        gridTemplateRows: `46px 1fr ${timelineHeight}px`,
        height: '100vh',
        width: '100vw',
        background: COLORS.bgApp,
        color: COLORS.textPrimary,
        fontFamily: SANS,
        overflow: 'hidden',
      }}
    >
      <TopBar
        selectedAsset={selectedAsset}
        inspectionMeta={inspectionMeta}
        viewMode={viewMode}
        fps={fps}
        activeShowcase={activeShowcase}
        onRunShowcase={runShowcase}
        onStopShowcase={stopShowcase}
        onChangeViewMode={(m) => {
          setViewMode(m);
          if (m === 'live') setFallbackReason(null);
        }}
        onOpenExporter={() => setExporterOpen(true)}
        onOpenMcpModal={() => setMcpModalOpen(true)}
      />

      <div
        style={{
          display: 'grid',
          gridTemplateColumns: '256px 1fr 292px',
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
          onSelectAsset={handleUserSelectAsset}
          onOpenImporter={() => {
            setImporterAutoSample(null);
            setImporterOpen(true);
          }}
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
          morphOnSwitch={!calibration.project && morphOnSwitch}
          morphDurationMs={durationMs}
          morphStyle={morphStyle}
          dragMode={dragMode}
          tourPlaying={tourPlaying}
          statusText={statusText}
          fallbackReason={fallbackReason}
          activeClipId={activeClipId}
          telemetry={telemetry}
          surfaceView={surfaceView && inspectionMeta !== null && !layerView}
          layerPreview={layerView?.preview}
          clips={clipList}
          clipPickerOpen={clipPickerOpen}
          activeShowcase={activeShowcase}
          showcaseCaption={showcaseCaption}
          onRunShowcase={runShowcase}
          onStopShowcase={stopShowcase}
          onEvents={handleEvents}
          onFpsSample={setFps}
          onError={(msg) => {
            setFallbackReason(msg);
            setViewMode('preview');
          }}
          onToggleMorphOnSwitch={() => setMorphOnSwitch((v) => !v)}
          onCycleMorphStyle={() => setMorphStyle((s) => (s + 1) % 3)}
          onMorphNext={handleMorphNext}
          onTriggerShatter={handleTriggerShatter}
          onTriggerImplode={handleTriggerImplode}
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
          onLookAt={
            secondaryMotionEnabled
              ? (x, y) => {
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
                }
              : undefined
          }
          calibrationView={calibration.view}
          showCalibrationOverlay={calibration.showOverlay}
          onMoveCalibrationAnchor={calibration.move}
        />

        <InspectorPanel
          activeTab={inspectorTab}
          onChangeTab={setInspectorTab}
          layers={inspectionMeta?.actors?.some(actor => actor.layerCanvas) && (
            <LayerPanel key={cacheEpoch} stage={stageRef} meta={inspectionMeta} telemetry={telemetry}
              view={layerView} onSelectActor={handleSelectInspectActor} sync={syncTelemetry} />
          )}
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
          prevClipId={prevClipId}
          clips={clipList}
          sockets={inspectionMeta?.sockets ?? []}
          socketSelections={socketSelections}
          onSetSocketPart={handleSetSocketPart}
          telemetry={telemetry}
          actionsShowcaseActive={activeShowcase === 'actions'}
          agentShowcaseActive={activeShowcase === 'agent'}
          cameraLocked={calibration.view?.locked}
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
          onMorphNext={handleMorphNext}
          onSetDurationMs={setDurationMs}
          onSetArcStrength={setArcStrength}
          onTriggerShatter={handleTriggerShatter}
          onTriggerImplode={handleTriggerImplode}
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
          onSelectClip={triggerClip}
          onToggleActionsShowcase={() => {
            if (activeShowcase === 'actions') {
              stopShowcase();
            } else {
              runShowcase('actions');
            }
          }}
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
          surfelPoints={inspectionMeta?.sceneStats?.surfelPoints ?? 0}
          surfelVramBytes={inspectionMeta?.sceneStats?.surfelVramBytes ?? 0}
          surfelOutline={surfelOutlineOverride ?? inspectionMeta?.sceneStats?.surfelOutline ?? false}
          surfelLodBias={surfelLodBias}
          surfelComputeSkin={surfelComputeSkin}
          onSetSurfelOutline={setSurfelOutlineOverride}
          onSetSurfelLodBias={setSurfelLodBias}
          onSetSurfelComputeSkin={setSurfelComputeSkin}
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
            if (paused) {
              stageRef.current?.stepDeterministic(0);
              syncTelemetry();
            }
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
          calibration={calibration.panel}
        />
      </div>

      <TimelineDock
        height={timelineHeight}
        onResizeHeight={setTimelineHeight}
        selectedAsset={selectedAsset}
        meta={inspectionMeta}
        cardCodec={inspectionMeta?.cardCodec}
        cardPaletteColors={inspectionMeta?.cardPaletteColors}
        activeClip={activeInspectionClip}
        telemetry={telemetry}
        frameParticles={frameParticles}
        surfaceView={surfaceView}
        onSurfaceView={inspection.setSurfaceView}
        pose={inspection.pose}
        poseScope={inspection.poseScope}
        onPoseScope={inspection.setPoseScope}
        poseTools={{ onSetParam: inspection.setParameter, compare: inspection.compare,
          onCompare: inspection.setCompare, comparison: inspection.comparison }}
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
        onSeekTime={seekTime}
        onStep={stepTrack}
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
        onClose={() => {
          setImporterOpen(false);
          setImporterAutoSample(null);
        }}
        onImportVxc={handleImportVxc}
        onConvertImage={handleConvertImage}
        onConvertMesh={handleConvertMesh}
        convertImageToVxc={convertImageToVxc}
        convertMeshToVxc={convertMeshToVxc}
        convertMeshToSurfelVxc={convertMeshToSurfelVxc}
        autoLoadSample={importerAutoSample}
        onAutoLoadConsumed={() => setImporterAutoSample(null)}
      />

      <McpSpatialModal
        open={mcpModalOpen}
        onClose={() => setMcpModalOpen(false)}
        selectedAsset={selectedAsset}
        inspectionMeta={inspectionMeta}
        activePresetId={activePresetId}
        viewMode={viewMode}
      />

      <VideoExportModal
        open={exporterOpen}
        previewSize={layerView?.preview.size}
        onClose={() => setExporterOpen(false)}
        renderSourceCanvas={(snapshot) => {
          const stage = stageRef.current;
          // Selection clears inspection until the new bundle reports ready.
          // The canvas can still contain the previous asset during that gap.
          if (!stage || !inspectionMeta || viewMode !== 'live') return null;
          // A presented WebGPU canvas no longer holds the frame visible on screen.
          // Redraw without advancing the selected actor or replaying the storyboard.
          if (snapshot && calibration.project) {
            const input = captureTake(stage, calibration.project.source.entity_id);
            renderTake(stage, calibration.project, input);
          } else {
            stage.stepDeterministic(0);
          }
          return stage.getCanvasElement();
        }}
        requireExactReplay={calibrating}
        storyboard={calibration.project ? {
          ...storyboard, aspect: 'square1x1', duration_ms: activeInspectionClip?.durationMs ?? 1800,
          events: [],
        } : storyboard}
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
