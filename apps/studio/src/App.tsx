import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  VoxletEngineEvent,
  VoxletStageHandle,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import { supportsVoxletExport } from '@voxlet/web';
import { STAGE_ASSETS } from './registries/featured';
import {
  ACTION_DURATION_MS, demoTarget, type ShatterOrImplode, playActions, playAgent, playMorph, playNightTour, useShowcase,
} from './features/showcase';
import { VideoExportModal } from './features/exporter';
import {
  ExampleGallery, MaterialPanel, ProjectPanel, ProjectStatus, useStudioProjects, useWardrobe, Wardrobe,
} from './features/projects';
import {
  EMPTY_STORYBOARD, drawingSceneTime, eventPacket, restoreScene, seekScope, timelineSeek,
  type SceneState, type SeekScope,
} from './playback';
import { TopBar, type ViewMode } from './features/header';
import { AssetImporterModal } from './features/importer';
import { ActorParticles, InspectorPanel, PerformanceCard, McpSpatialModal, useAgentControls, type CubicBezierCurve } from './features/inspector';
import { MaterialsPanel, type AssetFilter, type AssetViewMode } from './features/materials';
import { TimelineDock, useActorInspection, type DockMode } from './features/timeline';
import {
  StageViewport,
  LayerPanel, useLayerPreview, type LayerPartSelection,
  useCalibration, captureTake, renderTake, takeAt, type Take,
} from './features/viewport';
import {
  BUILTIN_ASSETS,
  DEMO_ASSETS,
  STYLE_ASSETS,
  pickActionsSequence,
  type ShowcaseId,
  VOXEL_3D_PLACEHOLDER_SVG,
  createConvertedAsset,
  createImportedVxcAsset,
  defaultInspectorTabForCategory,
  formatClipLabel,
  loadFactoryAssets,
  loadVideoShowcaseAssets,
  preparedAssets,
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

export const App: React.FC<{ initialAsset?: string }> = ({ initialAsset }) => {
  const { lang } = useI18n();
  const stageRef = useRef<VoxletStageHandle | null>(null);

  // Asset library state (driven by unified assetRegistry)
  const [assets, setAssets] = useState<StudioAsset[]>(() =>
    [...BUILTIN_ASSETS, ...STAGE_ASSETS.filter(item => item.id === initialAsset)]);
  const playbackAssets = useMemo(() => [...assets, ...DEMO_ASSETS], [assets]);
  const [collection, setCollection] = useState<'loading' | 'ready' | 'missing'>('loading');
  const [selectedAssetId, setSelectedAssetId] = useState<string>(() =>
    playbackAssets.find(a => a.id === initialAsset && !a.study)?.id ?? 'shanhai-jiuwei');
  const [assetFilter, setAssetFilter] = useState<AssetFilter>('all');
  const [assetSearch, setAssetSearch] = useState<string>('');
  const [assetViewMode, setAssetViewMode] = useState<AssetViewMode>('grid2');
  const [clipPickerOpen, setClipPickerOpen] = useState<boolean>(false);
  const [importerOpen, setImporterOpen] = useState<boolean>(false);
  const [importerAutoSample, setImporterAutoSample] = useState<'image' | 'glb' | null>(null);
  const [exporterOpen, setExporterOpen] = useState<boolean>(false);
  const [mcpModalOpen, setMcpModalOpen] = useState<boolean>(false);
  const [inspectorTab, setInspectorTab] = useState<InspectorTabId>(() =>
    defaultInspectorTabForCategory(BUILTIN_ASSETS[0].category)
  );
  const [dockMode, setDockMode] = useState<DockMode>('frames');

  const selectedAsset = useMemo(
    () => playbackAssets.find((a) => a.id === selectedAssetId) ?? playbackAssets[0],
    [playbackAssets, selectedAssetId]
  );

  const assetCounts = useMemo(() => {
    const counts: Record<AssetFilter, number> = {
      all: assets.length,
      '2d-sprite': 0,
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
        localizeAssetLabel(a, 'zh').toLowerCase().includes(q) ||
        a.study?.title[1].toLowerCase().includes(q) ||
        a.study?.keywords?.toLowerCase().includes(q) ||
        a.specBadge.toLowerCase().includes(q) ||
        a.notice.toLowerCase().includes(q)
      );
    });
  }, [assets, assetFilter, assetSearch]);

  // Engine & viewport state
  const [viewMode, setViewMode] = useState<ViewMode>('live');
  const [fallbackReason, setFallbackReason] = useState<string | null>(null);
  const [fps, setFps] = useState<number | null>(null);
  const readPerformance = useRef<(() => void) | null>(null);
  const [paused, setPaused] = useState(false);
  const [nightBlend, setNightBlend] = useState(0);
  const [timeScale, setTimeScale] = useState(1);
  const [scope, setScope] = useState<SeekScope>('group');
  const [activeClipId, setActiveClipId] = useState<string>('idle');
  const [prevClipId, setPrevClipId] = useState<string>('');
  const activeClipIdRef = useRef<string>(activeClipId);
  activeClipIdRef.current = activeClipId;
  const [statusText, setStatusText] = useState<string>('initializing wgpu...');
  const [timelineHeight, setTimelineHeight] = useState<number>(172);
  const [boardHeight, setBoardHeight] = useState(236);
  const dockHeight = dockMode === 'storyboard' ? boardHeight : timelineHeight;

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
  const [fitFrame, setFitFrame] = useState(false);
  const [spriteLighting, setSpriteLighting] = useState<number>(0.5);
  const [parallaxStrength, setParallaxStrength] = useState<number>(0.0);
  const [dofStrength, setDofStrength] = useState<number>(0.0);
  const [surfelOutlineOverride, setSurfelOutlineOverride] = useState<boolean | null>(null);
  const [surfelLodBias, setSurfelLodBias] = useState<number>(1.0);
  const [surfelComputeSkin, setSurfelComputeSkin] = useState<boolean>(false);
  const agent = useAgentControls(stageRef, setStatusText);
  const { secondary: secondaryMotionEnabled, setSecondary: setSecondaryMotionEnabled,
    setActive: setStateMachineActive } = agent;
  const inspection = useActorInspection({
    stage: stageRef,
    live: viewMode === 'live',
    paused,
    timelineVisible: dockMode === 'frames' && !exporterOpen,
    onBubble: agent.setEngineBubble,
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
  React.useLayoutEffect(() => {
    setFps(null);
  }, [selectedAssetId, selectedAsset.bundleUrl, selectedAsset.bundleBytes, viewMode, inspectionMeta?.loadGeneration]);
  const layerView = useLayerPreview(inspectionMeta);
  const [layerPart, setLayerPart] = useState<LayerPartSelection>();
  const wardrobe = useWardrobe(stageRef, inspectionMeta, refreshInspection, setStatusText);

  // Storyboard director sequence state
  const [previousBoard, setPreviousBoard] = useState<VoxletStoryboardSequence>();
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
  const savedBoards = useRef(new Map<string, VoxletStoryboardSequence>());
  const restoredScenes = useRef(new Map<string, SceneState>());
  const lastLookAtAtRef = useRef<number>(0);
  // Async imports, storyboard morphs and delayed replays share the same selection.
  const selectionRequestRef = useRef(0);
  const changeTour = useCallback((playing: boolean) => {
    setTourPlaying(playing);
    stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing });
  }, []);
  const changeNight = useCallback((value: number) => {
    setNightBlend(value);
    stageRef.current?.sendPacket({ cmd: 'setNightBlend', value });
  }, []);
  const { activeShowcase, showcaseCaption, beginShowcase, stopShowcase } = useShowcase(changeTour, setStatusText);
  // Only skip saving the draft for the scene already being demonstrated.
  const activeShowcaseRef = useRef(activeShowcase);
  activeShowcaseRef.current = activeShowcase;
  const capturedThumbIdsRef = useRef<Set<string>>(new Set());
  const thumbCaptureTimersRef = useRef<number[]>([]);
  const playbackAssetsRef = useRef(playbackAssets);
  playbackAssetsRef.current = playbackAssets;
  const selectedAssetRef = useRef<StudioAsset>(selectedAsset);
  selectedAssetRef.current = selectedAsset;
  const viewModeRef = useRef<ViewMode>(viewMode);
  viewModeRef.current = viewMode;
  const pausedRef = useRef<boolean>(paused);
  pausedRef.current = paused;
  const storyboardRef = useRef<VoxletStoryboardSequence>(storyboard);
  storyboardRef.current = storyboard;
  const exportSavedPausedRef = useRef<boolean>(false);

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
  const projectAssets = useMemo(() => playbackAssets.filter(a => !calibration.owns(a.id)), [playbackAssets, calibration.owns]);
  const projects = useStudioProjects({
    stage: stageRef, asset: selectedAsset, assets: projectAssets, meta: inspectionMeta, board: storyboard,
    calibration: calibrating, stopDemo: stopShowcase, status: setStatusText,
    settings: {
      night: nightBlend, upscale: effectivePixelUpscale, secondary: secondaryMotionEnabled, fitFrame,
      transition: { ...curve, duration_ms: durationMs, subframe_smooth: subframeSmooth,
        clip_morph: clipMorph, arc_strength: arcStrength },
      style: { transparent_bg: transparentBg, parallax_strength: parallaxStrength,
        dof_strength: dofStrength, sprite_lighting: spriteLighting },
      surface: { outline: surfelOutlineOverride, lod_bias: surfelLodBias, use_compute_skin: surfelComputeSkin },
    },
    addTargets: targets => setAssets(prev => [...targets, ...prev]),
    open: (sources, board, scene) => {
      const [primary] = sources;
      savedBoards.current.set(primary.id, board);
      restoredScenes.current.set(primary.id, scene);
      setAssets(prev => [...sources, ...prev]);
      selectAsset(primary);
      setInspectorTab('create');
      setDockMode('storyboard');
    },
  });
  const { cache, downloadCount } = projects;
  const [cacheBytes, setCacheBytes] = useState(0);
  useEffect(() => {
    const boards = [...savedBoards.current.values(), storyboard];
    if (previousBoard) boards.push(previousBoard);
    const { bytes, evicted } = cache.trim(projectAssets, selectedAssetId, boards);
    setCacheBytes(bytes);
    if (evicted.size) setAssets(prev => prev.map(a => a.study && evicted.has(a.id)
      ? { ...a, bundleBytes: undefined, drawing: undefined } : a));
  }, [cache, downloadCount, projectAssets, selectedAssetId, storyboard, previousBoard]);

  const { cancel: stopStoryboard, preview, draft } = projects;
  const playStoryboard = () => { void preview.play(storyboard); };
  const changeBoard = (next: VoxletStoryboardSequence, undo = false) => {
    stopStoryboard();
    setPreviousBoard(undo ? undefined : storyboardRef.current);
    setStoryboard(next);
    setTransparentBg(next.transparent_bg);
    setDockMode('storyboard');
  };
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
      throw Error('Missing calibration playback');
    },
    [calibration.project, inspectionMeta]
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
    const controller = new AbortController();
    const { signal } = controller;
    fetch(assetUrl('playground/index.json'), { signal })
      .then(response => {
        if (!response.ok) throw Error('Playground collection not prepared');
        return response.json();
      })
      .then(records => {
        if (signal.aborted) return;
        const prepared = preparedAssets(records, assetUrl);
        setAssets(prev => [...prev, ...prepared]);
        setCollection('ready');
      })
      .catch(() => { if (!signal.aborted) setCollection('missing'); });
    return () => controller.abort();
  }, []);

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
        ...STYLE_ASSETS.map(a => a.id),
        'factory-claude_pet',
        'factory-gemini_pet',
        'factory-qwen_pet',
        'factory-gpt_pet',
        'factory-kimi_pet',
        'factory-glm_pet',
        'factory-grok_pet',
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
      clearThumbCaptureTimers();
    };
  }, [clearThumbCaptureTimers]);

  useEffect(() => {
    if (viewMode !== 'live') return;
    if (selectedAssetId.startsWith('converted-') || selectedAssetId.startsWith('import-')) {
      scheduleThumbnailCapture(selectedAssetId);
    }
  }, [selectedAssetId, viewMode, scheduleThumbnailCapture]);

  const handleSelectInspectActor = useCallback((actorId: string) => {
    selectionRequestRef.current += 1;
    stopStoryboard();
    stopShowcase();
    setPrevClipId('');
    setActiveClipId('');
    return refreshInspection(actorId);
  }, [refreshInspection, stopShowcase, stopStoryboard]);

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

  const resume = useCallback(() => {
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
  }, []);

  const triggerEffect = useCallback((event: ShatterOrImplode) => {
    setEffectMode(event.kind === 'trigger_shatter' ? 'shatter' : 'implode');
    setDeformAmount(0);
    stageRef.current?.sendPacket(eventPacket(event, ''));
    animatePlayhead(2800);
  }, [animatePlayhead]);

  const clearGlobalParticles = () => {
    setDeformAmount(0);
    stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
  };

  const handleTriggerShatter = () => { resume(); triggerEffect({ kind: 'trigger_shatter' }); };
  const handleTriggerImplode = () => { resume(); triggerEffect({ kind: 'trigger_implode' }); };

  const targeting = seekScope(inspectionMeta, scope);
  const linked = targeting !== 'actor';

  const seekTime = useCallback((timeMs: number, autoPause = true) => {
    const stage = stageRef.current;
    const ms = Math.round(Math.max(0, timeMs));
    if (!stage || !inspectionMeta?.actorId || !activeInspectionClip || !Number.isSafeInteger(ms)) return;
    calibration.resetPreview.current?.();
    if (autoPause) {
      setPaused(true);
      stage.sendPacket({ cmd: 'setPaused', paused: true });
    }
    stage.sendPacket(timelineSeek(inspectionMeta, activeClipId, ms, targeting));
    stage.stepDeterministic(0);
    syncTelemetry();
  }, [activeClipId, activeInspectionClip, inspectionMeta, targeting, syncTelemetry, calibration.resetPreview]);

  const seekFrame = useCallback(
    (localIdx: number, autoPause = false) => {
      if (!activeInspectionClip?.frameCount || surfaceView) return;
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      const maxIdx = activeInspectionClip.frameCount - 1;
      const clamped = Math.max(0, Math.min(maxIdx, localIdx));
      const keyTime = activeInspectionClip.keyframeTimesMs?.[clamped];
      if (linked && inspectionMeta && keyTime !== undefined)
        return seekTime(drawingSceneTime(inspectionMeta, activeInspectionClip, keyTime), autoPause);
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
    [activeClipId, activeInspectionClip, inspectionMeta, selectedAsset.actorId, surfaceView, syncTelemetry, linked, seekTime]
  );

  const stepTrack = useCallback((delta: number) => {
    if (surfaceView) {
      const t = stageRef.current?.getPlaybackTelemetry();
      if (t?.resolvedClipId && t.sampledTimeMs !== undefined && t.actorId === inspectionMeta?.actorId &&
          t.loadGeneration === inspectionMeta?.loadGeneration) {
        if (linked && t.sceneTimeMs !== undefined) return seekTime(t.sceneTimeMs + delta);
        const mode = activeInspectionClip?.loopMode;
        const requested = t.requestedTimeMs ?? t.sampledTimeMs;
        const time = mode === 'Once' || mode === 'Hold' ? Math.min(requested, t.durationMs) : requested;
        seekTime(time + delta);
      }
    } else {
      seekFrame((telemetry?.localFrameIdx ?? 0) + delta, true);
    }
  }, [surfaceView, inspectionMeta, activeInspectionClip, seekFrame, seekTime, telemetry?.localFrameIdx, linked]);

  const seekProgress = useCallback(
    (progress: number) => {
      if (!activeInspectionClip?.frameCount || surfaceView) return;
      const position = Math.max(0, Math.min(0.9999, progress));
      if (linked && inspectionMeta) {
        const local = Math.floor(position * activeInspectionClip.durationMs);
        return seekTime(drawingSceneTime(inspectionMeta, activeInspectionClip, local));
      }
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      setPaused(true);
      stageRef.current?.sendPacket({ cmd: 'setPaused', paused: true });
      setDeformAmount(0);
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({
        cmd: 'seekActorClip',
        actor_id: actorId,
        clip_id: activeClipId,
        progress: position,
        frame_index: null,
      });
      if (activeClipId !== activeInspectionClip.id) stageRef.current?.stepDeterministic(0);
      syncTelemetry();
    },
    [activeClipId, activeInspectionClip, inspectionMeta, selectedAsset.actorId, surfaceView, syncTelemetry, linked, seekTime]
  );

  const resetCamera = useCallback(() => {
    const p = inspectionMeta?.cameraPresets?.[0]?.id ?? selectedAsset.defaultPreset ??
      (selectedAsset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview');
    setTourPlaying(false);
    setActivePresetId(p);
    stageRef.current?.sendPacket({ cmd: 'selectPreset', id: p });
  }, [inspectionMeta?.cameraPresets, selectedAsset.category, selectedAsset.defaultPreset]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      // A native modal makes the editor inert, but its keys still reach window.
      if (importerOpen || exporterOpen || mcpModalOpen || document.querySelector('dialog[open]')) return;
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
    resume();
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
    stopStoryboard();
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
    const previousId = selectedAssetRef.current.id;
    if (!activeShowcaseRef.current && viewModeRef.current === 'live') {
      const edited = draft.current(restoredScenes.current.has(previousId));
      if (edited) restoredScenes.current.set(previousId, edited);
    }
    savedBoards.current.set(previousId, storyboardRef.current);
    // A new scene needs its backdrop even when opened after editing a transparent sprite.
    const board = savedBoards.current.get(asset.id) ?? {
      ...EMPTY_STORYBOARD,
      transparent_bg: asset.isMacroScene ? false : storyboardRef.current.transparent_bg,
    };
    setPreviousBoard(undefined);
    setStoryboard(board);
    setTransparentBg(board.transparent_bg);
    clearInspection();
    setSurfelOutlineOverride(null);
    setDeformAmount(0);
    setActiveClipId(asset.startClip ?? asset.clips[0]?.id ?? 'idle');
    setPrevClipId('');
    setPaused(false);
    setTourPlaying(false);
    setClipPickerOpen(false);
    setDragMode(asset.defaultDragMode ?? (asset.category === '3d-voxel' ? 'orbit' : 'pan'));
    setActivePresetId(
      asset.defaultPreset ?? (asset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview')
    );
    const scene = restoredScenes.current.get(asset.id);
    setScope('group');
    setTimeScale(speed => scene?.timeline?.scale ?? (scene || speed < 0 ? 1 : speed));
    setParallaxStrength(scene?.style.parallax_strength ?? (asset.hasParallax ? 0.35 : 0));
    setFitFrame(scene?.fitFrame ?? (!!asset.hasParallax && !asset.hasLiveLayers));
    if (scene) {
      const { p1x, p1y, p2x, p2y, duration_ms, arc_strength, subframe_smooth, clip_morph } = scene.transition;
      setCurve({ p1x, p1y, p2x, p2y });
      setDurationMs(duration_ms);
      setArcStrength(arc_strength);
      setSubframeSmooth(subframe_smooth);
      setClipMorph(clip_morph);
      setActiveClipId(scene.clip ?? '');
      setPixelUpscaleOverride(scene.upscale);
      setSecondaryMotionEnabled(scene.secondary);
      setStateMachineActive(false);
      setNightBlend(scene.night);
      setSpriteLighting(scene.style.sprite_lighting);
      setDofStrength(scene.style.dof_strength);
      setSurfelOutlineOverride(scene.surface.outline ?? null);
      setSurfelLodBias(scene.surface.lod_bias);
      setSurfelComputeSkin(scene.surface.use_compute_skin);
      setPaused(!asset.study);
      setTourPlaying(scene.timeline?.tour ?? false);
    }
  }, [clearInspection, draft, refreshInspection, stopStoryboard]);

  const handleUserSelectAsset = (asset: StudioAsset) => {
    stopShowcase();
    if (!asset.study || asset.bundleBytes) return selectAsset(asset);

    // Prepare on first use. Keep one card and one draft across visits.
    const request = ++selectionRequestRef.current;
    void projects.loadLibraryStudy(asset.study, ({ primary, scene, board }) => {
      if (request !== selectionRequestRef.current) return;
      const ready = { ...asset, bundleBytes: primary.bytes, drawing: primary.drawing,
        notice: primary.notice, actorId: scene.actor, category: primary.category };
      // A cold revisit rebuilds the immutable source, never the user's draft.
      if (!savedBoards.current.has(asset.id)) savedBoards.current.set(asset.id, board);
      if (!restoredScenes.current.has(asset.id)) restoredScenes.current.set(asset.id, scene);
      setAssets(prev => prev.map(a => a.id === asset.id ? ready : a));
      selectAsset(ready);
    });
  };

  // Workbench links can target prepared scenes that arrive after startup.
  // Temporary camera and effect choices stay in the Playground tab.
  const pending = useRef(initialAsset);
  useEffect(() => {
    const entry = playbackAssets.find(a => a.id === pending.current);
    if (!entry) return;
    const frame = requestAnimationFrame(() => {
      pending.current = undefined;
      handleUserSelectAsset(entry);
    });
    return () => cancelAnimationFrame(frame);
  }, [playbackAssets]);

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
    const list = assets.filter((a) => Boolean(a.bundleUrl || a.bundleBytes));
    if (list.length < 2) return;
    const idx = list.findIndex((a) => a.id === selectedAssetRef.current.id);
    const next = list[(idx + 1) % list.length];
    if (!next) return;
    setMorphOnSwitch(true);
    selectAsset(next);
  }, [assets, selectAsset, stopShowcase]);

  const runShowcase = (id: ShowcaseId) => {
    stopStoryboard();
    if (id === 'density' || id === 'mesh') {
      stopShowcase();
      setImporterAutoSample(id === 'mesh' ? 'glb' : 'image');
      setImporterOpen(true);
      return;
    }

    const run = beginShowcase(id);
    resume();

    if (id === 'morph') {
      setMorphOnSwitch(true);
      setDurationMs(720);
      changeNight(0);
      playMorph(run, (key, style) => {
        const target = playbackAssetsRef.current.find(a => a.id === key);
        setMorphStyle(style);
        if (!target) return;
        if (target.id !== selectedAssetRef.current.id) selectAsset(target);
        else changeNight(0);
      });
      return;
    }

    const current = selectedAssetRef.current;
    const liveClips = id === 'actions' ? stageRef.current?.getInspectionMeta()?.clips : undefined;
    const clips = liveClips?.length ? liveClips : current.clips;
    const target = demoTarget(id, current, playbackAssetsRef.current, clips.length);
    const switched = target.id !== current.id;
    if (switched) selectAsset(target);

    if (id === 'hd2d') {
      setInspectorTab('stage');
      setTransparentBg(false);
      setSpriteLighting(0.85);
      setParallaxStrength(0.45);
      setDofStrength(0.42);
      changeNight(0);
      playNightTour(run, switched ? 450 : 60, () => {
        setParallaxStrength(0.45);
        changeTour(true);
      }, changeNight);
      return;
    }

    setInspectorTab('motion');
    const start = switched ? 700 : 40;
    // Resolve at dispatch time. A switch may have loaded another actor since the button click.
    const actor = () => stageRef.current?.getInspectionMeta()?.actorId || target.actorId || 'hero_sprite';
    if (id === 'agent') {
      run.frame(() => document.getElementById('voxlet-pixel-agent-section')
        ?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }));
      playAgent(run, start, {
        begin: () => agent.beginDemo(target.clips),
        state: state => agent.changeState(actor(), state),
        audio: level => agent.changeAudio(actor(), level),
        emotion: emotion => agent.triggerEmotion(actor(), emotion),
        night: changeNight,
        say: (text, emoji, ms) => agent.say(actor(), text, emoji, ms),
      });
      return;
    }

    const sequence = pickActionsSequence((switched ? target.clips : clips).map(c => c.id));
    const configure = () => pushTransitionConfig(
      curveRef.current, ACTION_DURATION_MS, subframeSmoothRef.current, true, arcStrengthRef.current
    );
    setClipMorph(true);
    setDurationMs(ACTION_DURATION_MS);
    setDeformAmount(0);
    stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
    configure();
    playActions(run, start, sequence, (event, prior = activeClipIdRef.current) => {
      const clip = event.clip_id;
      const previous = prior === clip ? '' : prior;
      configure();
      setDeformAmount(0);
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      setPrevClipId(previous);
      setActiveClipId(clip);
      activeClipIdRef.current = clip;
      stageRef.current?.sendPacket(eventPacket(event, actor()));
      animatePlayhead(ACTION_DURATION_MS);
      syncTelemetry();
      return previous;
    }, triggerEffect);
  };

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
        agent.onReady(selectedAsset.clips);
        const scene = restoredScenes.current.get(selectedAsset.id);
        if (scene && stageRef.current) {
          try {
            restoreScene(stageRef.current, scene);
            setStatusText(selectedAsset.label);
          } catch (error) {
            projects.report(String(error));
          }
        }
        if (!scene) {
          if (selectedAsset.startClip) stageRef.current?.sendPacket({ cmd: 'playActorClip',
            actor_id: selectedAsset.actorId, clip_id: selectedAsset.startClip });
          stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: nightBlend });
          stageRef.current?.sendPacket({ cmd: 'setTimeScale', scale: timeScale });
        }
        const ready = refreshInspection();
        if (ready?.cameraPresets) setActivePresetId(scene ? '' : ready.cameraPresets[0]?.id ?? '');
        if (ready?.actors?.some(actor => actor.layerCanvas)) {
          if (!scene && inspectorTab !== 'create') setInspectorTab('motion');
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
      lengthLabel: c.frames == null ? '' : `${c.frames}f`,
    }));
  }, [inspectionMeta, surfaceView, lang, selectedAsset.clips]);

  const availableClipIds = useMemo(() => clipList.map((c) => c.id), [clipList]);
  const cameraPresets = useMemo(() =>
    inspectionMeta?.cameraPresets?.map(({ id, name }) =>
      selectedAsset.cameraPresets?.find(p => p.id === id) ?? { id, label: name || id }
    ) ?? selectedAsset.cameraPresets ?? [],
  [inspectionMeta?.cameraPresets, selectedAsset.cameraPresets]);
  const availablePresetIds = useMemo(() => cameraPresets.map(p => p.id), [cameraPresets]);
  const availableAssetsForStoryboard = useMemo(
    () =>
      projectAssets.filter(a => (a.bundleUrl || a.bundleBytes) && !a.hasLiveLayers).map((a) => ({
        id: a.id,
        title: localizeAssetLabel(a, lang),
        bundleUrl: a.bundleUrl,
        primary: a.id === selectedAsset.id,
        localOnly: a.localOnly,
      })),
    [projectAssets, selectedAsset.id, lang]
  );
  const layerMeta = inspectionMeta?.actors?.some(actor => actor.layerCanvas) ? inspectionMeta : null;
  const layerPick = inspectorTab === 'motion' && layerMeta && !calibrating &&
    !importerOpen && !exporterOpen && !mcpModalOpen
    ? { meta: layerMeta, onSelectActor: handleSelectInspectActor, onSelectPart: setLayerPart }
    : undefined;
  const defaultActorId = inspectionMeta?.actorId || selectedAsset.actorId;
  return (
    <div
      style={{
        display: 'grid',
        gridTemplateRows: `46px 1fr ${dockHeight}px`,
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
        examples={<ExampleGallery controls={projects} meta={inspectionMeta} assets={assets} collection={collection}
          onAsset={asset => {
            handleUserSelectAsset(asset);
            setInspectorTab(asset.isMacroScene ? 'stage' : 'motion');
          }}
          onDemo={runShowcase}
          onDrawing={id => { setInspectorTab('create'); void projects.openDrawing(id); }}
          begin={() => { stopShowcase(); stopStoryboard(); }}
          appendAt={storyboard.events.length ? storyboard.duration_ms : undefined}
          apply={(work, at) => { setInspectorTab('create'); void projects.reuse(work, changeBoard, at); }} />}
        onStopShowcase={stopShowcase}
        onChangeViewMode={(m) => {
          stopStoryboard();
          setViewMode(m);
          if (m === 'live') setFallbackReason(null);
        }}
        onOpenExporter={() => { stopStoryboard(); setExporterOpen(true); }}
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
          activeBubble={agent.bubble}
          paused={paused}
          pixelUpscale={effectivePixelUpscale}
          onSourceLoaded={projects.onSourceLoaded}
          performancePreview={preview.overlay}
          morphOnSwitch={!calibration.project && !restoredScenes.current.has(selectedAsset.id) && morphOnSwitch}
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
          layerPick={layerPick}
          clips={clipList}
          clipPickerOpen={clipPickerOpen}
          activeShowcase={activeShowcase}
          showcaseCaption={showcaseCaption}
          onRunShowcase={runShowcase}
          onStopShowcase={stopShowcase}
          onEvents={handleEvents}
          onFpsSample={rate => {
            setFps(rate);
            readPerformance.current?.();
          }}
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
          onToggleTour={() => changeTour(!tourPlaying)}
          onToggleDayNight={() => changeNight(nightBlend >= 0.5 ? 0 : 1)}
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
          performance={viewMode === 'live' && selectedAsset.category !== 'video-particle' && (
            <PerformanceCard stage={stageRef} cacheBytes={cacheBytes} sampled={fps !== null} read={readPerformance} />
          )}
          creationStatus={<ProjectStatus controls={projects} />}
          creation={<ProjectPanel key={selectedAsset.id} controls={projects} asset={selectedAsset}
            assets={projectAssets} meta={calibrating ? null : inspectionMeta} board={storyboard} clip={activeClipId}
            beginSession={() => {
              selectionRequestRef.current += 1;
              stopShowcase();
              stopStoryboard();
            }}
            select={handleUserSelectAsset} inspectActor={handleSelectInspectActor} fit={setFitFrame} change={changeBoard}
            undo={previousBoard} />}
          activeTab={inspectorTab}
          onChangeTab={setInspectorTab}
          layers={layerMeta && (
            <LayerPanel key={cacheEpoch} stage={stageRef} meta={layerMeta} telemetry={telemetry}
              view={layerView} selectedPart={layerPart} onSelectPart={setLayerPart}
              onSelectActor={handleSelectInspectActor} sync={syncTelemetry} />
          )}
          selectedAsset={{ ...selectedAsset, cameraPresets }}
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
          materials={!calibrating && inspectionMeta?.materialPalette && (
            <MaterialPanel key={`${inspectionMeta.loadGeneration}-${inspectionMeta.actorId}`}
              stage={stageRef} meta={inspectionMeta} refresh={refreshInspection} />
          )}
          wardrobe={<Wardrobe key={`${inspectionMeta?.loadGeneration}-${inspectionMeta?.actorId}`}
            sockets={inspectionMeta?.sockets ?? []} controls={wardrobe} render={projects.lookbook} />}
          onSetSocketPart={(slot, part) => wardrobe.equip({ [slot]: part })}
          telemetry={telemetry}
          actionsShowcaseActive={activeShowcase === 'actions'}
          agentShowcaseActive={activeShowcase === 'agent'}
          cameraLocked={calibration.view?.locked}
          onSetNightBlend={changeNight}
          onSelectPreset={(presetId) => {
            setTourPlaying(false);
            setActivePresetId(presetId);
            stageRef.current?.sendPacket({ cmd: 'selectPreset', id: presetId });
          }}
          onSetPixelUpscale={(u) => setPixelUpscaleOverride(u)}
          onToggleDragMode={() => setDragMode((m) => (m === 'orbit' ? 'pan' : 'orbit'))}
          onToggleTour={() => changeTour(!tourPlaying)}
          onResetCam={resetCamera}
          onSetSubframeSmooth={setSubframeSmooth}
          onSetClipMorph={setClipMorph}
          onSetMorphOnSwitch={setMorphOnSwitch}
          onSetMorphStyle={setMorphStyle}
          onMorphNext={handleMorphNext}
          onSetDurationMs={setDurationMs}
          onSetArcStrength={setArcStrength}
          actorParticles={inspectionMeta?.actorId && (
            <ActorParticles key={`${inspectionMeta?.loadGeneration}-${defaultActorId}`}
              actor={defaultActorId} sample={telemetry?.actorParticles}
              onPlay={(motion, duration_ms) => {
                clearGlobalParticles();
                resume();
                stageRef.current?.sendPacket({ cmd: 'playActorParticles', actor_id: defaultActorId, motion, duration_ms });
                syncTelemetry();
              }}
              onHold={(motion, progress) => {
                if (progress > 0 && progress < 1) clearGlobalParticles();
                stageRef.current?.sendPacket({ cmd: 'setActorParticles', actor_id: defaultActorId, motion, progress });
                if (pausedRef.current) stageRef.current?.stepDeterministic(0);
                syncTelemetry();
              }}
            />
          )}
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
          agentState={agent.state}
          audioLevel={agent.audio}
          secondaryMotionEnabled={secondaryMotionEnabled}
          lastEmotion={agent.emotion}
          stateMachinePreset={agent.preset}
          stateMachineActive={agent.active}
          onSetAgentState={(st) => {
            agent.changeState(defaultActorId, st);
            if (paused) {
              stageRef.current?.stepDeterministic(0);
              syncTelemetry();
            }
          }}
          onTriggerEmotion={emotion => agent.triggerEmotion(defaultActorId, emotion)}
          onSendSpeechBubble={(text) => agent.say(defaultActorId, text, '💬', 2400)}
          onSetAudioLevel={level => agent.changeAudio(defaultActorId, level)}
          onSetSecondaryMotionEnabled={setSecondaryMotionEnabled}
          onSelectStateMachinePreset={preset => agent.selectPreset(preset, availableClipIds)}
          onApplyStateMachine={(preset, enabled) => agent.applyPreset(preset, enabled, availableClipIds)}
          calibration={calibration.panel}
        />
      </div>

      <TimelineDock
        height={dockHeight}
        onResizeHeight={dockMode === 'storyboard' ? setBoardHeight : setTimelineHeight}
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
        scope={targeting}
        onScope={setScope}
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
          const sample = stageRef.current?.getPlaybackTelemetry();
          if (s < 0 && activeInspectionClip && (linked ? sample?.sceneTimeMs : sample?.requestedTimeMs) === 0)
            seekTime(activeInspectionClip.durationMs, false);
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
        storyboardPlaying={preview.playing}
        storyboardPlayheadMs={preview.playhead}
        availableClips={availableClipIds}
        availablePresets={availablePresetIds}
        availableAssets={availableAssetsForStoryboard}
        inspectBinding={projects.inspectBinding}
        onRetarget={(index, key) => { void projects.retarget(index, key, changeBoard); }}
        defaultActorId={defaultActorId}
        onSelectInspectActor={handleSelectInspectActor}
        onChangeStoryboard={changeBoard}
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
        createPerformance={calibrating ? undefined : projects.create}
        renderFrameAt={calibrating ? renderFrameAt : undefined}
        onBeginDeterministicExport={beginDeterministicExport}
        onEndDeterministicExport={endDeterministicExport}
        onExportDone={(summary) => setStatusText(summary)}
      />
    </div>
  );
};
