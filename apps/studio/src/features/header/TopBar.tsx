import React from 'react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { BORDER, MONO } from '../../shared';

export type ViewMode = 'live' | 'preview';

export interface TopBarProps {
  selectedAsset: StudioAsset;
  inspectionMeta: VoxletInspectionMeta | null;
  viewMode: ViewMode;
  fps: number;
  onChangeViewMode: (mode: ViewMode) => void;
  onOpenExporter: () => void;
  onOpenMcpModal: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  selectedAsset,
  inspectionMeta,
  viewMode,
  fps,
  onChangeViewMode,
  onOpenExporter,
  onOpenMcpModal,
}) => {
  const frameMs = fps > 0 ? (1000 / fps).toFixed(1) : '0.0';
  const specText =
    selectedAsset.category === '3d-voxel'
      ? selectedAsset.specBadge
      : inspectionMeta && inspectionMeta.totalFrames > 0
        ? `${inspectionMeta.totalFrames}f · ${inspectionMeta.cardWidth}×${inspectionMeta.cardHeight} RGBA8`
        : selectedAsset.specBadge;

  return (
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
          {selectedAsset.label} · {specText}
        </span>
      </div>

      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
        <button
          type="button"
          onClick={onOpenMcpModal}
          title="Open MCP & Spatial Inspector (Live Scene Graph, MCP Config, React Embed)"
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            gap: 6,
            fontFamily: MONO,
            fontSize: 10.5,
            color: '#a7f3d0',
            background: '#112220',
            border: '1px solid #1f4d43',
            borderRadius: 3,
            padding: '3px 9px',
            cursor: 'pointer',
            fontWeight: 600,
          }}
        >
          <span
            style={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              background: '#34d399',
              boxShadow: '0 0 6px rgba(52, 211, 153, 0.75)',
            }}
          />
          Agent · MCP
        </button>

        <button
          onClick={onOpenExporter}
          style={{
            background: '#141a26',
            color: '#7dd3fc',
            border: '1px solid #28456e',
            borderRadius: 3,
            padding: '4px 10px',
            fontSize: 11,
            fontFamily: MONO,
            fontWeight: 600,
            cursor: 'pointer',
          }}
        >
          Export Video
        </button>

        <div style={{ display: 'inline-flex', border: BORDER, borderRadius: 3, overflow: 'hidden' }}>
          {(['live', 'preview'] as ViewMode[]).map((m) => (
            <button
              key={m}
              onClick={() => onChangeViewMode(m)}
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
  );
};
