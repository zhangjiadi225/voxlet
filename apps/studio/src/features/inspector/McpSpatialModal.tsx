import React, { useEffect, useMemo, useState } from 'react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import { BORDER, MONO } from '../../shared';
import type { ViewMode } from '../header';

export interface McpSpatialModalProps {
  open: boolean;
  onClose: () => void;
  selectedAsset: StudioAsset;
  inspectionMeta: VoxletInspectionMeta | null;
  activePresetId: string;
  viewMode: ViewMode;
}

const MCP_TOOLS: readonly string[] = [
  'voxlet_load_scene',
  'voxlet_scene_graph',
  'voxlet_actor_place',
  'voxlet_camera_frame_object',
  'voxlet_validate',
  'voxlet_render_qa',
];

const MCP_CONFIG_JSON = JSON.stringify(
  {
    mcpServers: {
      voxlet: {
        command: 'voxlet',
        args: ['mcp'],
      },
    },
  },
  null,
  2
);

export const McpSpatialModal: React.FC<McpSpatialModalProps> = ({
  open,
  onClose,
  selectedAsset,
  inspectionMeta,
  activePresetId,
  viewMode,
}) => {
  const [copiedKey, setCopiedKey] = useState<'mcp' | 'react' | null>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  const actorIds = useMemo(() => {
    const listed = inspectionMeta?.actors?.map((a) => a.id) ?? [];
    if (listed.length > 0) return listed;
    const primary = inspectionMeta?.actorId || selectedAsset.actorId;
    return primary ? [primary] : [];
  }, [inspectionMeta?.actorId, inspectionMeta?.actors, selectedAsset.actorId]);

  const reactSnippet = useMemo(() => {
    const bundleUrl = selectedAsset.bundleUrl ?? './assets/my-scene.vxc';
    const actorId = inspectionMeta?.actorId || selectedAsset.actorId || 'hero_sprite';
    return `import { useRef } from 'react';
import { VoxletStage, type VoxletStageHandle } from '@voxlet/web';

export function MyPixelAgentStage() {
  const stageRef = useRef<VoxletStageHandle>(null);

  return (
    <VoxletStage
      ref={stageRef}
      bundleUrl="${bundleUrl}"
      pixelUpscale={${selectedAsset.upscale}}
      morphOnSwitch
      onEvents={(events) => {
        if (events.some((e) => e.event === 'ready')) {
          stageRef.current?.sendPacket({
            cmd: 'setAgentState',
            actor_id: '${actorId}',
            state: 'idle',
          });
        }
      }}
    />
  );
}`;
  }, [inspectionMeta?.actorId, selectedAsset.actorId, selectedAsset.bundleUrl, selectedAsset.upscale]);

  if (!open) return null;

  const stats = inspectionMeta?.sceneStats;
  const dimensions =
    inspectionMeta && inspectionMeta.cardWidth > 0 && inspectionMeta.cardHeight > 0
      ? `${inspectionMeta.cardWidth}×${inspectionMeta.cardHeight} px`
      : selectedAsset.resolution ?? selectedAsset.specBadge;
  const framingStatus =
    viewMode === 'live' && inspectionMeta
      ? `Live · ${activePresetId}`
      : viewMode === 'live'
        ? 'Loading WebGPU...'
        : `Preview Ref · ${activePresetId}`;

  const copyText = async (key: 'mcp' | 'react', text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((prev) => (prev === key ? null : prev)), 1800);
    } catch {
      setCopiedKey(null);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="MCP & Spatial Inspector"
      onClick={onClose}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 65,
        background: 'rgba(5, 8, 13, 0.78)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16,
      }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: 720,
          maxWidth: '96vw',
          maxHeight: '90vh',
          background: '#111620',
          border: '1px solid #2a364d',
          borderRadius: 8,
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden',
          color: '#e2e8f0',
          boxShadow: '0 24px 64px rgba(0, 0, 0, 0.65)',
          fontFamily: MONO,
        }}
      >
        {/* Header */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '10px 14px',
            background: '#0e131d',
            borderBottom: BORDER,
            flexShrink: 0,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <span
              style={{
                width: 7,
                height: 7,
                borderRadius: '50%',
                background: '#34d399',
                boxShadow: '0 0 8px rgba(52, 211, 153, 0.75)',
              }}
            />
            <span style={{ fontSize: 11.5, fontWeight: 700, letterSpacing: '0.08em', color: '#f1f5f9' }}>
              AGENT · MCP &amp; SPATIAL INSPECTOR
            </span>
          </div>
          <button
            type="button"
            aria-label="Close MCP inspector"
            onClick={onClose}
            style={{
              background: 'transparent',
              color: '#94a3b8',
              border: 'none',
              fontSize: 16,
              lineHeight: 1,
              cursor: 'pointer',
              padding: '2px 6px',
            }}
          >
            ×
          </button>
        </div>

        {/* Body */}
        <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: 14, display: 'grid', gap: 14 }}>
          {/* 1. Live Spatial Telemetry */}
          <section
            style={{
              background: '#0e131d',
              border: BORDER,
              borderRadius: 6,
              padding: 12,
              display: 'grid',
              gap: 10,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <span style={{ fontSize: 10, fontWeight: 600, letterSpacing: '0.08em', color: '#7dd3fc' }}>
                1. LIVE SPATIAL TELEMETRY
              </span>
              <span
                style={{
                  fontSize: 9.5,
                  color: viewMode === 'live' && inspectionMeta ? '#34d399' : '#fbbf24',
                  background: '#0b0e14',
                  border: BORDER,
                  borderRadius: 3,
                  padding: '2px 7px',
                }}
              >
                Framing: {framingStatus}
              </span>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, minmax(0, 1fr))', gap: 6 }}>
              {[
                ['Active Asset', selectedAsset.label],
                ['Category', selectedAsset.category],
                ['Dimensions / Spec', dimensions],
              ].map(([label, value]) => (
                <div
                  key={label}
                  style={{
                    background: '#0b0e14',
                    border: BORDER,
                    borderRadius: 4,
                    padding: '6px 8px',
                    minWidth: 0,
                  }}
                >
                  <div style={{ fontSize: 8.5, color: '#64748b', textTransform: 'uppercase' }}>{label}</div>
                  <div
                    style={{
                      fontSize: 11,
                      color: '#e2e8f0',
                      marginTop: 2,
                      whiteSpace: 'nowrap',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                    title={value}
                  >
                    {value}
                  </div>
                </div>
              ))}
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, minmax(0, 1fr))', gap: 6 }}>
              {[
                ['Chunks', stats ? stats.chunks.toLocaleString() : '—', '#38bdf8'],
                ['Bricks', stats ? stats.bricks.toLocaleString() : '—', '#e2e8f0'],
                ['Cards', stats ? stats.cards.toLocaleString() : '—', '#a78bfa'],
                ['Actors', stats ? stats.actors.toLocaleString() : String(actorIds.length), '#34d399'],
              ].map(([label, value, color]) => (
                <div
                  key={label}
                  style={{
                    background: '#0b0e14',
                    border: BORDER,
                    borderRadius: 4,
                    padding: '6px 8px',
                  }}
                >
                  <div style={{ fontSize: 8.5, color: '#64748b', textTransform: 'uppercase' }}>{label}</div>
                  <div style={{ fontSize: 13, color, fontWeight: 600, marginTop: 2 }}>{value}</div>
                </div>
              ))}
            </div>

            <div>
              <div style={{ fontSize: 9, color: '#64748b', marginBottom: 5 }}>
                ACTOR IDS ({actorIds.length})
              </div>
              <div
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 4,
                  maxHeight: 74,
                  overflowY: 'auto',
                  background: '#0b0e14',
                  border: BORDER,
                  borderRadius: 4,
                  padding: 6,
                }}
              >
                {actorIds.length > 0 ? (
                  actorIds.map((id) => (
                    <span
                      key={id}
                      style={{
                        fontSize: 9.5,
                        color: id === inspectionMeta?.actorId ? '#7dd3fc' : '#cbd5e1',
                        background: id === inspectionMeta?.actorId ? '#16304c' : '#141a26',
                        border: `1px solid ${id === inspectionMeta?.actorId ? '#38bdf8' : '#232d3f'}`,
                        borderRadius: 3,
                        padding: '1px 6px',
                      }}
                    >
                      {id}
                    </span>
                  ))
                ) : (
                  <span style={{ fontSize: 9.5, color: '#64748b' }}>No live actors reported yet.</span>
                )}
              </div>
            </div>
          </section>

          {/* 2. Copyable MCP Server Config */}
          <section
            style={{
              background: '#0e131d',
              border: BORDER,
              borderRadius: 6,
              padding: 12,
              display: 'grid',
              gap: 8,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <span style={{ fontSize: 10, fontWeight: 600, letterSpacing: '0.08em', color: '#34d399' }}>
                2. MCP SERVER CONFIG (CLAUDE CODE / CURSOR / ANTIGRAVITY)
              </span>
              <button
                type="button"
                onClick={() => void copyText('mcp', MCP_CONFIG_JSON)}
                style={{
                  background: copiedKey === 'mcp' ? '#122620' : '#141a26',
                  color: copiedKey === 'mcp' ? '#4ade80' : '#7dd3fc',
                  border: `1px solid ${copiedKey === 'mcp' ? '#22c55e' : '#2e4b6e'}`,
                  borderRadius: 3,
                  padding: '3px 9px',
                  fontSize: 9.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {copiedKey === 'mcp' ? 'Copied ✓' : 'Copy JSON'}
              </button>
            </div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
              {MCP_TOOLS.map((tool) => (
                <span
                  key={tool}
                  style={{
                    fontSize: 9,
                    color: '#a7f3d0',
                    background: '#0f231e',
                    border: '1px solid #1e4d40',
                    borderRadius: 3,
                    padding: '2px 6px',
                  }}
                >
                  {tool}
                </span>
              ))}
            </div>
            <pre
              style={{
                margin: 0,
                padding: '8px 10px',
                background: '#0b0e14',
                border: BORDER,
                borderRadius: 4,
                fontSize: 10,
                color: '#cbd5e1',
                overflowX: 'auto',
                lineHeight: 1.45,
              }}
            >
              {MCP_CONFIG_JSON}
            </pre>
          </section>

          {/* 3. Copyable React <VoxletStage /> Snippet */}
          <section
            style={{
              background: '#0e131d',
              border: BORDER,
              borderRadius: 6,
              padding: 12,
              display: 'grid',
              gap: 8,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <span style={{ fontSize: 10, fontWeight: 600, letterSpacing: '0.08em', color: '#a78bfa' }}>
                3. REACT &lt;VoxletStage /&gt; EMBED SNIPPET
              </span>
              <button
                type="button"
                onClick={() => void copyText('react', reactSnippet)}
                style={{
                  background: copiedKey === 'react' ? '#122620' : '#141a26',
                  color: copiedKey === 'react' ? '#4ade80' : '#7dd3fc',
                  border: `1px solid ${copiedKey === 'react' ? '#22c55e' : '#2e4b6e'}`,
                  borderRadius: 3,
                  padding: '3px 9px',
                  fontSize: 9.5,
                  fontFamily: MONO,
                  cursor: 'pointer',
                }}
              >
                {copiedKey === 'react' ? 'Copied ✓' : 'Copy TSX'}
              </button>
            </div>
            <pre
              style={{
                margin: 0,
                padding: '8px 10px',
                background: '#0b0e14',
                border: BORDER,
                borderRadius: 4,
                fontSize: 10,
                color: '#cbd5e1',
                overflowX: 'auto',
                lineHeight: 1.45,
              }}
            >
              {reactSnippet}
            </pre>
          </section>
        </div>
      </div>
    </div>
  );
};
