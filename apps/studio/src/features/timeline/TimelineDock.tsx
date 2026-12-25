import React, { useEffect, useMemo, useRef, useState } from 'react';
import type {
  VoxletFrameParticles,
  VoxletInspectionClip,
  VoxletInspectionMeta,
  VoxletPlaybackTelemetry,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import {
  BORDER,
  COLORS,
  IconPause,
  IconPlay,
  IconSkipEnd,
  IconSkipStart,
  IconStepBack,
  IconStepForward,
  SANS,
  SegmentedControl,
  localizeAssetLabel,
  useI18n,
} from '../../shared';
import { StoryboardEditor } from './StoryboardEditor';

export type DockMode = 'frames' | 'storyboard';
type ParticleTab = 'summary' | 'grid';
type ZoomKey = 'S' | 'M' | 'L';

const ZOOM_WIDTH: Record<ZoomKey, number> = {
  S: 34,
  M: 44,
  L: 58,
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
  cardCodec?: string;
  cardPaletteColors?: number;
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
  cardCodec,
  cardPaletteColors,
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
  const { lang, tr } = useI18n();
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
  const cellGap = 3;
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

  useEffect(() => {
    thumbCacheRef.current.clear();
    setThumbUrls({});
  }, [cacheEpoch]);

  useEffect(() => {
    if (!meta || !activeClip || !meta.cardWidth || !meta.cardHeight) return;
    if (!scratchCanvasRef.current) {
      scratchCanvasRef.current = document.createElement('canvas');
    }
    const canvas = scratchCanvasRef.current;
    const nextUpdates: Record<number, string> = {};
    let changed = false;

    // Decode in storage order while preserving the clip's playback and display order.
    for (const gIdx of [...keyframeIndices].sort((a, b) => a - b)) {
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
  const resolvedCardCodec = cardCodec ?? meta?.cardCodec;
  const resolvedPaletteColors = cardPaletteColors ?? meta?.cardPaletteColors;

  const normalizedSpeed =
    Math.abs(timeScale - 0.5) < 0.05 ? 0.5 : Math.abs(timeScale - 2) < 0.05 ? 2 : 1;

  return (
    <footer
      style={{
        height,
        background: COLORS.bgPanel,
        borderTop: BORDER,
        display: 'flex',
        flexDirection: 'column',
        minHeight: 0,
        position: 'relative',
        userSelect: 'none',
        fontFamily: SANS,
      }}
    >
      {/* Top Vertical Resize Handle */}
      <div
        className="vx-resize-bar"
        title={tr('Drag to resize timeline height', '拖动调整时间轴高度')}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          resizingRef.current = { startY: e.clientY, startH: height };
        }}
        onPointerMove={(e) => {
          if (!resizingRef.current) return;
          const delta = resizingRef.current.startY - e.clientY;
          onResizeHeight(Math.max(152, Math.min(420, resizingRef.current.startH + delta)));
        }}
        onPointerUp={(e) => {
          if (resizingRef.current) {
            e.currentTarget.releasePointerCapture(e.pointerId);
            resizingRef.current = null;
          }
        }}
      >
        <div className="vx-resize-bar-pill" />
      </div>

      {/* Crisp 38px Transport & Mode Bar */}
      <div
        style={{
          height: 38,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '0 12px',
          borderBottom: BORDER,
          background: COLORS.bgPanel,
          gap: 10,
          flexShrink: 0,
        }}
      >
        {/* Left: Transport Buttons + Timecode */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
          <button
            type="button"
            className="vx-transport-btn"
            title={tr('First Frame', '跳到首帧')}
            onClick={() => onSeekFrame(0, true)}
          >
            <IconSkipStart size={13} />
          </button>
          <button
            type="button"
            className="vx-transport-btn"
            title={tr('Previous Frame (←)', '上一帧 (←)')}
            onClick={() => onSeekFrame(Math.max(0, localFrameIdx - 1), true)}
          >
            <IconStepBack size={13} />
          </button>
          <button
            type="button"
            className="vx-btn vx-btn-primary"
            title={tr('Play / Pause (Space)', '播放 / 暂停 (空格)')}
            onClick={onTogglePause}
            style={{
              width: 30,
              height: 26,
              padding: 0,
              borderRadius: 7,
              margin: '0 2px',
            }}
          >
            {paused ? <IconPlay size={13} /> : <IconPause size={13} />}
          </button>
          <button
            type="button"
            className="vx-transport-btn"
            title={tr('Next Frame (→)', '下一帧 (→)')}
            onClick={() => onSeekFrame(Math.min(frameCount - 1, localFrameIdx + 1), true)}
          >
            <IconStepForward size={13} />
          </button>
          <button
            type="button"
            className="vx-transport-btn"
            title={tr('Last Frame', '跳到末帧')}
            onClick={() => onSeekFrame(frameCount - 1, true)}
          >
            <IconSkipEnd size={13} />
          </button>

          <span
            aria-hidden="true"
            style={{ width: 1, height: 15, background: 'rgba(255,255,255,0.1)', margin: '0 7px' }}
          />

          <span className="vx-num" style={{ fontSize: 11.5, color: COLORS.textPrimary }}>
            {formatTimecode(currentMs)}
            <span style={{ color: COLORS.textTertiary }}> / {formatTimecode(durationMs)}</span>
          </span>

          <span
            className="vx-num"
            style={{
              marginLeft: 6,
              padding: '2px 7px',
              background: COLORS.bgTrough,
              border: BORDER,
              borderRadius: 6,
              color: COLORS.textSecondary,
              fontSize: 10.5,
            }}
          >
            F{String(localFrameIdx).padStart(2, '0')}/{frameCount}
            <span style={{ color: COLORS.textTertiary }}> · #{String(globalFrameIdx).padStart(3, '0')}</span>
          </span>

          {meta?.actors && meta.actors.length > 1 && (
            <>
              <span
                aria-hidden="true"
                style={{ width: 1, height: 15, background: 'rgba(255,255,255,0.1)', margin: '0 6px' }}
              />
              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, color: COLORS.textTertiary, fontSize: 11 }}>
                <span>{tr('Actor', '角色')}</span>
                <select
                  aria-label={tr('Inspect actor', '选择检视角色')}
                  className="vx-input"
                  value={meta.actorId}
                  onChange={(e) => onSelectInspectActor?.(e.target.value)}
                  style={{
                    height: 24,
                    padding: '0 7px',
                    fontSize: 11,
                    maxWidth: 180,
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

        {/* Right: Speed, View Switcher, Zoom & Particle Tab */}
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <SegmentedControl<number>
            size="xs"
            ariaLabel={tr('Playback speed', '播放倍速')}
            value={normalizedSpeed}
            onChange={onSetTimeScale}
            options={[
              { value: 0.5, label: '0.5×' },
              { value: 1, label: '1×' },
              { value: 2, label: '2×' },
            ]}
          />

          <SegmentedControl<DockMode>
            size="xs"
            ariaLabel={tr('Timeline view mode', '时间轴视图')}
            value={dockMode}
            onChange={onChangeDockMode}
            options={[
              { value: 'frames', label: tr('Frames', '逐帧') },
              { value: 'storyboard', label: tr('Storyboard', '分镜') },
            ]}
          />

          {dockMode === 'frames' && !is3dVoxel && (
            <>
              <SegmentedControl<ZoomKey>
                size="xs"
                ariaLabel={tr('Thumbnail zoom', '缩略图缩放')}
                value={zoom}
                onChange={setZoom}
                options={[
                  { value: 'S', label: 'S' },
                  { value: 'M', label: 'M' },
                  { value: 'L', label: 'L' },
                ]}
              />

              <SegmentedControl<ParticleTab>
                size="xs"
                ariaLabel={tr('Frame particles panel mode', '粒子数据模式')}
                value={particleTab}
                onChange={setParticleTab}
                options={[
                  { value: 'summary', label: tr('Summary', '概览') },
                  { value: 'grid', label: tr('Detail', '明细') },
                ]}
              />
            </>
          )}
        </div>
      </div>

      {/* Main Dock Area */}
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
            gridTemplateColumns: '1fr 316px',
            overflow: 'hidden',
          }}
        >
          <div
            style={{
              padding: '10px 16px',
              background: COLORS.bgApp,
              display: 'flex',
              flexDirection: 'column',
              justifyContent: 'center',
              gap: 8,
              minWidth: 0,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
              <span
                style={{
                  fontSize: 10,
                  fontWeight: 600,
                  padding: '2px 7px',
                  borderRadius: 5,
                  background: COLORS.accentSoft,
                  border: `1px solid ${COLORS.accentBorder}`,
                  color: '#82c4ff',
                  flexShrink: 0,
                }}
              >
                {selectedAsset?.isMacroScene ? tr('3D Macro Scene', '3D 宏观场景') : tr('3D Voxel Stage', '3D 体素舞台')}
              </span>
              <span style={{ fontSize: 12, color: COLORS.textPrimary, fontWeight: 600, whiteSpace: 'nowrap' }}>
                {selectedAsset ? localizeAssetLabel(selectedAsset.id, selectedAsset.label, lang) : ''}
              </span>
              <span
                style={{
                  fontSize: 11,
                  color: COLORS.textTertiary,
                  whiteSpace: 'nowrap',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                }}
              >
                {selectedAsset?.isMacroScene
                  ? tr(
                      `32³ greedy-meshed chunks · ${meta?.sceneStats?.actors ?? 0} rigged actors · water reflection`,
                      `32³ 贪心网格区块 · ${meta?.sceneStats?.actors ?? 0} 个骨骼角色 · 水面反射`
                    )
                  : meta?.sceneStats
                    ? tr(
                        `${meta.sceneStats.actors} actors · ${meta.sceneStats.bricks} bricks · ${meta.sceneStats.chunks} chunks`,
                        `${meta.sceneStats.actors} 角色 · ${meta.sceneStats.bricks} 体素砖 · ${meta.sceneStats.chunks} 区块`
                      )
                    : tr('8×8×8 sparse surface voxels · studio PBR lighting', '8×8×8 稀疏表层微体素 · 影棚 PBR 光照')}
              </span>
            </div>

            {/* Interactive 3D Progress Scrubber */}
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
                borderRadius: 8,
                background: COLORS.bgCard,
                border: BORDER,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                padding: '0 12px',
                fontSize: 11,
                color: COLORS.textSecondary,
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
                  background: COLORS.accentSoft,
                  borderRight: `2px solid ${COLORS.accent}`,
                  pointerEvents: 'none',
                }}
              />
              <span style={{ position: 'relative', zIndex: 1, color: COLORS.textPrimary }}>
                {selectedAsset?.isMacroScene
                  ? tr('Scene Timeline · Scrub to preview choreography', '场景时间轴 · 拖动预览编排')
                  : tr(
                      `Action Track · ${activeClip?.id ?? 'hero_idle'} · ${(durationMs / 1000).toFixed(1)}s loop`,
                      `动作轨道 · ${activeClip?.id ?? 'hero_idle'} · ${(durationMs / 1000).toFixed(1)}s 循环`
                    )}
              </span>
              <span className="vx-num" style={{ position: 'relative', zIndex: 1, fontSize: 10.5, color: COLORS.textTertiary }}>
                {tr('Drag to orbit · Right-drag to pan · R reset', '左键旋转 · 右键平移 · R 重置视角')}
              </span>
            </div>
          </div>

          <div
            style={{
              borderLeft: BORDER,
              background: COLORS.bgPanel,
              padding: '8px 12px',
              display: 'flex',
              flexDirection: 'column',
              gap: 6,
              minHeight: 0,
              overflowY: 'auto',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
              <span style={{ fontSize: 11, fontWeight: 600, color: COLORS.textSecondary }}>
                {tr('3D Telemetry', '3D 实时遥测')}
              </span>
              {selectedAsset?.benchFps ? (
                <span className="vx-num" style={{ fontSize: 10, color: COLORS.green }}>
                  M4 Metal {selectedAsset.benchFps.toFixed(0)} FPS
                </span>
              ) : null}
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 5 }}>
              {[
                [tr('Actors', '角色'), meta?.sceneStats ? meta.sceneStats.actors.toLocaleString() : '—'],
                [tr('Bricks', '体素砖'), meta?.sceneStats ? meta.sceneStats.bricks.toLocaleString() : '—'],
                [tr('Chunks', '区块'), meta?.sceneStats ? meta.sceneStats.chunks.toLocaleString() : '—'],
                [
                  selectedAsset?.voxels ? tr('Voxels', '体素数') : tr('Clips', '动作'),
                  selectedAsset?.voxels
                    ? selectedAsset.voxels.toLocaleString()
                    : meta
                      ? `${meta.clips.length} · ${meta.totalFrames}f`
                      : '—',
                ],
                [
                  typeof selectedAsset?.occupancyPct === 'number'
                    ? tr('Occupancy', '体素占比')
                    : tr('Cards', '精灵卡'),
                  typeof selectedAsset?.occupancyPct === 'number'
                    ? `${selectedAsset.occupancyPct.toFixed(1)}%`
                    : meta?.sceneStats
                      ? meta.sceneStats.cards.toLocaleString()
                      : '—',
                ],
                [
                  tr('Bundle', '包体积'),
                  meta?.sceneStats && meta.sceneStats.bundleBytes > 0
                    ? `${(meta.sceneStats.bundleBytes / 1024).toFixed(1)} KB`
                    : selectedAsset?.vxcKb
                      ? `${selectedAsset.vxcKb.toFixed(1)} KB`
                      : '—',
                ],
              ].map(([label, val]) => (
                <div
                  key={label}
                  style={{
                    background: COLORS.bgCard,
                    border: BORDER,
                    borderRadius: 7,
                    padding: '4px 7px',
                  }}
                >
                  <div style={{ fontSize: 9, color: COLORS.textTertiary }}>{label}</div>
                  <div className="vx-num" style={{ fontSize: 11, color: COLORS.textPrimary, fontWeight: 600, marginTop: 1 }}>
                    {val}
                  </div>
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
            display: 'grid',
            gridTemplateColumns: '1fr 316px',
            overflow: 'hidden',
          }}
        >
          {/* Left: Ruler + Filmstrip + Clip Bar */}
          <div
            ref={stripScrollRef}
            style={{
              overflowX: 'auto',
              overflowY: 'hidden',
              padding: '6px 12px 6px',
              minWidth: 0,
              display: 'flex',
              flexDirection: 'column',
              gap: 4,
              background: COLORS.bgApp,
            }}
          >
            <div
              ref={trackInnerRef}
              style={{
                position: 'relative',
                width: Math.max(totalTrackW, 420),
                minWidth: '100%',
                display: 'flex',
                flexDirection: 'column',
                gap: 4,
                flexShrink: 0,
              }}
            >
              {/* Ruler Track */}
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
                  height: 18,
                  position: 'relative',
                  background: COLORS.bgPanel,
                  border: BORDER,
                  borderRadius: 5,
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
                        height: major ? 15 : 5,
                        background: major ? 'rgba(255,255,255,0.22)' : 'rgba(255,255,255,0.09)',
                        pointerEvents: 'none',
                      }}
                    >
                      {major && (
                        <span
                          className="vx-num"
                          style={{
                            position: 'absolute',
                            top: 1,
                            left: 3,
                            fontSize: 8.5,
                            color: COLORS.textTertiary,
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

              {/* Per-Frame Thumbnail Filmstrip */}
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
                  const barRatio = Math.max(0.08, Math.min(1, delta / maxDeltaInClip));
                  const thumbH = Math.max(24, Math.round((cellW - 6) * 0.86));
                  return (
                    <button
                      key={`${activeClip?.id ?? 'clip'}-${i}-${gIdx}`}
                      type="button"
                      onClick={() => onSeekFrame(i, true)}
                      title={`Frame ${i} (Global #${gIdx}) · Delta ${delta} px`}
                      style={{
                        width: cellW,
                        flexShrink: 0,
                        padding: 2,
                        background: isActive ? '#1e2736' : COLORS.bgCard,
                        border: `1px solid ${isActive ? COLORS.accent : 'rgba(255,255,255,0.07)'}`,
                        borderRadius: 6,
                        cursor: 'pointer',
                        display: 'flex',
                        flexDirection: 'column',
                        alignItems: 'center',
                        gap: 2,
                      }}
                    >
                      <div
                        style={{
                          width: cellW - 6,
                          height: thumbH,
                          background: '#111216',
                          borderRadius: 4,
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
                          <span className="vx-num" style={{ fontSize: 8.5, color: COLORS.textTertiary }}>
                            {i}
                          </span>
                        )}
                      </div>
                      <div
                        className="vx-num"
                        style={{
                          width: '100%',
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          fontSize: 8,
                          color: isActive ? '#82c4ff' : COLORS.textTertiary,
                          padding: '0 1px',
                        }}
                      >
                        <span>{String(i).padStart(2, '0')}</span>
                        <span style={{ opacity: 0.65 }}>#{gIdx}</span>
                      </div>
                      <div
                        style={{
                          width: '100%',
                          height: 2,
                          background: 'rgba(255,255,255,0.06)',
                          borderRadius: 999,
                          overflow: 'hidden',
                        }}
                      >
                        <div
                          style={{
                            width: `${Math.round(barRatio * 100)}%`,
                            height: '100%',
                            background: isActive ? COLORS.accent : 'rgba(255,255,255,0.28)',
                          }}
                        />
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Clip Track Bar */}
              <div
                style={{
                  height: 20,
                  borderRadius: 6,
                  background: COLORS.bgCard,
                  border: BORDER,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                  padding: '0 9px',
                  fontSize: 10,
                  color: COLORS.textSecondary,
                }}
              >
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7, minWidth: 0 }}>
                  <span className="vx-num" style={{ whiteSpace: 'nowrap' }}>
                    {tr('Track 01', '轨道 01')} · {activeClip?.id ?? '—'} · {frameCount}f · {(durationMs / 1000).toFixed(1)}s
                  </span>
                  {resolvedCardCodec === 'indexed-delta-256' && (
                    <span
                      className="vx-num"
                      title={tr(
                        `Indexed-Delta card codec (${resolvedPaletteColors ?? 256}-color palette)`,
                        `索引色增量编码（${resolvedPaletteColors ?? 256} 色自适应调色板）`
                      )}
                      style={{
                        fontSize: 9.5,
                        color: COLORS.textTertiary,
                        background: COLORS.bgTrough,
                        border: BORDER,
                        borderRadius: 4,
                        padding: '0 5px',
                        lineHeight: '14px',
                        whiteSpace: 'nowrap',
                        flexShrink: 0,
                      }}
                    >
                      {tr('Indexed-Delta', '索引增量')} · {resolvedPaletteColors ?? 256}c
                    </span>
                  )}
                </span>
                <span style={{ display: 'flex', gap: 8, fontSize: 10, whiteSpace: 'nowrap', flexShrink: 0 }}>
                  {subframeSmooth && <span style={{ color: '#82c4ff' }}>{tr('Sub-frame Blend', '帧间微插值')}</span>}
                  {clipMorph && <span style={{ color: COLORS.textSecondary }}>{tr('Cross-Clip Blend', '跨动作衔接')}</span>}
                  {deformAmount > 0.005 && (
                    <span className="vx-num" style={{ color: COLORS.amber }}>
                      {effectMode === 'implode' ? tr('Singularity', '归于一点') : tr('Shatter', '炸开')}{' '}
                      {Math.round(deformAmount * 100)}%
                    </span>
                  )}
                  {telemetry?.morphActive && (
                    <span className="vx-num" style={{ color: COLORS.accent }}>
                      {tr('Blend', '融合')} {(telemetry.frameBlend * 100).toFixed(0)}%
                    </span>
                  )}
                </span>
              </div>

              {/* Continuous Apple-Blue Playhead Line */}
              <div
                style={{
                  position: 'absolute',
                  top: 0,
                  bottom: 0,
                  left: playheadX,
                  width: 1.5,
                  background: COLORS.accent,
                  pointerEvents: 'none',
                  boxShadow: '0 0 8px rgba(10, 132, 255, 0.65)',
                }}
              >
                <div
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: -4,
                    width: 9,
                    height: 6,
                    borderRadius: '2px 2px 4px 4px',
                    background: COLORS.accent,
                  }}
                />
              </div>
            </div>
          </div>

          {/* Right Sidebar: Live Per-Frame Particle Data */}
          <div
            style={{
              borderLeft: BORDER,
              background: COLORS.bgPanel,
              padding: '7px 10px',
              display: 'flex',
              flexDirection: 'column',
              minHeight: 0,
              overflow: 'hidden',
            }}
          >
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                marginBottom: 5,
                flexShrink: 0,
              }}
            >
              <span style={{ fontSize: 11, fontWeight: 600, color: COLORS.textSecondary }}>
                {lang === 'zh' ? (
                  <>
                    第 <span className="vx-num">#{String(globalFrameIdx).padStart(3, '0')}</span> 帧粒子
                  </>
                ) : (
                  <>
                    Frame <span className="vx-num">#{String(globalFrameIdx).padStart(3, '0')}</span> Particles
                  </>
                )}
              </span>
              <span className="vx-num" style={{ fontSize: 10, color: COLORS.textTertiary }}>
                {particles ? `${particles.width}×${particles.height}` : '—'}
              </span>
            </div>

            {!particles ? (
              <div style={{ fontSize: 11, color: COLORS.textTertiary, paddingTop: 10 }}>
                {tr(
                  'Waiting for engine to read current frame RGBA8 particle buffer...',
                  '正在等待引擎读取当前帧像素粒子缓冲...'
                )}
              </div>
            ) : particleTab === 'summary' ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 5, minHeight: 0, overflowY: 'auto' }}>
                <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: 4 }}>
                  {[
                    [tr('Particles', '粒子数'), particles.activeCount.toLocaleString(), '#82c4ff'],
                    [tr('Coverage', '覆盖率'), `${particles.coveragePct.toFixed(0)}%`, COLORS.textPrimary],
                    [tr('Delta', '帧间变化'), `${particles.deltaFromPrev}`, COLORS.amber],
                    [
                      tr('Bounds', '包围盒'),
                      `${particles.bbox[2] - particles.bbox[0] + 1}×${particles.bbox[3] - particles.bbox[1] + 1}`,
                      COLORS.textSecondary,
                    ],
                  ].map(([label, val, color]) => (
                    <div
                      key={label}
                      style={{
                        background: COLORS.bgCard,
                        border: BORDER,
                        borderRadius: 6,
                        padding: '4px 6px',
                      }}
                    >
                      <div style={{ fontSize: 9, color: COLORS.textTertiary }}>{label}</div>
                      <div className="vx-num" style={{ fontSize: 11, color, fontWeight: 600, marginTop: 1 }}>
                        {val}
                      </div>
                    </div>
                  ))}
                </div>

                {/* Dominant Color Bar */}
                <div
                  style={{
                    height: 6,
                    borderRadius: 999,
                    overflow: 'hidden',
                    display: 'flex',
                    background: COLORS.bgTrough,
                    border: BORDER,
                    flexShrink: 0,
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

                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 4 }}>
                  {particles.dominantColors.slice(0, 6).map((c) => (
                    <div
                      key={c.hex}
                      className="vx-num"
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        fontSize: 9.5,
                        background: COLORS.bgTrough,
                        border: BORDER,
                        borderRadius: 5,
                        padding: '2px 5px',
                        color: COLORS.textSecondary,
                      }}
                    >
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                        <span
                          style={{
                            width: 7,
                            height: 7,
                            borderRadius: 2,
                            background: c.hex,
                            border: '1px solid rgba(255,255,255,0.2)',
                          }}
                        />
                        {c.hex.slice(0, 7)}
                      </span>
                      <span style={{ color: COLORS.textTertiary }}>{c.pct.toFixed(0)}%</span>
                    </div>
                  ))}
                </div>
              </div>
            ) : (
              <div
                style={{
                  flex: 1,
                  minHeight: 0,
                  overflowY: 'auto',
                  background: COLORS.bgTrough,
                  border: BORDER,
                  borderRadius: 7,
                  fontSize: 9.5,
                }}
              >
                <table className="vx-num" style={{ width: '100%', borderCollapse: 'collapse' }}>
                  <thead style={{ position: 'sticky', top: 0, background: COLORS.bgCard, color: COLORS.textTertiary }}>
                    <tr>
                      <th style={{ textAlign: 'left', padding: '3px 6px', fontWeight: 500 }}>#</th>
                      <th style={{ textAlign: 'left', padding: '3px 6px', fontWeight: 500 }}>X,Y</th>
                      <th style={{ textAlign: 'left', padding: '3px 6px', fontWeight: 500 }}>COLOR</th>
                      <th style={{ textAlign: 'right', padding: '3px 6px', fontWeight: 500 }}>RGBA</th>
                    </tr>
                  </thead>
                  <tbody>
                    {particles.sampleParticles.map((p) => (
                      <tr key={p.idx} style={{ borderTop: '1px solid rgba(255,255,255,0.05)' }}>
                        <td style={{ padding: '2px 6px', color: COLORS.textTertiary }}>{p.idx}</td>
                        <td style={{ padding: '2px 6px', color: COLORS.textSecondary }}>
                          {p.x},{p.y}
                        </td>
                        <td style={{ padding: '2px 6px', color: COLORS.textPrimary }}>
                          <span
                            style={{
                              display: 'inline-block',
                              width: 7,
                              height: 7,
                              borderRadius: 2,
                              background: p.hex,
                              marginRight: 4,
                              verticalAlign: 'middle',
                              border: '1px solid rgba(255,255,255,0.2)',
                            }}
                          />
                          {p.hex}
                        </td>
                        <td style={{ padding: '2px 6px', textAlign: 'right', color: COLORS.textTertiary }}>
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
