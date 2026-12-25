import React from 'react';
import {
  VoxletStage,
  type VoxletEngineEvent,
  type VoxletFrameParticles,
  type VoxletPlaybackTelemetry,
  type VoxletStageHandle,
  type WasmVoxletModule,
} from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { assetUrl, BORDER, MONO } from '../../shared';
import type { ViewMode } from '../header';
import { ClipPickerPopover, type ClipPickerItem } from './ClipPickerPopover';

export interface StageViewportProps {
  stageRef: React.RefObject<VoxletStageHandle | null>;
  selectedAsset: StudioAsset;
  viewMode: ViewMode;
  previewMedia: string;
  nightBlend: number;
  paused: boolean;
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
}

export const StageViewport: React.FC<StageViewportProps> = ({
  stageRef,
  selectedAsset,
  viewMode,
  previewMedia,
  nightBlend,
  paused,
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
}) => (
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
        pixelUpscale={selectedAsset.upscale}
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
