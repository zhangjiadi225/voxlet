import React from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletSpeechBubble,
  type VoxletStageHandle,
} from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { dusk } from '../../registries/featured/lake';
import type { FeaturedPresentation } from '../../registries/featured/presentation';
import {
  BORDER,
  COLORS,
  IconHand,
  IconMoon,
  IconOrbit,
  IconPlay,
  IconReset,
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
const STARS = new URL('../playground/stars.svg', import.meta.url).href;


export interface StageViewportProps {
  stageRef: React.RefObject<VoxletStageHandle | null>;
  selectedAsset: StudioAsset;
  presentation?: FeaturedPresentation;
  viewMode: ViewMode;
  previewMedia: string;
  waitingForStage: boolean;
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
  surfaceView: boolean;
  clips: ClipPickerItem[];
  clipPickerOpen: boolean;
  chaining: boolean;
  onEvents: (events: VoxletEngineEvent[]) => void;
  onSourceLoaded?: (bytes: Uint8Array) => void;
  performancePreview?: React.ReactNode;
  onFpsSample: (fps: number) => void;
  onError: (msg: string) => void;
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
  presentation,
  viewMode,
  previewMedia,
  waitingForStage,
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
  surfaceView,
  clips,
  clipPickerOpen,
  chaining,
  onEvents,
  onSourceLoaded,
  performancePreview,
  onFpsSample,
  onError,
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
  const picking = viewMode === 'live' && !clipPickerOpen && !chaining && !calibrationView &&
    !showCalibrationOverlay && !performancePreview ? layerPick : undefined;
  React.useEffect(() => {
    pickGestureRef.current = null;
  }, [picking?.meta]);
  const renderSize = calibrationView?.camera.size ?? layerPreview?.size;
  const cub = !!presentation?.lake;
  const frame = renderSize ?? selectedAsset.frame ?? (presentation && !cub ? [16, 9] : undefined);
  // Keep drawings and wide compositions above the toolbar without changing
  // the pixel dimensions used by calibration or PNG exports.
  const reserveToolbar = layerPreview || (!calibrationView && frame);
  const availableHeight = reserveToolbar ? 'calc(100cqh - 72px)' : '100cqh';
  const { tr } = useI18n();
  if (selectedAsset.category === 'video-particle') {
    return <VideoCompareStage asset={selectedAsset} />;
  }
  const showDragToggle =
    surfaceView || selectedAsset.category === '3d-voxel' ||
    selectedAsset.hasParallax ||
    selectedAsset.defaultDragMode === 'orbit';
  const showTourToggle = surfaceView || selectedAsset.category === '3d-voxel' || tourPlaying;
  const isLightStage =
    !presentation && !transparentBg && nightBlend < 0.5 && selectedAsset.defaultPreset !== 'surface_overview';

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
            : { background: presentation?.background ?? (nightBlend >= 0.5 ? NIGHT_STAGE_BG : DAY_STAGE_BG) }),
        }}
      >
        {!transparentBg && cub && <div aria-hidden="true" style={{
          position: 'absolute', inset: 0, pointerEvents: 'none', opacity: 1 - nightBlend,
          background: dusk,
        }} />}
        {!transparentBg && presentation?.stars && <div aria-hidden="true" style={{
          position: 'absolute', inset: 0, pointerEvents: 'none', backgroundImage: `url("${STARS}")`,
          maskImage: 'linear-gradient(#0004, black 32%, #000a 68%, transparent)',
        }} />}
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
              imageRendering: layerPreview || presentation ? 'auto' : undefined,
            } : undefined}
            interactive={!calibrationView?.locked}
            bundleUrl={selectedAsset.bundleUrl}
            bundleBytes={selectedAsset.bundleBytes ?? null}
            pixelUpscale={pixelUpscale}
            rawSurfelColor={Boolean(calibrationView || presentation?.raw)}
            surfelSampling={calibrationView?.camera ?? presentation?.sampling}
            transparent={transparentBg || !!presentation}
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
              imageRendering: selectedAsset.hasLiveLayers || (presentation && !cub) ? 'auto' : 'pixelated',
            }}
          />
        )}

        {viewMode === 'live' && waitingForStage && (
          <div role="status" style={{
            position: 'absolute', inset: reserveToolbar ? '8px 0 64px' : '8%', pointerEvents: 'none',
            display: 'grid', placeItems: 'center',
          }}>
            <img src={previewMedia} alt="" style={{
              position: 'absolute', width: '100%', height: '100%', objectFit: 'contain',
            }} />
            <span className="vx-glass-dock" style={{ position: 'absolute', bottom: 10, fontSize: 11, padding: '5px 10px', borderRadius: 10 }}>
              {tr('Loading live scene…', '正在载入实时舞台…')}
            </span>
          </div>
        )}
        {performancePreview}

        {viewMode !== 'live' && fallbackReason && (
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
