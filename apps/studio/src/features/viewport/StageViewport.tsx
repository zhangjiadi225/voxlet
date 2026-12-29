import React from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletPlaybackTelemetry,
  type VoxletSpeechBubble,
  type VoxletStageHandle,
} from '@voxlet/web';
import type { LiveShowcase, ShowcaseId, StudioAsset } from '../../registries';
import {
  BORDER,
  COLORS,
  IconBurst,
  IconConverge,
  IconHand,
  IconMoon,
  IconOrbit,
  IconPlay,
  IconReset,
  IconShuffle,
  IconStop,
  IconSun,
  SANS,
  useI18n,
} from '../../shared';
import type { ViewMode } from '../header';
import { VideoCompareStage } from '../videoCompare';
import { ClipPickerPopover, type ClipPickerItem } from './ClipPickerPopover';
import { loadStudioWasm } from '../../shared/studioWasm';
import type { LayerPreview } from './LayerPanel';
import { beginLayerPickGesture, finishLayerPick, withinClick, type LayerPickBinding, type LayerPickGesture } from './layerPick';
import { CalibrationOverlay, type CalibrationViewEntry } from './calibration';

const TRANSPARENT_CHECKERBOARD: React.CSSProperties = {
  backgroundImage:
    'linear-gradient(45deg, #1b1d22 25%, transparent 25%), linear-gradient(-45deg, #1b1d22 25%, transparent 25%), linear-gradient(45deg, transparent 75%, #1b1d22 75%), linear-gradient(-45deg, transparent 75%, #1b1d22 75%)',
  backgroundSize: '18px 18px',
  backgroundPosition: '0 0, 0 9px, 9px -9px, -9px 0px',
  backgroundColor: '#121317',
};

const DAY_STAGE_BG = 'radial-gradient(circle at 50% 42%, #f4f6fa 0%, #e7ebf2 100%)';
const NIGHT_STAGE_BG = 'radial-gradient(circle at 50% 42%, #171a22 0%, #0d0f14 100%)';

const MORPH_STYLE_NAMES_EN = ['Flow', 'Vortex', 'Reform'] as const;
const MORPH_STYLE_NAMES_ZH = ['流散', '旋涡', '重构'] as const;

export interface StageViewportProps {
  stageRef: React.RefObject<VoxletStageHandle | null>;
  selectedAsset: StudioAsset;
  viewMode: ViewMode;
  previewMedia: string;
  nightBlend: number;
  transparentBg: boolean;
  activeBubble: VoxletSpeechBubble | null;
  paused: boolean;
  pixelUpscale: number;
  morphOnSwitch: boolean;
  morphDurationMs: number;
  morphStyle: number;
  dragMode: 'pan' | 'orbit';
  tourPlaying: boolean;
  statusText: string;
  fallbackReason: string | null;
  activeClipId: string;
  telemetry: VoxletPlaybackTelemetry | null;
  surfaceView: boolean;
  clips: ClipPickerItem[];
  clipPickerOpen: boolean;
  activeShowcase: LiveShowcase | null;
  showcaseCaption: string;
  onRunShowcase: (id: ShowcaseId) => void;
  onStopShowcase: () => void;
  onEvents: (events: VoxletEngineEvent[]) => void;
  onSourceLoaded?: (bytes: Uint8Array) => void;
  performancePreview?: React.ReactNode;
  onFpsSample: (fps: number) => void;
  onError: (msg: string) => void;
  onToggleMorphOnSwitch: () => void;
  onCycleMorphStyle: () => void;
  onMorphNext: () => void;
  onTriggerShatter: () => void;
  onTriggerImplode: () => void;
  onToggleDragMode: () => void;
  onToggleTour: () => void;
  onToggleDayNight: () => void;
  onResetCam: () => void;
  onToggleClipPicker: () => void;
  onCloseClipPicker: () => void;
  onSelectClip: (clipId: string) => void;
  onLookAt?: (x: number, y: number) => void;
  calibrationView?: CalibrationViewEntry | null;
  layerPreview?: LayerPreview;
  layerPick?: LayerPickBinding;
  showCalibrationOverlay?: boolean;
  onMoveCalibrationAnchor?: (anchorId: string, canvasPx: { x: number; y: number }) => void;
}

