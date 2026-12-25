import React from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletFrameParticles,
  type VoxletPlaybackTelemetry,
  type VoxletSpeechBubble,
  type VoxletStageHandle,
  type WasmVoxletModule,
} from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { assetUrl, BORDER, MONO } from '../../shared';
import { ShowcaseBar, type ShowcaseId, type ViewMode } from '../header';
import { ClipPickerPopover, type ClipPickerItem } from './ClipPickerPopover';

const TRANSPARENT_CHECKERBOARD: React.CSSProperties = {
  backgroundImage:
    'linear-gradient(45deg, #161d29 25%, transparent 25%), linear-gradient(-45deg, #161d29 25%, transparent 25%), linear-gradient(45deg, transparent 75%, #161d29 75%), linear-gradient(-45deg, transparent 75%, #161d29 75%)',
  backgroundSize: '20px 20px',
  backgroundPosition: '0 0, 0 10px, 10px -10px, -10px 0px',
  backgroundColor: '#0b0e14',
};

const MORPH_STYLE_NAMES = ['Flow', 'Vortex', 'Reform'] as const;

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
  frameParticles: VoxletFrameParticles | null;
  clips: ClipPickerItem[];
  clipPickerOpen: boolean;
  activeShowcase: Exclude<ShowcaseId, 'density'> | null;
  showcaseCaption: string;
  onRunShowcase: (id: ShowcaseId) => void;
  onStopShowcase: () => void;
  onEvents: (events: VoxletEngineEvent[]) => void;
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
  statusText,
  fallbackReason,
  activeClipId,
  telemetry,
  frameParticles,
  clips,
  clipPickerOpen,
  activeShowcase,
  showcaseCaption,
  onRunShowcase,
  onStopShowcase,
  onEvents,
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
}) => {
  const showOrbitControls =
    selectedAsset.category === '3d-voxel' ||
    selectedAsset.defaultDragMode === 'orbit' ||
    tourPlaying;
  const morphStyleLabel = MORPH_STYLE_NAMES[morphStyle % MORPH_STYLE_NAMES.length] ?? 'Flow';

  return (
    <main
      style={{
        display: 'flex',
        flexDirection: 'column',
        overflow: 'hidden',
        minWidth: 0,
        minHeight: 0,
        borderRight: BORDER,
      }}
    >
      <ShowcaseBar
        activeShowcase={activeShowcase}
        caption={showcaseCaption}
        onRunShowcase={onRunShowcase}
        onStopShowcase={onStopShowcase}
      />

      <div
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
        onPointerLeave={() => {
          onLookAt?.(0, 0);
        }}
        style={{
          position: 'relative',
          flex: 1,
          overflow: 'hidden',
          minWidth: 0,
          minHeight: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          ...(transparentBg
            ? TRANSPARENT_CHECKERBOARD
            : { background: nightBlend >= 0.5 ? '#0e1422' : '#e6eef7' }),
        }}
      >
        {viewMode === 'live' ? (
          <VoxletStage
            ref={stageRef}
            wasmModuleLoader={async () => {
              const resp = await fetch(assetUrl('voxlet-wasm/voxlet_ffi.js'));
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
            wasmBinaryUrl={assetUrl('voxlet-wasm/voxlet_ffi_bg.wasm')}
            bundleUrl={selectedAsset.bundleUrl}
            bundleBytes={selectedAsset.bundleBytes ?? null}
            pixelUpscale={pixelUpscale}
            transparent={transparentBg}
            morphOnSwitch={morphOnSwitch}
            morphDurationMs={morphDurationMs}
            morphStyle={morphStyle}
            defaultDragMode={dragMode}
            paused={paused}
            onEvents={onEvents}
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
              borderRadius: 4,
              imageRendering: 'pixelated',
            }}
          />
        )}

        {/* Top-Right Compact Stage Controls (upper-center left unobstructed for GPU speech bubbles) */}
        <div
          style={{
            position: 'absolute',
            top: 8,
            right: 10,
            display: 'flex',
            alignItems: 'center',
            gap: 4,
            flexWrap: 'wrap',
            justifyContent: 'flex-end',
            zIndex: 10,
          }}
        >
          <button
            type="button"
            onClick={onTriggerShatter}
            title="粒子炸开 — 任意 2D / 2.5D / 3D 素材通用的基础粒子炸开动画"
            style={{
              background: 'rgba(42, 24, 14, 0.90)',
              color: '#fdba74',
              border: '1px solid rgba(251, 146, 60, 0.65)',
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              fontWeight: 600,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            💥 炸开
          </button>
          <button
            type="button"
            onClick={onTriggerImplode}
            title="归于一点 — 任意 2D / 2.5D / 3D 素材通用的奇点粒子聚合动画"
            style={{
              background: 'rgba(15, 34, 58, 0.90)',
              color: '#93c5fd',
              border: '1px solid rgba(96, 165, 250, 0.65)',
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              fontWeight: 600,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            🌀 归一点
          </button>
          <span
            aria-hidden="true"
            style={{
              width: 1,
              height: 14,
              background: 'rgba(148, 163, 184, 0.25)',
              margin: '0 1px',
            }}
          />
          <button
            type="button"
            onClick={onToggleMorphOnSwitch}
            title="Toggle Oklab particle morphing when switching assets"
            style={{
              background: morphOnSwitch ? 'rgba(14, 52, 82, 0.90)' : 'rgba(11, 14, 20, 0.82)',
              color: morphOnSwitch ? '#7dd3fc' : '#94a3b8',
              border: `1px solid ${morphOnSwitch ? '#38bdf8' : '#232d3f'}`,
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              fontWeight: morphOnSwitch ? 600 : 500,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            Morph: {morphOnSwitch ? 'ON' : 'OFF'}
          </button>
          <button
            type="button"
            onClick={onCycleMorphStyle}
            title="Cycle particle morph style: Flow → Vortex → Reform"
            style={{
              background: 'rgba(11, 14, 20, 0.82)',
              color: morphOnSwitch ? '#e0f2fe' : '#64748b',
              border: `1px solid ${morphOnSwitch ? '#2e4b6e' : '#232d3f'}`,
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              cursor: 'pointer',
              opacity: morphOnSwitch ? 1 : 0.6,
              whiteSpace: 'nowrap',
            }}
          >
            {morphStyleLabel}
          </button>
          <button
            type="button"
            onClick={onMorphNext}
            title="One-click cross-form particle morph into next showcase asset"
            style={{
              background: 'rgba(16, 46, 74, 0.92)',
              color: '#bae6fd',
              border: '1px solid #38bdf8',
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              fontWeight: 600,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            ⚡ Morph Next
          </button>

          {showOrbitControls && (
            <>
              <button
                type="button"
                onClick={onToggleDragMode}
                style={{
                  background:
                    dragMode === 'orbit' ? 'rgba(22, 48, 76, 0.90)' : 'rgba(11, 14, 20, 0.82)',
                  color: dragMode === 'orbit' ? '#7dd3fc' : '#cbd5e1',
                  border: `1px solid ${dragMode === 'orbit' ? '#38bdf8' : '#232d3f'}`,
                  borderRadius: 3,
                  padding: '3px 6px',
                  fontSize: 9.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                  whiteSpace: 'nowrap',
                }}
              >
                {dragMode === 'orbit' ? 'Orbit' : 'Pan'}
              </button>
              <button
                type="button"
                onClick={onToggleTour}
                style={{
                  background: tourPlaying ? 'rgba(22, 48, 76, 0.90)' : 'rgba(11, 14, 20, 0.82)',
                  color: tourPlaying ? '#fbbf24' : '#cbd5e1',
                  border: `1px solid ${tourPlaying ? '#f59e0b' : '#232d3f'}`,
                  borderRadius: 3,
                  padding: '3px 6px',
                  fontSize: 9.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                  whiteSpace: 'nowrap',
                }}
              >
                {tourPlaying ? '■ Tour' : '▶ Tour'}
              </button>
            </>
          )}

          <button
            type="button"
            onClick={onToggleDayNight}
            style={{
              background: 'rgba(11, 14, 20, 0.82)',
              color: '#cbd5e1',
              border: BORDER,
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            {nightBlend >= 0.5 ? 'Day' : 'Night'}
          </button>
          <button
            type="button"
            onClick={onResetCam}
            style={{
              background: 'rgba(11, 14, 20, 0.82)',
              color: '#cbd5e1',
              border: BORDER,
              borderRadius: 3,
              padding: '3px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
            }}
          >
            Reset Cam
          </button>
        </div>

        {viewMode !== 'live' && activeBubble && (
          <div
            style={{
              position: 'absolute',
              top: '18%',
              left: '50%',
              transform: 'translateX(-50%)',
              maxWidth: '62%',
              padding: '7px 12px',
              background: '#111620',
              color: '#e2e8f0',
              border: '2px solid #38bdf8',
              boxShadow: '0 4px 0 #0b0e14, 0 0 0 2px #0b0e14',
              borderRadius: 2,
              fontFamily: MONO,
              fontSize: 12,
              lineHeight: 1.35,
              pointerEvents: 'none',
              zIndex: 12,
              textAlign: 'center',
            }}
          >
            {activeBubble.emoji ? <span style={{ marginRight: 6 }}>{activeBubble.emoji}</span> : null}
            <span>{activeBubble.text}</span>
            <div
              style={{
                position: 'absolute',
                left: '50%',
                bottom: -7,
                transform: 'translateX(-50%) rotate(45deg)',
                width: 10,
                height: 10,
                background: '#111620',
                borderRight: '2px solid #38bdf8',
                borderBottom: '2px solid #38bdf8',
              }}
            />
          </div>
        )}

        {/* Bottom-Left Compact HUD + Notice (keeps upper-center 100% clear for GPU speech bubbles & emotions) */}
        <div
          style={{
            position: 'absolute',
            bottom: 8,
            left: 10,
            maxWidth: 'calc(100% - 215px)',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'flex-start',
            gap: 4,
            pointerEvents: 'none',
            zIndex: 8,
          }}
        >
          <div
            style={{
              fontFamily: MONO,
              fontSize: 9.5,
              lineHeight: 1.35,
              padding: '3px 8px',
              borderRadius: 3,
              background: 'rgba(11, 14, 20, 0.78)',
              border: '1px solid rgba(56, 189, 248, 0.25)',
              color: '#cbd5e1',
              backdropFilter: 'blur(4px)',
              maxWidth: '100%',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            <span style={{ color: viewMode === 'live' ? '#22c55e' : '#f59e0b' }}>●</span>{' '}
            {viewMode === 'live' ? 'WEBGPU LIVE' : 'METAL REF'}
            <span style={{ color: '#64748b' }}> · </span>
            <span style={{ color: '#94a3b8' }}>
              {fallbackReason ?? statusText} · clip={activeClipId} · F
              {String(telemetry?.localFrameIdx ?? 0).padStart(2, '0')}
              {frameParticles ? ` · ${frameParticles.activeCount.toLocaleString()} px` : ''}
            </span>
          </div>
          <div
            style={{
              fontFamily: MONO,
              fontSize: 9,
              padding: '2px 6px',
              borderRadius: 3,
              background: 'rgba(11, 14, 20, 0.72)',
              color: '#94a3b8',
              maxWidth: '100%',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {selectedAsset.notice}
          </div>
        </div>

        <ClipPickerPopover
          clips={clips}
          activeClipId={activeClipId}
          open={clipPickerOpen}
          onToggle={onToggleClipPicker}
          onClose={onCloseClipPicker}
          onSelectClip={onSelectClip}
        />
      </div>
    </main>
  );
};
