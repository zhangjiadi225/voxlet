import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type {
  VoxletEngineEvent,
  VoxletFrameParticles,
  VoxletInspectionMeta,
  VoxletPlaybackTelemetry,
  VoxletStageHandle,
} from '@voxlet/web';
import { TopBar, type ViewMode } from './features/header';
import { InspectorPanel, type CubicBezierCurve } from './features/inspector';
import { MaterialsPanel, type AssetFilter, type AssetViewMode } from './features/materials';
import { TimelineDock } from './features/timeline';
import { StageViewport } from './features/viewport';
import {
  BUILTIN_ASSETS,
  createImportedVxcAsset,
  defaultInspectorTabForCategory,
  formatClipLabel,
  loadFactoryAssets,
  type InspectorTabId,
  type StudioAsset,
} from './registries';
import { assetUrl, BORDER } from './shared';

export const App: React.FC = () => {
  const stageRef = useRef<VoxletStageHandle | null>(null);

  // Asset library state (driven by unified assetRegistry)
  const [assets, setAssets] = useState<StudioAsset[]>(BUILTIN_ASSETS);
  const [selectedAssetId, setSelectedAssetId] = useState<string>(BUILTIN_ASSETS[0].id);
  const [assetFilter, setAssetFilter] = useState<AssetFilter>('all');
  const [assetSearch, setAssetSearch] = useState<string>('');
  const [assetViewMode, setAssetViewMode] = useState<AssetViewMode>('grid2');
  const [clipPickerOpen, setClipPickerOpen] = useState<boolean>(false);
  const [inspectorTab, setInspectorTab] = useState<InspectorTabId>('motion');
  const [cacheEpoch, setCacheEpoch] = useState(1);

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
  const [playheadT, setPlayheadT] = useState<number>(-1);
  const animTimerRef = useRef<number | null>(null);
  const [deformAmount, setDeformAmount] = useState<number>(0);
  const [effectMode, setEffectMode] = useState<'shatter' | 'implode'>('shatter');
  const [dragMode, setDragMode] = useState<'pan' | 'orbit'>('pan');
  const [tourPlaying, setTourPlaying] = useState<boolean>(false);
  const [activePresetId, setActivePresetId] = useState<string>('sprite_overview');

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
    };
  }, []);

  const syncTelemetry = useCallback((force = false) => {
    const t = stageRef.current?.getPlaybackTelemetry();
    if (!t) return;
    const key = `${t.clipId}:${t.localFrameIdx}:${t.globalFrameIdx}:${t.morphActive ? 1 : 0}:${Math.round(t.progress * 400)}`;
    if (!force && key === lastTelemetryKeyRef.current) return;
    lastTelemetryKeyRef.current = key;
    setTelemetry(t);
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
  }, [activeInspectionClip?.frameCount, resetCamera, seekFrame, telemetry?.localFrameIdx]);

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
    setViewMode('live');
    setFallbackReason(null);
    setTimeout(refreshInspection, 120);
  };

  const selectAsset = useCallback((asset: StudioAsset) => {
    setSelectedAssetId(asset.id);
    setViewMode('live');
    setFallbackReason(null);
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
    setInspectorTab(defaultInspectorTabForCategory(asset.category));
    setActivePresetId(
      asset.defaultPreset ?? (asset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview')
    );
    particlesCacheRef.current.clear();
    lastTelemetryKeyRef.current = '';
    setCacheEpoch((e) => e + 1);
  }, []);

  const handleEvents = (events: VoxletEngineEvent[]) => {
    for (const ev of events) {
      if (ev.event === 'ready') {
        setStatusText(`${ev.bundle_id} | chunks=${ev.chunks} bricks=${ev.bricks} actors=${ev.actors}`);
        pushTransitionConfig(curve, durationMs, subframeSmooth, clipMorph, arcStrength);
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
          onImportVxc={handleImportVxc}
        />

        <StageViewport
          stageRef={stageRef}
          selectedAsset={selectedAsset}
          viewMode={viewMode}
          previewMedia={previewMedia}
          nightBlend={nightBlend}
          paused={paused}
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
        />

        <InspectorPanel
          activeTab={inspectorTab}
          onChangeTab={setInspectorTab}
          selectedAsset={selectedAsset}
          nightBlend={nightBlend}
          dragMode={dragMode}
          tourPlaying={tourPlaying}
          activePresetId={activePresetId}
          subframeSmooth={subframeSmooth}
          clipMorph={clipMorph}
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
      />
    </div>
  );
};
