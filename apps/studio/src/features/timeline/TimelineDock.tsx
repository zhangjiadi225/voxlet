import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  VoxletFrameParticles,
  VoxletInspectionClip,
  VoxletInspectionMeta,
  VoxletPlaybackTelemetry,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { StoryboardEditor } from './StoryboardEditor';

const MONO = 'ui-monospace, SFMono-Regular, Menlo, monospace';
const BORDER = '1px solid #232d3f';

export type DockMode = 'frames' | 'storyboard';
type ParticleTab = 'summary' | 'grid';
type ZoomKey = 'S' | 'M' | 'L';

const ZOOM_WIDTH: Record<ZoomKey, number> = {
  S: 38,
  M: 50,
  L: 66,
};

function formatTimecode(ms: number): string {
  const clamped = Math.max(0, Math.round(ms));
  const totalSec = Math.floor(clamped / 1000);
  const mm = Math.floor(totalSec / 60);
  const ss = totalSec % 60;
  const cc = Math.floor((clamped % 1000) / 10);
  return `${String(mm).padStart(2, '0')}:${String(ss).padStart(2, '0')}.${String(cc).padStart(2, '0')}`;
}

function rgbaToDataUrl(
  rgba: Uint8Array,
  width: number,
  height: number,
  scratchCanvas: HTMLCanvasElement
): string | null {
  if (!width || !height || rgba.length < width * height * 4) return null;
  if (scratchCanvas.width !== width) scratchCanvas.width = width;
  if (scratchCanvas.height !== height) scratchCanvas.height = height;
  const ctx = scratchCanvas.getContext('2d');
  if (!ctx) return null;
  const clamped = new Uint8ClampedArray(width * height * 4);
  clamped.set(rgba.subarray(0, width * height * 4));
  ctx.putImageData(new ImageData(clamped, width, height), 0, 0);
  return scratchCanvas.toDataURL('image/png');
}

export interface TimelineDockProps {
  height: number;
  onResizeHeight: (nextHeight: number) => void;
  selectedAsset?: StudioAsset;
  meta: VoxletInspectionMeta | null;
  activeClip: VoxletInspectionClip | null;
  telemetry: VoxletPlaybackTelemetry | null;
  frameParticles: VoxletFrameParticles | null;
  paused: boolean;
  timeScale: number;
  subframeSmooth: boolean;
  clipMorph: boolean;
  effectMode: 'shatter' | 'implode';
  deformAmount: number;
  onTogglePause: () => void;
  onSetTimeScale: (scale: number) => void;
  onSeekFrame: (localIdx: number, autoPause?: boolean) => void;
  onSeekProgress: (progress: number) => void;
  getFrameRgba: (globalFrameIdx: number) => Uint8Array | null;
  cacheEpoch: number;
  dockMode: DockMode;
  onChangeDockMode: (mode: DockMode) => void;
  storyboard: VoxletStoryboardSequence;
  storyboardPlaying: boolean;
  storyboardPlayheadMs: number;
  availableClips: string[];
  availablePresets: string[];
  availableAssets: Array<{ id: string; title: string; bundleUrl?: string }>;
  defaultActorId: string;
  onSelectInspectActor?: (actorId: string) => void;
  onChangeStoryboard: (next: VoxletStoryboardSequence) => void;
  onPlayStoryboard: () => void;
  onStopStoryboard: () => void;
}

