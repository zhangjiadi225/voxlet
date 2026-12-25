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
import type { ViewMode } from '../header';
import { ClipPickerPopover, type ClipPickerItem } from './ClipPickerPopover';

const TRANSPARENT_CHECKERBOARD: React.CSSProperties = {
  backgroundImage:
    'linear-gradient(45deg, #161d29 25%, transparent 25%), linear-gradient(-45deg, #161d29 25%, transparent 25%), linear-gradient(45deg, transparent 75%, #161d29 75%), linear-gradient(-45deg, transparent 75%, #161d29 75%)',
  backgroundSize: '20px 20px',
  backgroundPosition: '0 0, 0 10px, 10px -10px, -10px 0px',
  backgroundColor: '#0b0e14',
};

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
  onEvents: (events: VoxletEngineEvent[]) => void;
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
  onEvents,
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
}) => (
  <main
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
      overflow: 'hidden',
      minWidth: 0,
      minHeight: 0,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      ...(transparentBg
        ? TRANSPARENT_CHECKERBOARD
        : { background: nightBlend >= 0.5 ? '#0e1422' : '#e6eef7' }),
      borderRight: BORDER,
    }}
  >
    {viewMode === 'live' ? (
      <VoxletStage
        ref={stageRef}
        wasmModuleLoader={async () => {
          const resp = await fetch(assetUrl('voxlet-wasm/voxlet_ffi.js'));
          if (!resp.ok) throw new Error(`HTTP ${resp.status} loading voxlet_ffi.js`);
          const code = await resp.text();
          const blobUrl = URL.createObjectURL(new Blob([code], { type: 'application/javascript' }));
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
        {frameParticles ? ` · ${frameParticles.activeCount.toLocaleString()} px` : ''}
      </div>
    </div>

    <div style={{ position: 'absolute', top: 10, right: 10, display: 'flex', gap: 5 }}>
      {selectedAsset.category === '3d-voxel' && (
        <>
          <button
            onClick={onToggleDragMode}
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
            onClick={onToggleTour}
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
        onClick={onToggleDayNight}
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
        onClick={onResetCam}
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

    <ClipPickerPopover
      clips={clips}
      activeClipId={activeClipId}
      open={clipPickerOpen}
      onToggle={onToggleClipPicker}
      onClose={onCloseClipPicker}
      onSelectClip={onSelectClip}
    />
  </main>
);