export const StageViewport: React.FC<StageViewportProps> = ({
  stageRef,
  selectedAsset,
  viewMode,
  previewMedia,
  nightBlend,
  transparentBg,
  activeBubble,
  paused,
  pixelUpscale,
  morphOnSwitch,
  morphDurationMs,
  morphStyle,
  dragMode,
  tourPlaying,
  fallbackReason,
  activeClipId,
  telemetry,
  surfaceView,
  clips,
  clipPickerOpen,
  activeShowcase,
  showcaseCaption,
  onEvents,
  onSourceLoaded,
  performancePreview,
  onFpsSample,
  onError,
  onToggleMorphOnSwitch,
  onCycleMorphStyle,
  onMorphNext,
  onTriggerShatter,
  onTriggerImplode,
  onToggleDragMode,
  onToggleTour,
  onToggleDayNight,
  onResetCam,
  onToggleClipPicker,
  onCloseClipPicker,
  onSelectClip,
  onLookAt,
  calibrationView = null,
  layerPreview,
  layerPick,
  showCalibrationOverlay,
  onMoveCalibrationAnchor,
}) => {
  const stageContainerRef = React.useRef<HTMLDivElement | null>(null);
  const pickGestureRef = React.useRef<LayerPickGesture | null>(null);
  const picking = viewMode === 'live' && !clipPickerOpen && !activeShowcase && !calibrationView &&
    !showCalibrationOverlay && !performancePreview ? layerPick : undefined;
  React.useEffect(() => {
    pickGestureRef.current = null;
  }, [picking?.meta]);
  const renderSize = calibrationView?.camera.size ?? layerPreview?.size;
  const frame = renderSize ?? selectedAsset.frame;
  // Keep drawings and wide compositions above the toolbar without changing
  // the pixel dimensions used by calibration or PNG exports.
  const reserveToolbar = layerPreview || (!calibrationView && selectedAsset.frame);
  const availableHeight = reserveToolbar ? 'calc(100cqh - 72px)' : '100cqh';
  const { lang, tr } = useI18n();
  if (selectedAsset.category === 'video-particle') {
    return <VideoCompareStage asset={selectedAsset} />;
  }
  const showDragToggle =
    surfaceView || selectedAsset.category === '3d-voxel' ||
    selectedAsset.hasParallax ||
    selectedAsset.defaultDragMode === 'orbit';
  const showTourToggle = surfaceView || selectedAsset.category === '3d-voxel' || tourPlaying;
  const morphNames = lang === 'zh' ? MORPH_STYLE_NAMES_ZH : MORPH_STYLE_NAMES_EN;
  const morphStyleLabel = morphNames[morphStyle % morphNames.length] ?? morphNames[0];
  const isLightStage =
    !transparentBg && nightBlend < 0.5 && selectedAsset.defaultPreset !== 'surface_overview';

  const dockDivider = (
    <span
      aria-hidden="true"
      style={{
        width: 1,
        height: 16,
        background: 'rgba(255, 255, 255, 0.12)',
        margin: '0 2px',
        flexShrink: 0,
      }}
    />
  );

  return (
    <main
      style={{
        display: 'flex',
        flexDirection: 'column',
        overflow: 'hidden',
        minWidth: 0,
        minHeight: 0,
        borderRight: BORDER,
        fontFamily: SANS,
      }}
    >
      <div
        ref={stageContainerRef}
        onPointerDown={e => {
          pickGestureRef.current = picking && e.target === stageRef.current?.getCanvasElement()
            ? beginLayerPickGesture(e, picking.meta) : null;
        }}
        onPointerMoveCapture={e => {
          const start = pickGestureRef.current;
          if (!start || e.pointerId !== start.pointerId) return;
          if (e.buttons === 1 && withinClick(start, e)) e.stopPropagation();
          else pickGestureRef.current = null;
        }}
        onPointerMove={(e) => {
          if (!onLookAt || e.buttons !== 0) return;
          const rect = e.currentTarget.getBoundingClientRect();
          if (rect.width <= 0 || rect.height <= 0) return;
          const nx = ((e.clientX - rect.left) / rect.width) * 2 - 1;
          const ny = -(((e.clientY - rect.top) / rect.height) * 2 - 1);
          onLookAt(
            Math.max(-1, Math.min(1, nx * 0.65)),
            Math.max(-1, Math.min(1, ny * 0.65))
          );
        }}
        onPointerUp={e => {
          const start = pickGestureRef.current;
          if (!start || start.pointerId !== e.pointerId) return;
          pickGestureRef.current = null;
          const stage = stageRef.current;
          const canvas = stage?.getCanvasElement();
          if (stage && canvas && picking && e.target === canvas && canvas.width && canvas.height) {
            finishLayerPick(start, e, canvas.getBoundingClientRect(), stage, picking);
          }
        }}
        onPointerCancel={() => { pickGestureRef.current = null; }}
        onLostPointerCapture={() => { pickGestureRef.current = null; }}
        onWheel={() => { pickGestureRef.current = null; }}
        onPointerLeave={() => {
          onLookAt?.(0, 0);
        }}
        style={{
          position: 'relative',
          containerType: frame ? 'size' : undefined,
          flex: 1,
          overflow: 'hidden',
          minWidth: 0,
          minHeight: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          ...(transparentBg
            ? TRANSPARENT_CHECKERBOARD
            : { background: nightBlend >= 0.5 ? NIGHT_STAGE_BG : DAY_STAGE_BG }),
        }}
      >
        {viewMode === 'live' ? (
          <VoxletStage
            ref={stageRef}
            wasmModuleLoader={loadStudioWasm}
            renderSize={renderSize}
            style={frame ? {
              width: `min(100cqw, ${availableHeight} * ${frame[0] / frame[1]})`,
              height: `min(${availableHeight}, ${100 * frame[1] / frame[0]}cqw)`, flexShrink: 0,
              marginBottom: reserveToolbar ? 56 : undefined,
              maxWidth: layerPreview && frame[0] / layerPreview.density,
              maxHeight: layerPreview && frame[1] / layerPreview.density,
              imageRendering: layerPreview ? 'auto' : undefined,
            } : undefined}
            interactive={!calibrationView?.locked}
            bundleUrl={selectedAsset.bundleUrl}
            bundleBytes={selectedAsset.bundleBytes ?? null}
            pixelUpscale={pixelUpscale}
            rawSurfelColor={Boolean(calibrationView)}
            surfelSampling={calibrationView?.camera}
            transparent={transparentBg}
            morphOnSwitch={!calibrationView && morphOnSwitch}
            morphDurationMs={morphDurationMs}
            morphStyle={morphStyle}
            defaultDragMode={dragMode}
            paused={paused}
            onEvents={onEvents}
            onSourceLoaded={onSourceLoaded}
            onFpsSample={onFpsSample}
            onError={onError}
          />
        ) : (
          <img
            src={previewMedia}
            alt={selectedAsset.label}
            style={{
              maxHeight: '86%',
              maxWidth: '86%',
              objectFit: 'contain',
              borderRadius: 6,
              imageRendering: selectedAsset.hasLiveLayers ? 'auto' : 'pixelated',
            }}
          />
        )}

        {performancePreview}

        {/* Top-Left unobtrusive floating caption pill ONLY while a Showcase Demo is active */}
        {activeShowcase !== null && showcaseCaption && (
          <div
            className="vx-glass-dock"
            style={{
              position: 'absolute',
              top: 12,
              left: 14,
              zIndex: 12,
              display: 'inline-flex',
              alignItems: 'center',
              gap: 7,
              padding: '5px 11px',
              borderRadius: 999,
              maxWidth: 'calc(100% - 28px)',
              pointerEvents: 'none',
            }}
          >
            <span
              aria-hidden="true"
              style={{
                width: 6,
                height: 6,
                borderRadius: '50%',
                background: COLORS.accent,
                boxShadow: '0 0 8px rgba(10, 132, 255, 0.85)',
                flexShrink: 0,
              }}
            />
            <span
              style={{
                fontSize: 11,
                fontWeight: 500,
                color: COLORS.textPrimary,
                whiteSpace: 'nowrap',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
              }}
            >
              {showcaseCaption}
            </span>
          </div>
        )}

        {surfaceView && viewMode === 'live' && !activeShowcase && telemetry?.sampledTimeMs !== undefined && (
          <div
            className="vx-glass-dock vx-num"
            style={{ position: 'absolute', top: 12, left: 14, padding: '4px 10px', fontSize: 11,
              color: COLORS.textPrimary, pointerEvents: 'none', maxWidth: 'calc(100% - 28px)', overflow: 'hidden' }}
          >
            {telemetry.actorId} · {telemetry.resolvedClipId ?? '—'} · {Math.round(telemetry.sampledTimeMs)} ms
          </div>
        )}

        {/* Quiet fallback badge only when preview fallback is active and no showcase pill */}
        {activeShowcase === null && viewMode !== 'live' && fallbackReason && (
          <div
            className="vx-glass-dock"
            style={{
              position: 'absolute',
              top: 12,
              left: 14,
              zIndex: 12,
              display: 'inline-flex',
              alignItems: 'center',
              gap: 6,
              padding: '4px 10px',
              borderRadius: 999,
              pointerEvents: 'none',
            }}
          >
            <span
              aria-hidden="true"
              style={{
                width: 6,
                height: 6,
                borderRadius: '50%',
                background: COLORS.amber,
                flexShrink: 0,
              }}
            />
            <span style={{ fontSize: 10.5, color: COLORS.textSecondary }}>{fallbackReason}</span>
          </div>
        )}

        {/* Fallback DOM speech bubble when in non-live Preview mode */}
        {viewMode !== 'live' && activeBubble && (
          <div
            className="vx-glass-dock"
            style={{
              position: 'absolute',
              top: '18%',
              left: '50%',
              transform: 'translateX(-50%)',
              maxWidth: '62%',
              padding: '8px 14px',
              color: COLORS.textPrimary,
              borderRadius: 10,
              fontSize: 12,
              fontWeight: 500,
              lineHeight: 1.4,
              pointerEvents: 'none',
              zIndex: 12,
              textAlign: 'center',
            }}
          >
            <span>{activeBubble.text}</span>
          </div>
        )}

        {/* Quick Clip Picker Popover (opened via hotkey C) */}
        <CalibrationOverlay
          containerRef={stageContainerRef}
          view={viewMode === 'live' && showCalibrationOverlay ? calibrationView : null}
          canvasPixelWidth={calibrationView?.camera.size[0] ?? 640}
          canvasPixelHeight={calibrationView?.camera.size[1] ?? 640}
          onMoveAnchor={onMoveCalibrationAnchor}
        />

        <ClipPickerPopover
          clips={clips}
          activeClipId={activeClipId}
          open={clipPickerOpen}
          onToggle={onToggleClipPicker}
          onClose={onCloseClipPicker}
          onSelectClip={onSelectClip}
        />

        {/* ONE Sleek Centered Apple Floating Glass Dock */}
        <div
          role="toolbar"
          aria-label={tr('Stage quick controls', '舞台快捷控制')}
          className="vx-glass-dock"
          style={{
            position: 'absolute',
            bottom: 22,
            left: '50%',
            transform: 'translateX(-50%)',
            zIndex: 15,
            display: 'flex',
            alignItems: 'center',
            gap: 2,
            padding: '4px 6px',
            maxWidth: 'calc(100% - 24px)',
            overflowX: 'auto',
          }}
        >
          <button
            type="button"
            className="vx-dock-btn"
            onClick={onTriggerShatter}
            title={tr('Particle shatter · Universal VFX across all assets', '粒子炸开 · 全素材通用粒子特效')}
          >
            <IconBurst size={13} color={COLORS.amber} />
            <span>{tr('Shatter', '炸开')}</span>
          </button>

          <button
            type="button"
            className="vx-dock-btn"
            onClick={onTriggerImplode}
            title={tr('Singularity implode · Universal particle convergence VFX', '归于一点 · 全素材通用粒子聚拢特效')}
          >
            <IconConverge size={13} color={COLORS.ice} />
            <span>{tr('Singularity', '归于一点')}</span>
          </button>

          {dockDivider}

          <button
            type="button"
            className="vx-dock-btn"
            data-active={morphOnSwitch ? 'true' : 'false'}
            onClick={onToggleMorphOnSwitch}
            title={tr('Enable Oklab particle morph when switching assets', '切换素材时启用 Oklab 粒子平滑变形')}
          >
            <IconShuffle size={13} />
            <span>{tr('Morph', '变形')}</span>
          </button>

          <button
            type="button"
            className="vx-dock-btn"
            onClick={onCycleMorphStyle}
            title={tr('Cycle morph style: Flow / Vortex / Reform', '切换变形模式：流散 / 旋涡 / 重构')}
            style={{
              opacity: morphOnSwitch ? 1 : 0.48,
              minWidth: 50,
              justifyContent: 'center',
            }}
          >
            <span>{morphStyleLabel}</span>
          </button>

          <button
            type="button"
            className="vx-dock-btn"
            onClick={onMorphNext}
            title={tr('Morph to next asset', '变形切换到下一个素材')}
          >
            <span>{tr('Next', '下一个')}</span>
          </button>

          {dockDivider}

          {showDragToggle && (
            <button
              type="button"
              className="vx-dock-btn"
              data-active={dragMode === 'orbit' ? 'true' : 'false'}
              disabled={calibrationView?.locked}
              onClick={onToggleDragMode}
              title={
                dragMode === 'orbit'
                  ? tr('Drag mode: Orbit', '拖拽模式：环绕旋转')
                  : tr('Drag mode: Pan', '拖拽模式：平移画布')
              }
            >
              {dragMode === 'orbit' ? <IconOrbit size={13} /> : <IconHand size={13} />}
              <span>{dragMode === 'orbit' ? tr('Orbit', '旋转') : tr('Pan', '平移')}</span>
            </button>
          )}

          {showTourToggle && (
            <button
              type="button"
              className="vx-dock-btn"
              data-active={tourPlaying ? 'true' : 'false'}
              disabled={calibrationView?.locked}
              onClick={onToggleTour}
              title={tr('Toggle automatic orbit tour', '开启/停止自动镜头巡航')}
            >
              {tourPlaying ? <IconStop size={12} color={COLORS.amber} /> : <IconPlay size={12} />}
              <span>{tr('Tour', '巡航')}</span>
            </button>
          )}

          <button
            type="button"
            className="vx-dock-btn"
            disabled={calibrationView?.locked}
            onClick={onToggleDayNight}
            title={
              nightBlend >= 0.5
                ? tr('Switch to daylight gallery lighting', '切换至日间展厅光影')
                : tr('Switch to night emissive stage', '切换至夜间自发光舞台')
            }
          >
            {nightBlend >= 0.5 ? <IconSun size={13} color={COLORS.amber} /> : <IconMoon size={13} />}
            <span>{nightBlend >= 0.5 ? tr('Day', '日间') : tr('Night', '夜间')}</span>
          </button>

          <button
            type="button"
            className="vx-dock-btn"
            disabled={calibrationView?.locked}
            onClick={onResetCam}
            title={tr('Reset camera (R)', '重置镜头 (R)')}
          >
            <IconReset size={13} />
            <span>{tr('Reset', '重置')}</span>
          </button>
        </div>

        {/* Quiet unobtrusive bottom-left license/asset caption */}
        <div
          title={selectedAsset.notice}
          style={{
            position: 'absolute',
            bottom: 4,
            left: 12,
            maxWidth: 'calc(100% - 24px)',
            fontSize: 9.5,
            lineHeight: 1.3,
            color: isLightStage ? 'rgba(20, 22, 28, 0.55)' : 'rgba(245, 245, 247, 0.55)',
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            pointerEvents: 'none',
            zIndex: 6,
          }}
        >
          {selectedAsset.notice}
        </div>
      </div>
    </main>
  );
};