export const TimelineDock: React.FC<TimelineDockProps> = ({
  height,
  onResizeHeight,
  selectedAsset,
  meta,
  activeClip,
  telemetry,
  frameParticles,
  paused,
  timeScale,
  subframeSmooth,
  clipMorph,
  effectMode,
  deformAmount,
  onTogglePause,
  onSetTimeScale,
  onSeekFrame,
  onSeekProgress,
  getFrameRgba,
  cacheEpoch,
  dockMode,
  onChangeDockMode,
  storyboard,
  storyboardPlaying,
  storyboardPlayheadMs,
  availableClips,
  availablePresets,
  availableAssets,
  defaultActorId,
  onSelectInspectActor,
  onChangeStoryboard,
  onPlayStoryboard,
  onStopStoryboard,
}) => {
  const [particleTab, setParticleTab] = useState<ParticleTab>('summary');
  const [zoom, setZoom] = useState<ZoomKey>('M');
  const [thumbUrls, setThumbUrls] = useState<Record<number, string>>({});
  const thumbCacheRef = useRef<Map<string, string>>(new Map());
  const scratchCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const stripScrollRef = useRef<HTMLDivElement | null>(null);
  const trackInnerRef = useRef<HTMLDivElement | null>(null);
  const scrubbingRef = useRef(false);
  const resizingRef = useRef<{ startY: number; startH: number } | null>(null);

  const cellW = ZOOM_WIDTH[zoom];
  const cellGap = 2;
  const stepW = cellW + cellGap;

  const keyframeIndices = useMemo(
    () => activeClip?.keyframeIndices ?? [],
    [activeClip?.id, activeClip?.keyframeIndices]
  );
  const frameCount = Math.max(keyframeIndices.length, 1);
  const totalTrackW = frameCount * stepW - cellGap;

  const localFrameIdx = telemetry?.localFrameIdx ?? 0;
  const globalFrameIdx = keyframeIndices[localFrameIdx] ?? telemetry?.globalFrameIdx ?? 0;
  const durationMs = activeClip?.durationMs ?? telemetry?.durationMs ?? 0;
  const progress = Math.max(0, Math.min(1, telemetry?.progress ?? 0));
  const currentMs = telemetry?.clipClockMs ?? progress * durationMs;

  // Clear thumbnail cache when bundle reloads
  useEffect(() => {
    thumbCacheRef.current.clear();
    setThumbUrls({});
  }, [cacheEpoch]);

  // Decode visible clip thumbnails once from real WASM RGBA8 buffers
  useEffect(() => {
    if (!meta || !activeClip || !meta.cardWidth || !meta.cardHeight) return;
    if (!scratchCanvasRef.current) {
      scratchCanvasRef.current = document.createElement('canvas');
    }
    const canvas = scratchCanvasRef.current;
    const nextUpdates: Record<number, string> = {};
    let changed = false;

    for (const gIdx of activeClip.keyframeIndices) {
      const key = `${cacheEpoch}:${gIdx}`;
      let url = thumbCacheRef.current.get(key);
      if (!url) {
        const rgba = getFrameRgba(gIdx);
        if (rgba && rgba.length >= meta.cardWidth * meta.cardHeight * 4) {
          const encoded = rgbaToDataUrl(rgba, meta.cardWidth, meta.cardHeight, canvas);
          if (encoded) {
            url = encoded;
            thumbCacheRef.current.set(key, encoded);
          }
        }
      }
      if (url && thumbUrls[gIdx] !== url) {
        nextUpdates[gIdx] = url;
        changed = true;
      }
    }

    if (changed) {
      setThumbUrls((prev) => ({ ...prev, ...nextUpdates }));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [meta?.bundleId, activeClip?.id, cacheEpoch]);

  // Auto-keep active playhead frame gently in view during playback
  useEffect(() => {
    const scroller = stripScrollRef.current;
    if (!scroller || scrubbingRef.current) return;
    const x = localFrameIdx * stepW;
    const left = scroller.scrollLeft;
    const right = left + scroller.clientWidth;
    if (x < left + 24) {
      scroller.scrollLeft = Math.max(0, x - 24);
    } else if (x + cellW > right - 24) {
      scroller.scrollLeft = x - scroller.clientWidth + cellW + 40;
    }
  }, [localFrameIdx, stepW, cellW]);

  const maxDeltaInClip = useMemo(() => {
    if (!meta || !activeClip) return 1;
    let maxD = 1;
    for (const gIdx of activeClip.keyframeIndices) {
      const d = meta.frameDeltas[gIdx] ?? 0;
      if (d > maxD) maxD = d;
    }
    return maxD;
  }, [meta, activeClip]);

  const scrubFromClientX = (clientX: number) => {
    const inner = trackInnerRef.current;
    if (!inner || totalTrackW <= 0) return;
    const rect = inner.getBoundingClientRect();
    const p = Math.max(0, Math.min(0.9999, (clientX - rect.left) / totalTrackW));
    onSeekProgress(p);
  };

  const particles = frameParticles ?? telemetry?.particles ?? null;
  const playheadX = Math.max(0, Math.min(totalTrackW, progress * totalTrackW));
  const is3dVoxel = selectedAsset?.category === '3d-voxel';

  const toolbarBtnStyle: React.CSSProperties = {
    background: '#151c29',
    color: '#cbd5e1',
    border: BORDER,
    borderRadius: 3,
    height: 22,
    minWidth: 24,
    padding: '0 6px',
    fontSize: 11,
    fontFamily: MONO,
    cursor: 'pointer',
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
  };

  return (
    <footer
      style={{
        height,
        background: '#10151f',
        borderTop: BORDER,
        display: 'flex',
        flexDirection: 'column',
        minHeight: 0,
        position: 'relative',
        userSelect: 'none',
      }}
    >
      {/* Top Vertical Resize Handle */}
      <div
        title="Drag to resize timeline dock"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          resizingRef.current = { startY: e.clientY, startH: height };
        }}
        onPointerMove={(e) => {
          if (!resizingRef.current) return;
          const delta = resizingRef.current.startY - e.clientY;
          onResizeHeight(Math.max(176, Math.min(420, resizingRef.current.startH + delta)));
        }}
        onPointerUp={(e) => {
          if (resizingRef.current) {
            e.currentTarget.releasePointerCapture(e.pointerId);
            resizingRef.current = null;
          }
        }}
        style={{
          height: 5,
          cursor: 'ns-resize',
          background: 'transparent',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          flexShrink: 0,
        }}
      >
        <div style={{ width: 40, height: 2, borderRadius: 2, background: '#2d3a52' }} />
      </div>

      {/* Transport & Controls Toolbar */}
      <div
        style={{
          height: 34,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '0 10px',
          borderBottom: BORDER,
          background: '#121824',
          gap: 10,
          flexShrink: 0,
          fontFamily: MONO,
          fontSize: 11,
        }}
      >
        {/* Left: Transport */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
          <button
            title="First frame"
            style={toolbarBtnStyle}
            onClick={() => onSeekFrame(0, true)}
          >
            |&lt;
          </button>
          <button
            title="Previous frame (ArrowLeft)"
            style={toolbarBtnStyle}
            onClick={() => onSeekFrame(Math.max(0, localFrameIdx - 1), true)}
          >
            &lt;
          </button>
          <button
            title="Play / Pause (Space)"
            onClick={onTogglePause}
            style={{
              ...toolbarBtnStyle,
              minWidth: 52,
              background: paused ? '#2d2218' : '#16304c',
              color: paused ? '#fbbf24' : '#7dd3fc',
              borderColor: paused ? '#784f22' : '#2f5f8f',
              fontWeight: 600,
            }}
          >
            {paused ? '▶ Play' : '❚❚'}
          </button>
          <button
            title="Next frame (ArrowRight)"
            style={toolbarBtnStyle}
            onClick={() => onSeekFrame(Math.min(frameCount - 1, localFrameIdx + 1), true)}
          >
            &gt;
          </button>
          <button
            title="Last frame"
            style={toolbarBtnStyle}
            onClick={() => onSeekFrame(frameCount - 1, true)}
          >
            &gt;|
          </button>

          <span style={{ width: 1, height: 16, background: '#232d3f', margin: '0 6px' }} />

          <span style={{ color: '#e2e8f0', fontVariantNumeric: 'tabular-nums' }}>
            {formatTimecode(currentMs)}
            <span style={{ color: '#475569' }}> / {formatTimecode(durationMs)}</span>
          </span>

          <span
            style={{
              marginLeft: 6,
              padding: '2px 7px',
              background: '#0b0f17',
              border: BORDER,
              borderRadius: 3,
              color: '#38bdf8',
              fontSize: 10.5,
              fontVariantNumeric: 'tabular-nums',
            }}
          >
            F{String(localFrameIdx).padStart(2, '0')}/{frameCount} · #{String(globalFrameIdx).padStart(3, '0')}
          </span>

          {meta?.actors && meta.actors.length > 1 && (
            <>
              <span style={{ width: 1, height: 16, background: '#232d3f', margin: '0 4px' }} />
              <label
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 5,
                  color: '#94a3b8',
                  fontSize: 10,
                }}
              >
                <span>ACTOR</span>
                <select
                  aria-label="Inspect Actor"
                  value={meta.actorId}
                  onChange={(e) => onSelectInspectActor?.(e.target.value)}
                  style={{
                    background: '#0b0f17',
                    color: '#7dd3fc',
                    border: BORDER,
                    borderRadius: 3,
                    height: 22,
                    padding: '0 6px',
                    fontSize: 10.5,
                    fontFamily: MONO,
                    maxWidth: 185,
                    cursor: 'pointer',
                  }}
                >
                  {meta.actors.map((actor) => (
                    <option key={actor.id} value={actor.id}>
                      {actor.roleTag ? `${actor.id} · ${actor.roleTag}` : actor.id}
                    </option>
                  ))}
                </select>
              </label>
            </>
          )}
        </div>

        {/* Right: Speed, Zoom, Particle View Switch */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <div style={{ display: 'inline-flex', border: BORDER, borderRadius: 3, overflow: 'hidden' }}>
            {[0.5, 1, 2].map((s) => (
              <button
                key={s}
                onClick={() => onSetTimeScale(s)}
                style={{
                  background: Math.abs(timeScale - s) < 0.05 ? '#1e3a5f' : '#111620',
                  color: Math.abs(timeScale - s) < 0.05 ? '#e0f2fe' : '#64748b',
                  border: 'none',
                  padding: '2px 6px',
                  fontSize: 10,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {s}x
              </button>
            ))}
          </div>

          <div style={{ display: 'inline-flex', border: BORDER, borderRadius: 3, overflow: 'hidden' }}>
            {(['S', 'M', 'L'] as ZoomKey[]).map((z) => (
              <button
                key={z}
                title={`Thumbnail size ${z}`}
                onClick={() => setZoom(z)}
                style={{
                  background: zoom === z ? '#1e3a5f' : '#111620',
                  color: zoom === z ? '#e0f2fe' : '#64748b',
                  border: 'none',
                  padding: '2px 6px',
                  fontSize: 10,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {z}
              </button>
            ))}
          </div>

          <span style={{ width: 1, height: 16, background: '#232d3f' }} />

          <div style={{ display: 'inline-flex', border: BORDER, borderRadius: 3, overflow: 'hidden' }}>
            {([
              ['frames', 'Frames · 帧轨'],
              ['storyboard', 'Storyboard · 导演分镜'],
            ] as const).map(([mode, label]) => (
              <button
                key={mode}
                onClick={() => onChangeDockMode(mode)}
                style={{
                  background: dockMode === mode ? '#1e3a5f' : '#111620',
                  color: dockMode === mode ? '#e0f2fe' : '#64748b',
                  border: 'none',
                  padding: '2px 8px',
                  fontSize: 10,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {label}
              </button>
            ))}
          </div>

          <span style={{ width: 1, height: 16, background: '#232d3f' }} />

          <div style={{ display: 'inline-flex', border: BORDER, borderRadius: 3, overflow: 'hidden' }}>
            {([
              ['summary', '粒子摘要'],
              ['grid', '粒子明细'],
            ] as const).map(([tab, label]) => (
              <button
                key={tab}
                onClick={() => setParticleTab(tab)}
                style={{
                  background: particleTab === tab ? '#1e3a5f' : '#111620',
                  color: particleTab === tab ? '#e0f2fe' : '#64748b',
                  border: 'none',
                  padding: '2px 8px',
                  fontSize: 10,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
      </div>

      {/* Main Dock Split: Storyboard Editor OR 3D Sparse Volume Telemetry OR 2D NLE Filmstrip + Particle Data */}
      {dockMode === 'storyboard' ? (
        <StoryboardEditor
          sequence={storyboard}
          playing={storyboardPlaying}
          playheadMs={storyboardPlayheadMs}
          defaultActorId={defaultActorId}
          availableClips={availableClips}
          availablePresets={availablePresets}
          availableAssets={availableAssets}
          onChange={onChangeStoryboard}
          onPlay={onPlayStoryboard}
          onStop={onStopStoryboard}
        />
      ) : is3dVoxel ? (
        <div
          style={{
            flex: 1,
            minHeight: 0,
            display: 'grid',
            gridTemplateColumns: '1fr 330px',
            overflow: 'hidden',
            fontFamily: MONO,
          }}
        >
          <div
            style={{
              padding: '14px 18px',
              background: '#0c1018',
              display: 'flex',
              flexDirection: 'column',
              justifyContent: 'center',
              gap: 10,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <span
                style={{
                  fontSize: 10,
                  padding: '2px 7px',
                  borderRadius: 3,
                  background: '#16304c',
                  border: '1px solid #2f5f8f',
                  color: '#7dd3fc',
                }}
              >
                {selectedAsset?.isMacroScene ? '3D LIVING WORLD' : '3D SHOWROOM STAGE'}
              </span>
              <span style={{ fontSize: 12, color: '#e2e8f0', fontWeight: 600 }}>
                {selectedAsset?.label}
              </span>
              <span style={{ fontSize: 10.5, color: '#64748b' }}>
                {selectedAsset?.isMacroScene
                  ? `32³ greedy chunks · ${meta?.sceneStats?.actors ?? 0} articulated actors · water reflection · choreography`
                  : meta?.sceneStats
                    ? `${meta.sceneStats.actors} actors · ${meta.sceneStats.bricks} bricks · ${meta.sceneStats.chunks} chunks · 3D PBR & skeletal`
                    : '2-level 8×8×8 sparse shell · 4 studio lights · 3D skeletal animations'}
              </span>
            </div>

            {/* Interactive 3D Animation Progress Scrubber */}
            <div
              onPointerDown={(e) => {
                scrubbingRef.current = true;
                e.currentTarget.setPointerCapture(e.pointerId);
                const r = e.currentTarget.getBoundingClientRect();
                onSeekProgress(Math.max(0, Math.min(0.9999, (e.clientX - r.left) / Math.max(r.width, 1))));
              }}
              onPointerMove={(e) => {
                if (!scrubbingRef.current) return;
                const r = e.currentTarget.getBoundingClientRect();
                onSeekProgress(Math.max(0, Math.min(0.9999, (e.clientX - r.left) / Math.max(r.width, 1))));
              }}
              onPointerUp={(e) => {
                if (scrubbingRef.current) {
                  e.currentTarget.releasePointerCapture(e.pointerId);
                  scrubbingRef.current = false;
                }
              }}
              style={{
                position: 'relative',
                height: 30,
                borderRadius: 3,
                background: 'linear-gradient(90deg, #16263d 0%, #1c314e 50%, #16263d 100%)',
                border: '1px solid #284266',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                padding: '0 12px',
                fontSize: 10.5,
                color: '#93c5fd',
                cursor: 'ew-resize',
                overflow: 'hidden',
              }}
            >
              <div
                style={{
                  position: 'absolute',
                  left: 0,
                  top: 0,
                  bottom: 0,
                  width: `${Math.round(progress * 100)}%`,
                  background: 'rgba(56, 189, 248, 0.16)',
                  borderRight: '2px solid #38bdf8',
                  pointerEvents: 'none',
                }}
              />
              <span style={{ position: 'relative', zIndex: 1 }}>
                {selectedAsset?.isMacroScene
                  ? 'WORLD TIMELINE · Drag to scrub · Clip / Choreography Active'
                  : `ANIM TRACK · ${activeClip?.id ?? 'hero_idle'} · ${(durationMs / 1000).toFixed(1)}s Loop`}
              </span>
              <span style={{ position: 'relative', zIndex: 1, color: '#38bdf8' }}>
                LMB Orbit · RMB Pan · WASD/QE Fly · R Reset
              </span>
            </div>

            <div style={{ fontSize: 10, color: '#64748b' }}>
              {selectedAsset?.notice}
            </div>
          </div>

          <div
            style={{
              borderLeft: BORDER,
              background: '#111620',
              padding: '10px 12px',
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
              minHeight: 0,
              overflowY: 'auto',
            }}
          >
            <div style={{ fontSize: 10, color: '#94a3b8', letterSpacing: '0.07em', textTransform: 'uppercase' }}>
              {selectedAsset?.isMacroScene ? '3D World Telemetry' : 'Live 3D Scene Telemetry'}
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 5 }}>
              {selectedAsset?.isMacroScene ? (
                <>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '6px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>WORLD CHUNKS</div>
                    <div style={{ fontSize: 13, color: '#38bdf8', fontWeight: 600 }}>
                      {meta?.sceneStats ? meta.sceneStats.chunks.toLocaleString() : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '6px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>RIGGED ACTORS</div>
                    <div style={{ fontSize: 13, color: '#e2e8f0', fontWeight: 600 }}>
                      {meta?.sceneStats ? meta.sceneStats.actors.toLocaleString() : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '6px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>DYNAMIC BRICKS</div>
                    <div style={{ fontSize: 12, color: '#cbd5e1', fontWeight: 600 }}>
                      {meta?.sceneStats ? meta.sceneStats.bricks.toLocaleString() : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '6px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>BUNDLE SIZE</div>
                    <div style={{ fontSize: 12, color: '#fbbf24', fontWeight: 600 }}>
                      {meta?.sceneStats && meta.sceneStats.bundleBytes > 0
                        ? `${(meta.sceneStats.bundleBytes / 1024).toFixed(1)} KB`
                        : selectedAsset?.vxcKb
                          ? `${selectedAsset.vxcKb.toFixed(1)} KB`
                          : '—'}
                    </div>
                  </div>
                </>
              ) : (
                <>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '5px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>ACTORS</div>
                    <div style={{ fontSize: 12.5, color: '#34d399', fontWeight: 600 }}>
                      {meta?.sceneStats ? meta.sceneStats.actors.toLocaleString() : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '5px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>BRICKS</div>
                    <div style={{ fontSize: 12.5, color: '#38bdf8', fontWeight: 600 }}>
                      {meta?.sceneStats ? meta.sceneStats.bricks.toLocaleString() : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '5px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>CHUNKS</div>
                    <div style={{ fontSize: 12, color: '#e2e8f0', fontWeight: 600 }}>
                      {meta?.sceneStats ? meta.sceneStats.chunks.toLocaleString() : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '5px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>
                      {selectedAsset?.voxels ? 'VOXELS / RES' : 'CLIPS / RES'}
                    </div>
                    <div style={{ fontSize: 11.5, color: '#cbd5e1', fontWeight: 600 }}>
                      {selectedAsset?.voxels
                        ? `${selectedAsset.voxels.toLocaleString()}${selectedAsset.resolution ? ` · ${selectedAsset.resolution}` : ''}`
                        : selectedAsset?.resolution
                          ? selectedAsset.resolution
                          : meta
                            ? `${meta.clips.length} clips · ${meta.totalFrames}f`
                            : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '5px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>
                      {typeof selectedAsset?.occupancyPct === 'number' ? 'OCCUPANCY' : 'CARDS'}
                    </div>
                    <div style={{ fontSize: 12, color: '#a78bfa', fontWeight: 600 }}>
                      {typeof selectedAsset?.occupancyPct === 'number'
                        ? `${selectedAsset.occupancyPct.toFixed(1)}%`
                        : meta?.sceneStats
                          ? meta.sceneStats.cards.toLocaleString()
                          : '—'}
                    </div>
                  </div>
                  <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '5px 8px' }}>
                    <div style={{ fontSize: 8.5, color: '#64748b' }}>BUNDLE SIZE</div>
                    <div style={{ fontSize: 12, color: '#fbbf24', fontWeight: 600 }}>
                      {meta?.sceneStats && meta.sceneStats.bundleBytes > 0
                        ? `${(meta.sceneStats.bundleBytes / 1024).toFixed(1)} KB`
                        : selectedAsset?.vxcKb
                          ? `${selectedAsset.vxcKb.toFixed(1)} KB`
                          : '—'}
                    </div>
                  </div>
                </>
              )}
            </div>
            {selectedAsset?.benchFps ? (
              <div style={{ fontSize: 10, color: '#64748b' }}>
                Apple M4 Metal Bench: <span style={{ color: '#22c55e' }}>{selectedAsset.benchFps.toFixed(0)} FPS</span> (1280×720)
              </div>
            ) : null}
          </div>
        </div>
      ) : (
      <div
        style={{
          flex: 1,
          minHeight: 0,
          display: 'grid',
          gridTemplateColumns: '1fr 330px',
          overflow: 'hidden',
        }}
      >
        {/* Left: Scrubber Ruler + Real Frame Filmstrip + Clip Bar */}
        <div
          ref={stripScrollRef}
          style={{
            overflowX: 'auto',
            overflowY: 'hidden',
            padding: '6px 12px 8px',
            minWidth: 0,
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
            background: '#0c1018',
          }}
        >
          <div
            ref={trackInnerRef}
            style={{
              position: 'relative',
              width: Math.max(totalTrackW, 320),
              display: 'flex',
              flexDirection: 'column',
              gap: 5,
              flexShrink: 0,
            }}
          >
            {/* Interactive Ruler / Scrubber Track */}
            <div
              onPointerDown={(e) => {
                scrubbingRef.current = true;
                e.currentTarget.setPointerCapture(e.pointerId);
                scrubFromClientX(e.clientX);
              }}
              onPointerMove={(e) => {
                if (!scrubbingRef.current) return;
                scrubFromClientX(e.clientX);
              }}
              onPointerUp={(e) => {
                if (scrubbingRef.current) {
                  e.currentTarget.releasePointerCapture(e.pointerId);
                  scrubbingRef.current = false;
                }
              }}
              style={{
                height: 20,
                position: 'relative',
                background: '#131924',
                border: BORDER,
                borderRadius: 3,
                cursor: 'ew-resize',
              }}
            >
              {keyframeIndices.map((_, i) => {
                const x = i * stepW + cellW * 0.5;
                const major = i % 4 === 0 || i === frameCount - 1;
                return (
                  <div
                    key={`tick-${i}`}
                    style={{
                      position: 'absolute',
                      left: x,
                      bottom: 0,
                      width: 1,
                      height: major ? 18 : 6,
                      background: major ? '#475569' : '#253044',
                      pointerEvents: 'none',
                    }}
                  >
                    {major && (
                      <span
                        style={{
                          position: 'absolute',
                          top: 1,
                          left: 3,
                          fontSize: 8.5,
                          fontFamily: MONO,
                          color: '#64748b',
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {i}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>

            {/* Real Per-Frame RGBA8 Thumbnail Filmstrip */}
            <div
              style={{
                display: 'flex',
                gap: cellGap,
                alignItems: 'stretch',
                position: 'relative',
              }}
            >
              {keyframeIndices.map((gIdx, i) => {
                const isActive = i === localFrameIdx;
                const url = thumbUrls[gIdx];
                const delta = meta?.frameDeltas[gIdx] ?? 0;
                const barRatio = Math.max(0.06, Math.min(1, delta / maxDeltaInClip));
                return (
                  <button
                    key={`${activeClip?.id ?? 'clip'}-${i}-${gIdx}`}
                    onClick={() => onSeekFrame(i, true)}
                    title={`Frame ${i} (global #${gIdx}) · Δ${delta} px`}
                    style={{
                      width: cellW,
                      flexShrink: 0,
                      padding: 2,
                      background: isActive ? '#172d47' : '#141b28',
                      border: `1px solid ${isActive ? '#38bdf8' : '#222c3e'}`,
                      borderRadius: 3,
                      cursor: 'pointer',
                      display: 'flex',
                      flexDirection: 'column',
                      alignItems: 'center',
                      gap: 2,
                      position: 'relative',
                    }}
                  >
                    <div
                      style={{
                        width: cellW - 6,
                        height: Math.round((cellW - 6) * 1.14),
                        background:
                          'repeating-conic-gradient(#1a2232 0% 25%, #121824 0% 50%) 50% / 8px 8px',
                        borderRadius: 2,
                        overflow: 'hidden',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                      }}
                    >
                      {url ? (
                        <img
                          src={url}
                          alt={`F${i}`}
                          draggable={false}
                          style={{
                            width: '100%',
                            height: '100%',
                            objectFit: 'contain',
                            imageRendering: 'pixelated',
                          }}
                        />
                      ) : (
                        <span style={{ fontSize: 8.5, fontFamily: MONO, color: '#475569' }}>
                          {i}
                        </span>
                      )}
                    </div>
                    <div
                      style={{
                        width: '100%',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        fontFamily: MONO,
                        fontSize: 8.5,
                        color: isActive ? '#7dd3fc' : '#64748b',
                        padding: '0 1px',
                      }}
                    >
                      <span>{String(i).padStart(2, '0')}</span>
                      <span style={{ color: '#475569' }}>#{gIdx}</span>
                    </div>
                    {/* Motion Delta Sparkbar */}
                    <div
                      style={{
                        width: '100%',
                        height: 3,
                        background: '#0f141e',
                        borderRadius: 1,
                        overflow: 'hidden',
                      }}
                    >
                      <div
                        style={{
                          width: `${Math.round(barRatio * 100)}%`,
                          height: '100%',
                          background: isActive ? '#38bdf8' : '#3b5b8c',
                        }}
                      />
                    </div>
                  </button>
                );
              })}
            </div>

            {/* Secondary Clip & FX Track Bar */}
            <div
              style={{
                height: 22,
                borderRadius: 3,
                background: 'linear-gradient(90deg, #16263d 0%, #1a2d48 100%)',
                border: '1px solid #284266',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                padding: '0 8px',
                fontFamily: MONO,
                fontSize: 10,
                color: '#93c5fd',
              }}
            >
              <span>
                TRACK 01 · {activeClip?.id ?? '—'} · {frameCount}f · {(durationMs / 1000).toFixed(1)}s
              </span>
              <span style={{ display: 'flex', gap: 6, fontSize: 9.5 }}>
                {subframeSmooth && (
                  <span style={{ color: '#38bdf8' }}>Sub-frame Flow</span>
                )}
                {clipMorph && (
                  <span style={{ color: '#a5b4fc' }}>Morph</span>
                )}
                {deformAmount > 0.005 && (
                  <span style={{ color: '#fdba74' }}>
                    {effectMode === 'implode' ? 'Singularity' : 'Shatter'} {Math.round(deformAmount * 100)}%
                  </span>
                )}
                {telemetry?.morphActive && (
                  <span style={{ color: '#f59e0b' }}>
                    MORPHING {(telemetry.frameBlend * 100).toFixed(0)}%
                  </span>
                )}
              </span>
            </div>

            {/* Continuous Playhead Line */}
            <div
              style={{
                position: 'absolute',
                top: 0,
                bottom: 0,
                left: playheadX,
                width: 1.5,
                background: '#38bdf8',
                pointerEvents: 'none',
                boxShadow: '0 0 6px rgba(56, 189, 248, 0.7)',
              }}
            >
              <div
                style={{
                  position: 'absolute',
                  top: 0,
                  left: -4,
                  width: 9,
                  height: 7,
                  background: '#38bdf8',
                  clipPath: 'polygon(0 0, 100% 0, 50% 100%)',
                }}
              />
            </div>
          </div>
        </div>

        {/* Right Sidebar: Live Per-Frame Particle Data Inspector */}
        <div
          style={{
            borderLeft: BORDER,
            background: '#111620',
            padding: '8px 10px',
            display: 'flex',
            flexDirection: 'column',
            minHeight: 0,
            overflow: 'hidden',
            fontFamily: MONO,
          }}
        >
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              marginBottom: 6,
              flexShrink: 0,
            }}
          >
            <span style={{ fontSize: 10, color: '#94a3b8', letterSpacing: '0.07em', textTransform: 'uppercase' }}>
              Frame #{String(globalFrameIdx).padStart(3, '0')} 粒子数据
            </span>
            <span style={{ fontSize: 9.5, color: '#475569' }}>
              {particles ? `${particles.width}×${particles.height}` : '—'}
            </span>
          </div>

          {!particles ? (
            <div style={{ fontSize: 10.5, color: '#64748b', paddingTop: 12 }}>
              等待 WebGPU 引擎读取当前帧 RGBA8 粒子缓冲...
            </div>
          ) : particleTab === 'summary' ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 5, minHeight: 0, overflowY: 'auto' }}>
              {/* 4 KPI Tiles */}
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 4 }}>
                <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '3px 6px' }}>
                  <div style={{ fontSize: 8.5, color: '#64748b' }}>ACTIVE PARTICLES</div>
                  <div style={{ fontSize: 12, color: '#38bdf8', fontWeight: 600 }}>
                    {particles.activeCount.toLocaleString()}
                  </div>
                </div>
                <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '3px 6px' }}>
                  <div style={{ fontSize: 8.5, color: '#64748b' }}>COVERAGE</div>
                  <div style={{ fontSize: 12, color: '#e2e8f0', fontWeight: 600 }}>
                    {particles.coveragePct.toFixed(1)}%
                  </div>
                </div>
                <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '3px 6px' }}>
                  <div style={{ fontSize: 8.5, color: '#64748b' }}>FRAME DELTA</div>
                  <div style={{ fontSize: 11.5, color: '#fbbf24', fontWeight: 600 }}>
                    {particles.deltaFromPrev.toLocaleString()} px
                  </div>
                </div>
                <div style={{ background: '#0c1018', border: BORDER, borderRadius: 3, padding: '3px 6px' }}>
                  <div style={{ fontSize: 8.5, color: '#64748b' }}>BBOX (W×H)</div>
                  <div style={{ fontSize: 11.5, color: '#cbd5e1', fontWeight: 600 }}>
                    {particles.bbox[2] - particles.bbox[0] + 1}×{particles.bbox[3] - particles.bbox[1] + 1}
                  </div>
                </div>
              </div>

              <div style={{ fontSize: 9.5, color: '#64748b', display: 'flex', justifyContent: 'space-between' }}>
                <span>质心 ({particles.centroid[0].toFixed(1)}, {particles.centroid[1].toFixed(1)})</span>
                <span>Blend {(telemetry?.frameBlend ?? 0).toFixed(2)}</span>
              </div>

              {/* Dominant Color Stacked Distribution Bar */}
              <div>
                <div
                  style={{
                    height: 7,
                    borderRadius: 2,
                    overflow: 'hidden',
                    display: 'flex',
                    background: '#0c1018',
                    border: BORDER,
                    marginBottom: 5,
                  }}
                >
                  {particles.dominantColors.map((c) => (
                    <div
                      key={c.hex}
                      title={`${c.hex} · ${c.count} px (${c.pct}%)`}
                      style={{
                        width: `${Math.max(c.pct, 2)}%`,
                        background: c.hex,
                      }}
                    />
                  ))}
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 4 }}>
                  {particles.dominantColors.slice(0, 6).map((c) => (
                    <div
                      key={c.hex}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        fontSize: 9.5,
                        background: '#0c1018',
                        border: '1px solid #1d2637',
                        borderRadius: 2,
                        padding: '2px 5px',
                        color: '#cbd5e1',
                      }}
                    >
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                        <span
                          style={{
                            width: 8,
                            height: 8,
                            borderRadius: 1,
                            background: c.hex,
                            border: '1px solid rgba(255,255,255,0.2)',
                          }}
                        />
                        {c.hex}
                      </span>
                      <span style={{ color: '#64748b' }}>{c.pct.toFixed(0)}%</span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          ) : (
            <div
              style={{
                flex: 1,
                minHeight: 0,
                overflowY: 'auto',
                background: '#0c1018',
                border: BORDER,
                borderRadius: 3,
                fontSize: 9.5,
              }}
            >
              <table style={{ width: '100%', borderCollapse: 'collapse', fontVariantNumeric: 'tabular-nums' }}>
                <thead style={{ position: 'sticky', top: 0, background: '#141b28', color: '#64748b' }}>
                  <tr>
                    <th style={{ textAlign: 'left', padding: '3px 5px', fontWeight: 500 }}>#</th>
                    <th style={{ textAlign: 'left', padding: '3px 5px', fontWeight: 500 }}>X,Y</th>
                    <th style={{ textAlign: 'left', padding: '3px 5px', fontWeight: 500 }}>COLOR</th>
                    <th style={{ textAlign: 'right', padding: '3px 5px', fontWeight: 500 }}>RGBA</th>
                  </tr>
                </thead>
                <tbody>
                  {particles.sampleParticles.map((p) => (
                    <tr key={p.idx} style={{ borderTop: '1px solid #171f2e' }}>
                      <td style={{ padding: '2px 5px', color: '#475569' }}>{p.idx}</td>
                      <td style={{ padding: '2px 5px', color: '#94a3b8' }}>
                        {p.x},{p.y}
                      </td>
                      <td style={{ padding: '2px 5px', color: '#e2e8f0' }}>
                        <span
                          style={{
                            display: 'inline-block',
                            width: 8,
                            height: 8,
                            borderRadius: 1,
                            background: p.hex,
                            marginRight: 4,
                            verticalAlign: 'middle',
                            border: '1px solid rgba(255,255,255,0.2)',
                          }}
                        />
                        {p.hex}
                      </td>
                      <td style={{ padding: '2px 5px', textAlign: 'right', color: '#64748b' }}>
                        {p.r},{p.g},{p.b},{p.a}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>
      )}
    </footer>
  );
};
