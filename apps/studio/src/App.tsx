import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletFrameParticles,
  type VoxletInspectionMeta,
  type VoxletPlaybackTelemetry,
  type VoxletStageHandle,
  type WasmVoxletModule,
} from '@voxlet/web';
import { CurveEditor, type CubicBezierCurve } from './CurveEditor';
import {
  CLIP_FRIENDLY_LABELS,
  SHOWROOM_3D_PRESETS,
  STUDIO_ASSETS,
  type StudioAsset,
  type StudioAssetCategory,
} from './scenes';
import { TimelineDock } from './TimelineDock';

type ViewMode = 'live' | 'preview';
type AssetFilter = 'all' | StudioAssetCategory;

const MONO = 'ui-monospace, SFMono-Regular, Menlo, monospace';
const BORDER = '1px solid #232d3f';

const sectionTitleStyle: React.CSSProperties = {
  fontSize: 10,
  fontWeight: 600,
  letterSpacing: '0.09em',
  textTransform: 'uppercase',
  color: '#64748b',
  fontFamily: MONO,
  marginBottom: 8,
};

const panelSectionStyle: React.CSSProperties = {
  padding: '10px 12px',
  borderBottom: BORDER,
};

export const App: React.FC = () => {
  const stageRef = useRef<VoxletStageHandle | null>(null);

  // Assets library state (starts with DeepSeek hero asset, grows with imported .vxc)
  const [assets, setAssets] = useState<StudioAsset[]>(STUDIO_ASSETS);
  const [selectedAssetId, setSelectedAssetId] = useState<string>(STUDIO_ASSETS[0].id);
  const [assetFilter, setAssetFilter] = useState<AssetFilter>('all');
  const [cacheEpoch, setCacheEpoch] = useState(1);

  const selectedAsset = useMemo(
    () => assets.find((a) => a.id === selectedAssetId) ?? assets[0],
    [assets, selectedAssetId]
  );
  const filteredAssets = useMemo(
    () => (assetFilter === 'all' ? assets : assets.filter((a) => a.category === assetFilter)),
    [assets, assetFilter]
  );

  // Engine & viewport state
  const [viewMode, setViewMode] = useState<ViewMode>('live');
  const [fallbackReason, setFallbackReason] = useState<string | null>(null);
  const [fps, setFps] = useState(60);
  const [paused, setPaused] = useState(false);
  const [nightBlend, setNightBlend] = useState(0);
  const [timeScale, setTimeScale] = useState(1);
  const [activeClipId, setActiveClipId] = useState<string>('idle');
  const [prevClipId, setPrevClipId] = useState<string>('coding');
  const [statusText, setStatusText] = useState<string>('initializing wgpu...');
  const [inspectionMeta, setInspectionMeta] = useState<VoxletInspectionMeta | null>(null);
  const [telemetry, setTelemetry] = useState<VoxletPlaybackTelemetry | null>(null);
  const [frameParticles, setFrameParticles] = useState<VoxletFrameParticles | null>(null);
  const particlesCacheRef = useRef<Map<number, VoxletFrameParticles>>(new Map());
  const lastTelemetryKeyRef = useRef<string>('');

  // Resizable bottom NLE timeline dock height
  const [timelineHeight, setTimelineHeight] = useState<number>(252);

  // Transition / Morph / Curve state
  const [curve, setCurve] = useState<CubicBezierCurve>({
    p1x: 0.22,
    p1y: 1.0,
    p2x: 0.36,
    p2y: 1.0,
  });
  const [durationMs, setDurationMs] = useState<number>(480);
  const [arcStrength, setArcStrength] = useState<number>(0.42);
  const [subframeSmooth, setSubframeSmooth] = useState<boolean>(true);
  const [clipMorph, setClipMorph] = useState<boolean>(true);
  const [playheadT, setPlayheadT] = useState<number>(-1);
  const animTimerRef = useRef<number | null>(null);

  // Deformer & 3D Camera state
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

  // Load manufactured factory assets from /factory/factory-report.json when available
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const resp = await fetch('/factory/factory-report.json');
        if (!resp.ok || (resp.headers.get('content-type') ?? '').includes('text/html')) return;
        const report = (await resp.json()) as {
          jobs?: Array<{
            id: string;
            kind: string;
            label?: string;
            license?: string;
            check_ok?: boolean;
            vxc_bytes?: number;
            frames?: number;
            active_voxels?: number;
            occupancy_pct?: number;
            resolution?: string;
            fps_p50?: number;
          }>;
        };
        if (cancelled || !Array.isArray(report.jobs)) return;
        const factoryAssets: StudioAsset[] = report.jobs
          .filter((j) => j.check_ok && j.id !== 'deepseek_whale')
          .map((j) => {
            const isMesh = j.kind === 'mesh';
            const vxcKb = (j.vxc_bytes ?? 0) / 1024;
            const res = j.resolution ?? '';
            return {
              id: `factory-${j.id}`,
              label: j.id,
              category: isMesh ? '3d-voxel' : '2d-sprite',
              specBadge: isMesh
                ? `${(j.active_voxels ?? 0).toLocaleString()} vox · ${res}`
                : `${j.frames ?? 0}f · ${res} RGBA8`,
              bundleUrl: `/factory/bundles/${j.id}.vxc`,
              upscale: isMesh ? 1 : 2,
              actorId: isMesh ? 'baked_mesh' : 'hero_sprite',
              defaultPreset: isMesh ? 'surface_overview' : 'sprite_overview',
              dayImage: `/factory/qa/${j.id}.png`,
              nightImage: `/factory/qa/${j.id}.png`,
              clips: [],
              notice: `${j.license ?? 'Open'} · ${j.label ?? j.id} · ${vxcKb.toFixed(1)} KB .vxc`,
              voxels: j.active_voxels,
              occupancyPct: j.occupancy_pct,
              resolution: res,
              vxcKb,
              benchFps: j.fps_p50,
              cameraPresets: isMesh ? SHOWROOM_3D_PRESETS : undefined,
            };
          });
        if (factoryAssets.length > 0 && !cancelled) {
          setAssets((prev) => {
            const existingIds = new Set(prev.map((a) => a.id));
            const fresh = factoryAssets.filter((a) => !existingIds.has(a.id));
            return fresh.length > 0 ? [...prev, ...fresh] : prev;
          });
        }
      } catch {
        // Optional factory catalog not present; stay with default hero asset.
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  // Detect WebGPU & WASM glue up front
  useEffect(() => {
    let cancelled = false;
    (async () => {
      const hasWebGpu = typeof navigator !== 'undefined' && 'gpu' in navigator;
      if (!hasWebGpu) {
        if (!cancelled) {
          setViewMode('preview');
          setFallbackReason('Browser lacks WebGPU; showing native Metal GPU renders.');
        }
        return;
      }
      try {
        const res = await fetch('/voxlet-wasm/voxlet_ffi.js', { method: 'HEAD' });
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

  // Poll lightweight playback telemetry (~20 Hz) only while playing
  useEffect(() => {
    if (viewMode !== 'live' || paused) return;
    const id = window.setInterval(() => {
      syncTelemetry(false);
    }, 50);
    return () => window.clearInterval(id);
  }, [viewMode, paused, syncTelemetry]);

  // Clear JS particle cache when bundle reloads
  useEffect(() => {
    particlesCacheRef.current.clear();
    setFrameParticles(null);
    lastTelemetryKeyRef.current = '';
  }, [cacheEpoch]);

  // Fetch per-frame particle data strictly on frame index change (cached in JS + Rust)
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
      if (clipId !== activeClipId) {
        setPrevClipId(activeClipId);
      }
      setActiveClipId(clipId);
      setDeformAmount(0);
      const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
      stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
      stageRef.current?.sendPacket({
        cmd: 'playActorClip',
        actor_id: actorId,
        clip_id: clipId,
      });
      if (clipMorph) {
        animatePlayhead(durationMs);
      }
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

  // Keyboard transport & 3D camera movement: Space, Left/Right, WASD (pan), Q/E (orbit), R (reset)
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
      } else if (e.code === 'KeyR') {
        const p = selectedAsset.defaultPreset ?? (selectedAsset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview');
        setTourPlaying(false);
        setActivePresetId(p);
        stageRef.current?.sendPacket({ cmd: 'selectPreset', id: p });
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeInspectionClip?.frameCount, seekFrame, selectedAsset.category, selectedAsset.defaultPreset, telemetry?.localFrameIdx]);

  const replayMorph = () => {
    const actorId = inspectionMeta?.actorId || selectedAsset.actorId;
    const fallbackA = inspectionMeta?.clips[0]?.id ?? 'idle';
    const a = prevClipId === activeClipId ? fallbackA : prevClipId;
    const b = activeClipId;
    setPaused(false);
    stageRef.current?.sendPacket({ cmd: 'setPaused', paused: false });
    stageRef.current?.sendPacket({ cmd: 'setShatter', amount: 0 });
    stageRef.current?.sendPacket({
      cmd: 'playActorClip',
      actor_id: actorId,
      clip_id: a,
    });
    setTimeout(() => {
      stageRef.current?.sendPacket({
        cmd: 'playActorClip',
        actor_id: actorId,
        clip_id: b,
      });
      animatePlayhead(durationMs);
    }, 60);
  };

  const handleImportVxc = async (file: File) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const id = `import-${Date.now()}`;
    const label = file.name.replace(/\.vxc$/i, '');
    const imported: StudioAsset = {
      id,
      label,
      category: '2d-sprite',
      specBadge: `${(bytes.byteLength / 1024).toFixed(0)} KB · .vxc`,
      bundleBytes: bytes,
      upscale: 1,
      actorId: '*',
      dayImage: selectedAsset.dayImage,
      nightImage: selectedAsset.nightImage,
      clips: [],
      notice: `Imported local bundle: ${file.name}`,
    };
    setAssets((prev) => [...prev, imported]);
    setSelectedAssetId(id);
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
    setPaused(false);
    setTourPlaying(false);
    setDragMode(asset.category === '3d-voxel' ? 'orbit' : 'pan');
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
        label: CLIP_FRIENDLY_LABELS[c.id] ? `${c.id} · ${CLIP_FRIENDLY_LABELS[c.id]}` : c.id,
        frames: c.frameCount,
      }));
    }
    return selectedAsset.clips.map((c) => ({ id: c.id, label: c.label, frames: c.frames }));
  }, [inspectionMeta?.clips, selectedAsset.clips]);

  const frameMs = fps > 0 ? (1000 / fps).toFixed(1) : '0.0';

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
      {/* Top Engineering Header */}
      <header
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '0 14px',
          background: '#111620',
          borderBottom: BORDER,
          fontSize: 12,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <span
            style={{
              fontFamily: MONO,
              fontWeight: 700,
              letterSpacing: '0.1em',
              color: '#f1f5f9',
              fontSize: 12,
            }}
          >
            VOXLET STUDIO
          </span>
          <span style={{ width: 1, height: 16, background: '#232d3f' }} />
          <span
            style={{
              fontFamily: MONO,
              fontSize: 11,
              color: '#94a3b8',
              background: '#171e2b',
              border: BORDER,
              borderRadius: 3,
              padding: '2px 8px',
            }}
          >
            {selectedAsset.label} ·{' '}
            {selectedAsset.category === '3d-voxel'
              ? selectedAsset.specBadge
              : inspectionMeta && inspectionMeta.totalFrames > 0
                ? `${inspectionMeta.totalFrames}f · ${inspectionMeta.cardWidth}×${inspectionMeta.cardHeight} RGBA8`
                : selectedAsset.specBadge}
          </span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <div style={{ display: 'inline-flex', border: BORDER, borderRadius: 3, overflow: 'hidden' }}>
            {(['live', 'preview'] as ViewMode[]).map((m) => (
              <button
                key={m}
                onClick={() => {
                  setViewMode(m);
                  if (m === 'live') setFallbackReason(null);
                }}
                style={{
                  background: viewMode === m ? '#1e3a5f' : '#111620',
                  color: viewMode === m ? '#e0f2fe' : '#64748b',
                  border: 'none',
                  padding: '4px 10px',
                  fontSize: 11,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {m === 'live' ? 'WebGPU' : 'Metal Ref'}
              </button>
            ))}
          </div>

          <span
            style={{
              fontFamily: MONO,
              fontSize: 11,
              fontVariantNumeric: 'tabular-nums',
              color: '#38bdf8',
              minWidth: 108,
              textAlign: 'right',
            }}
          >
            {viewMode === 'live' ? `${fps} FPS · ${frameMs} ms` : 'REF MODE'}
          </span>
        </div>
      </header>

      {/* Center 3-Column Workspace: Left Materials | Center Viewport | Right Inspector */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: '232px 1fr 276px',
          minHeight: 0,
          overflow: 'hidden',
        }}
      >
        {/* Left Panel: Materials Library & Action Clips */}
        <aside
          style={{
            background: '#111620',
            borderRight: BORDER,
            display: 'flex',
            flexDirection: 'column',
            minHeight: 0,
            overflowY: 'auto',
          }}
        >
          {/* Asset Library Section */}
          <div style={panelSectionStyle}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
              <span style={{ ...sectionTitleStyle, marginBottom: 0 }}>Materials · 物料区</span>
              <span style={{ fontSize: 10, fontFamily: MONO, color: '#475569' }}>
                {filteredAssets.length}
              </span>
            </div>

            {/* Category Filters */}
            <div style={{ display: 'flex', gap: 3, marginBottom: 8 }}>
              {([
                ['all', 'All'],
                ['2d-sprite', '2D'],
                ['2.5d-layer', '2.5D'],
                ['3d-voxel', '3D'],
              ] as const).map(([key, label]) => (
                <button
                  key={key}
                  onClick={() => setAssetFilter(key)}
                  style={{
                    flex: 1,
                    background: assetFilter === key ? '#1e3a5f' : '#141a26',
                    color: assetFilter === key ? '#e0f2fe' : '#64748b',
                    border: `1px solid ${assetFilter === key ? '#38bdf8' : '#232d3f'}`,
                    borderRadius: 3,
                    padding: '3px 0',
                    fontSize: 9.5,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  {label}
                </button>
              ))}
            </div>

            {/* Asset Cards */}
            <div style={{ display: 'grid', gap: 5 }}>
              {filteredAssets.length === 0 ? (
                <div
                  style={{
                    fontSize: 10,
                    fontFamily: MONO,
                    color: '#475569',
                    padding: '10px 8px',
                    textAlign: 'center',
                    border: '1px dashed #232d3f',
                    borderRadius: 3,
                  }}
                >
                  暂无此分类物料，点击下方导入 .vxc
                </div>
              ) : (
                filteredAssets.map((asset) => {
                  const selected = asset.id === selectedAsset.id;
                  return (
                    <button
                      key={asset.id}
                      onClick={() => selectAsset(asset)}
                      style={{
                        width: '100%',
                        padding: '6px 7px',
                        display: 'grid',
                        gridTemplateColumns: '34px 1fr',
                        gap: 8,
                        alignItems: 'center',
                        background: selected ? '#172740' : '#141a26',
                        border: `1px solid ${selected ? '#38bdf8' : '#232d3f'}`,
                        borderRadius: 4,
                        cursor: 'pointer',
                        textAlign: 'left',
                      }}
                    >
                      <div
                        style={{
                          width: 34,
                          height: 34,
                          borderRadius: 3,
                          overflow: 'hidden',
                          background: '#0c1018',
                          border: BORDER,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                        }}
                      >
                        <img
                          src={asset.dayImage}
                          alt={asset.label}
                          style={{
                            width: '100%',
                            height: '100%',
                            objectFit: 'cover',
                            imageRendering: 'pixelated',
                          }}
                        />
                      </div>
                      <div style={{ minWidth: 0 }}>
                        <div
                          style={{
                            fontSize: 11,
                            fontFamily: MONO,
                            color: selected ? '#e0f2fe' : '#e2e8f0',
                            whiteSpace: 'nowrap',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                          }}
                        >
                          {asset.label}
                        </div>
                        <div
                          style={{
                            fontSize: 9,
                            fontFamily: MONO,
                            color: '#64748b',
                            marginTop: 2,
                            whiteSpace: 'nowrap',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                          }}
                        >
                          {asset.category} · {asset.specBadge.split('·')[0].trim()}
                        </div>
                      </div>
                    </button>
                  );
                })
              )}

              {/* Import Local .vxc */}
              <label
                style={{
                  marginTop: 2,
                  padding: '6px 8px',
                  borderRadius: 4,
                  border: '1px dashed #2e3e57',
                  background: '#0e131d',
                  color: '#94a3b8',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  textAlign: 'center',
                  cursor: 'pointer',
                }}
              >
                + Import .vxc Bundle
                <input
                  type="file"
                  accept=".vxc"
                  style={{ display: 'none' }}
                  onChange={async (e) => {
                    const f = e.target.files?.[0];
                    if (f) await handleImportVxc(f);
                    e.target.value = '';
                  }}
                />
              </label>
            </div>
          </div>

          {/* Action Clips */}
          <div style={{ ...panelSectionStyle, borderBottom: 'none', flex: 1 }}>
            <div style={sectionTitleStyle}>
              Action Clips ({clipList.length})
            </div>
            <div style={{ display: 'grid', gap: 5 }}>
              {clipList.map((clip, idx) => {
                const selected = activeClipId === clip.id;
                return (
                  <button
                    key={clip.id}
                    onClick={() => triggerClip(clip.id)}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      width: '100%',
                      padding: '6px 8px',
                      background: selected ? '#172740' : '#141a26',
                      color: selected ? '#e0f2fe' : '#cbd5e1',
                      border: `1px solid ${selected ? '#38bdf8' : '#232d3f'}`,
                      borderRadius: 3,
                      fontSize: 10.5,
                      fontFamily: MONO,
                      cursor: 'pointer',
                      textAlign: 'left',
                    }}
                  >
                    <span
                      style={{
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}
                    >
                      <span style={{ color: '#475569', marginRight: 5 }}>
                        {String(idx).padStart(2, '0')}
                      </span>
                      {clip.label}
                    </span>
                    <span style={{ color: selected ? '#38bdf8' : '#475569', fontSize: 9.5, flexShrink: 0, marginLeft: 4 }}>
                      {clip.frames}f
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </aside>

        {/* Center Panel: Live WebGPU Viewport */}
        <main
          style={{
            position: 'relative',
            overflow: 'hidden',
            minWidth: 0,
            minHeight: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            background: nightBlend >= 0.5 ? '#0e1422' : '#e6eef7',
            borderRight: BORDER,
          }}
        >
          {viewMode === 'live' ? (
            <VoxletStage
              ref={stageRef}
              wasmModuleLoader={async () => {
                const resp = await fetch('/voxlet-wasm/voxlet_ffi.js');
                if (!resp.ok) throw new Error(`HTTP ${resp.status} loading voxlet_ffi.js`);
                const code = await resp.text();
                const blobUrl = URL.createObjectURL(
                  new Blob([code], { type: 'application/javascript' })
                );
                try {
                  return (await import(/* @vite-ignore */ blobUrl)) as WasmVoxletModule;
                } finally {
                  URL.revokeObjectURL(blobUrl);
                }
              }}
              wasmBinaryUrl="/voxlet-wasm/voxlet_ffi_bg.wasm"
              bundleUrl={selectedAsset.bundleUrl}
              bundleBytes={selectedAsset.bundleBytes ?? null}
              pixelUpscale={selectedAsset.upscale}
              defaultDragMode={dragMode}
              paused={paused}
              onEvents={handleEvents}
              onFpsSample={setFps}
              onError={(msg) => {
                setFallbackReason(msg);
                setViewMode('preview');
              }}
            />
          ) : (
            <img
              src={previewMedia}
              alt={selectedAsset.label}
              style={{
                maxHeight: '86%',
                maxWidth: '86%',
                objectFit: 'contain',
                borderRadius: 4,
                imageRendering: 'pixelated',
              }}
            />
          )}

          {/* Top-Left Telemetry HUD */}
          <div
            style={{
              position: 'absolute',
              top: 10,
              left: 10,
              fontFamily: MONO,
              fontSize: 10,
              lineHeight: 1.45,
              padding: '5px 9px',
              borderRadius: 3,
              background: 'rgba(11, 14, 20, 0.80)',
              border: '1px solid rgba(56, 189, 248, 0.28)',
              color: '#cbd5e1',
              pointerEvents: 'none',
            }}
          >
            <div>
              <span style={{ color: viewMode === 'live' ? '#22c55e' : '#f59e0b' }}>●</span>{' '}
              {viewMode === 'live' ? 'WEBGPU LIVE' : 'METAL REF'} ·{' '}
              {dragMode === 'orbit' ? 'LMB Orbit · RMB Pan' : 'LMB Pan · RMB Orbit'} · WASD/QE · Wheel Zoom
            </div>
            <div style={{ color: '#94a3b8' }}>
              {fallbackReason ?? statusText} · clip={activeClipId} · F
              {String(telemetry?.localFrameIdx ?? 0).padStart(2, '0')}
              {frameParticles
                ? ` · ${frameParticles.activeCount.toLocaleString()} px`
                : ''}
            </div>
          </div>

          {/* Top-Right Quick Viewport Actions */}
          <div style={{ position: 'absolute', top: 10, right: 10, display: 'flex', gap: 5 }}>
            {selectedAsset.category === '3d-voxel' && (
              <>
                <button
                  onClick={() => setDragMode((m) => (m === 'orbit' ? 'pan' : 'orbit'))}
                  style={{
                    background: dragMode === 'orbit' ? 'rgba(22, 48, 76, 0.90)' : 'rgba(11, 14, 20, 0.82)',
                    color: dragMode === 'orbit' ? '#7dd3fc' : '#cbd5e1',
                    border: `1px solid ${dragMode === 'orbit' ? '#38bdf8' : '#232d3f'}`,
                    borderRadius: 3,
                    padding: '4px 8px',
                    fontSize: 10,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  {dragMode === 'orbit' ? 'Mode: Orbit' : 'Mode: Pan'}
                </button>
                <button
                  onClick={() => {
                    setTourPlaying((t) => {
                      const next = !t;
                      stageRef.current?.sendPacket({ cmd: 'setTourPlaying', playing: next });
                      return next;
                    });
                  }}
                  style={{
                    background: tourPlaying ? 'rgba(22, 48, 76, 0.90)' : 'rgba(11, 14, 20, 0.82)',
                    color: tourPlaying ? '#fbbf24' : '#cbd5e1',
                    border: `1px solid ${tourPlaying ? '#f59e0b' : '#232d3f'}`,
                    borderRadius: 3,
                    padding: '4px 8px',
                    fontSize: 10,
                    fontFamily: MONO,
                    cursor: 'pointer',
                  }}
                >
                  {tourPlaying ? '■ Stop Tour' : '▶ Auto Tour'}
                </button>
              </>
            )}
            <button
              onClick={() => {
                const next = nightBlend >= 0.5 ? 0 : 1;
                setNightBlend(next);
                stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: next });
              }}
              style={{
                background: 'rgba(11, 14, 20, 0.82)',
                color: '#cbd5e1',
                border: BORDER,
                borderRadius: 3,
                padding: '4px 8px',
                fontSize: 10,
                fontFamily: MONO,
                cursor: 'pointer',
              }}
            >
              {nightBlend >= 0.5 ? 'Day' : 'Night'}
            </button>
            <button
              onClick={() => {
                const firstPreset =
                  selectedAsset.defaultPreset ??
                  (selectedAsset.category === '3d-voxel' ? 'surface_overview' : 'sprite_overview');
                setTourPlaying(false);
                setActivePresetId(firstPreset);
                stageRef.current?.sendPacket({ cmd: 'selectPreset', id: firstPreset });
              }}
              style={{
                background: 'rgba(11, 14, 20, 0.82)',
                color: '#cbd5e1',
                border: BORDER,
                borderRadius: 3,
                padding: '4px 8px',
                fontSize: 10,
                fontFamily: MONO,
                cursor: 'pointer',
              }}
            >
              Reset Cam
            </button>
          </div>

          <div
            style={{
              position: 'absolute',
              bottom: 8,
              left: 10,
              fontFamily: MONO,
              fontSize: 9,
              padding: '2px 6px',
              borderRadius: 3,
              background: 'rgba(11, 14, 20, 0.72)',
              color: '#94a3b8',
              pointerEvents: 'none',
            }}
          >
            {selectedAsset.notice}
          </div>
        </main>

        {/* Right Panel: Properties Inspector + Compact Easing Curve */}
        <aside
          style={{
            background: '#111620',
            overflowY: 'auto',
            minHeight: 0,
            display: 'flex',
            flexDirection: 'column',
            fontSize: 12,
          }}
        >
          {/* 0. Camera Presets (for 3D scenes & showroom models) */}
          {selectedAsset.cameraPresets && selectedAsset.cameraPresets.length > 0 && (
            <div style={panelSectionStyle}>
              <div style={sectionTitleStyle}>Camera Presets · 机位</div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 5 }}>
                {selectedAsset.cameraPresets.map((preset) => {
                  const active = activePresetId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      onClick={() => {
                        setTourPlaying(false);
                        setActivePresetId(preset.id);
                        stageRef.current?.sendPacket({ cmd: 'selectPreset', id: preset.id });
                      }}
                      style={{
                        background: active ? '#172740' : '#141a26',
                        color: active ? '#7dd3fc' : '#cbd5e1',
                        border: `1px solid ${active ? '#38bdf8' : '#232d3f'}`,
                        borderRadius: 3,
                        padding: '5px 6px',
                        fontSize: 10,
                        fontFamily: MONO,
                        cursor: 'pointer',
                      }}
                    >
                      {preset.label}
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {/* 1. Pixel Flow & Morph */}
          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>Pixel Flow &amp; Morph</div>
            <div style={{ display: 'grid', gap: 7, fontSize: 11, fontFamily: MONO }}>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Sub-frame Pixel Flow</span>
                <input
                  type="checkbox"
                  checked={subframeSmooth}
                  onChange={(e) => setSubframeSmooth(e.target.checked)}
                />
              </label>
              <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', cursor: 'pointer' }}>
                <span style={{ color: '#cbd5e1' }}>Cross-Clip Pixel Morph</span>
                <input
                  type="checkbox"
                  checked={clipMorph}
                  onChange={(e) => setClipMorph(e.target.checked)}
                />
              </label>

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>Duration</span>
                  <span style={{ color: '#e2e8f0' }}>{durationMs} ms</span>
                </div>
                <input
                  type="range"
                  min={150}
                  max={1200}
                  step={10}
                  value={durationMs}
                  onChange={(e) => setDurationMs(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>

              <div>
                <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                  <span>3D Arc Depth</span>
                  <span style={{ color: '#e2e8f0' }}>{arcStrength.toFixed(2)}</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.02}
                  value={arcStrength}
                  onChange={(e) => setArcStrength(Number(e.target.value))}
                  style={{ width: '100%' }}
                />
              </div>
            </div>
          </div>

          {/* 2. GPU Deformers */}
          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>GPU Pixel Deformers</div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6, marginBottom: 8 }}>
              <button
                onClick={() => {
                  setEffectMode('shatter');
                  setDeformAmount(0);
                  stageRef.current?.sendPacket({ cmd: 'triggerShatter' });
                  animatePlayhead(2800);
                }}
                style={{
                  background: '#171e2b',
                  color: '#fdba74',
                  border: '1px solid #5c3720',
                  borderRadius: 3,
                  padding: '5px 8px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Pixel Shatter
              </button>
              <button
                onClick={() => {
                  setEffectMode('implode');
                  setDeformAmount(0);
                  stageRef.current?.sendPacket({ cmd: 'triggerImplode' });
                  animatePlayhead(2800);
                }}
                style={{
                  background: '#171e2b',
                  color: '#93c5fd',
                  border: '1px solid #28456e',
                  borderRadius: 3,
                  padding: '5px 8px',
                  fontSize: 10.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                Singularity
              </button>
            </div>
            <div style={{ fontFamily: MONO, fontSize: 11 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                <span>Manual ({effectMode})</span>
                <span style={{ color: '#e2e8f0' }}>{Math.round(deformAmount * 100)}%</span>
              </div>
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={deformAmount}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  setDeformAmount(v);
                  stageRef.current?.sendPacket(
                    effectMode === 'implode'
                      ? { cmd: 'setImplode', amount: v }
                      : { cmd: 'setShatter', amount: v }
                  );
                }}
                style={{ width: '100%' }}
              />
            </div>
          </div>

          {/* 3. Stage & Lighting */}
          <div style={panelSectionStyle}>
            <div style={sectionTitleStyle}>Stage &amp; Lighting</div>
            <div style={{ fontFamily: MONO, fontSize: 11 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', color: '#94a3b8', marginBottom: 2 }}>
                <span>Night Blend</span>
                <span style={{ color: '#e2e8f0' }}>{Math.round(nightBlend * 100)}%</span>
              </div>
              <input
                type="range"
                min={0}
                max={1}
                step={0.02}
                value={nightBlend}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  setNightBlend(v);
                  stageRef.current?.sendPacket({ cmd: 'setNightBlend', value: v });
                }}
                style={{ width: '100%' }}
              />
            </div>
          </div>

          {/* 4. Compact Easing Curve */}
          <div style={{ ...panelSectionStyle, borderBottom: 'none' }}>
            <div style={sectionTitleStyle}>Easing Curve</div>
            <CurveEditor
              compact
              value={curve}
              onChange={setCurve}
              playheadT={playheadT}
              onReplayMorph={replayMorph}
            />
          </div>
        </aside>
      </div>

      {/* Bottom NLE Timeline Dock: Transport + Real Frame Filmstrip + Frame Particle Data */}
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
