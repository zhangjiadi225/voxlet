import React, { useEffect, useMemo, useState } from 'react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import {
  BORDER,
  COLORS,
  IconCheck,
  IconClose,
  IconCopy,
  IconTerminal,
  MONO,
  SANS,
  assetUrl,
  cardTitleStyle,
  localizeAssetLabel,
  useI18n,
} from '../../shared';
import type { ViewMode } from '../header';

export interface McpSpatialModalProps {
  open: boolean;
  onClose: () => void;
  selectedAsset: StudioAsset;
  inspectionMeta: VoxletInspectionMeta | null;
  activePresetId: string;
  viewMode: ViewMode;
}

interface McpTool {
  name: string;
  description: string;
  inputSchema: object;
}

function McpTools() {
  const { tr } = useI18n();
  const [tools, setTools] = useState<McpTool[]>([]);
  const [selected, setSelected] = useState(0);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const controller = new AbortController();
    fetch(assetUrl('mcp-tools.json'), { signal: controller.signal })
      .then(response => response.json())
      .then(setTools)
      .catch(() => { if (!controller.signal.aborted) setFailed(true); });
    return () => controller.abort();
  }, []);
  const tool = tools[selected];
  if (failed) return <small>{tr('Run pnpm run playground to generate the tool list.', '运行 pnpm run playground 生成工具目录。')}</small>;
  if (!tool) return null;
  return (
    <details>
      <summary style={{ cursor: 'pointer' }}>{tr('Native CLI tools', '本地命令行工具')} · {tools.length}</summary>
      <select className="vx-input" aria-label={tr('MCP tool', 'MCP 工具')} value={selected}
        style={{ width: '100%', marginTop: 8 }} onChange={e => setSelected(Number(e.target.value))}>
        {tools.map((entry, i) => <option key={entry.name} value={i}>{entry.name}</option>)}
      </select>
      <p style={{ color: COLORS.textSecondary, lineHeight: 1.5 }}>{tool.description}</p>
      <pre style={{ maxHeight: 220, overflow: 'auto', fontFamily: MONO, fontSize: 11 }}>
        {JSON.stringify(tool.inputSchema, null, 2)}
      </pre>
    </details>
  );
}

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
  const { lang, tr } = useI18n();
  const displayAssetLabel = localizeAssetLabel(selectedAsset.id, selectedAsset.label, lang);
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
      bundleUrl={${JSON.stringify(bundleUrl)}}
      pixelUpscale={${selectedAsset.upscale}}
      morphOnSwitch
      onEvents={(events) => {
        if (events.some((e) => e.event === 'ready')) {
          stageRef.current?.sendPacket({
            cmd: 'setAgentState',
            actor_id: ${JSON.stringify(actorId)},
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
      ? `${tr('Live', '实时')} · ${activePresetId}`
      : viewMode === 'live'
        ? tr('Connecting WebGPU...', '连接 WebGPU 中...')
        : `${tr('Reference Preview', '离线参考')} · ${activePresetId}`;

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
      aria-label={tr('MCP & Spatial Inspector', 'MCP 与空间诊断')}
      className="vx-modal-backdrop"
      onClick={onClose}
    >
      <div
        className="vx-modal-sheet"
        onClick={(e) => e.stopPropagation()}
        style={{
          width: 720,
          maxWidth: '96vw',
          maxHeight: '90vh',
          fontFamily: SANS,
        }}
      >
        {/* Header */}
        <div
          style={{
            height: 48,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '0 16px',
            borderBottom: BORDER,
            flexShrink: 0,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <IconTerminal size={15} color={COLORS.accent} />
            <span style={{ fontSize: 13.5, fontWeight: 600, color: COLORS.textPrimary }}>
              {tr('MCP & Spatial Inspector', 'MCP 与空间诊断')}
            </span>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                fontSize: 10.5,
                color: COLORS.green,
                background: 'rgba(48, 209, 88, 0.12)',
                border: '1px solid rgba(48, 209, 88, 0.28)',
                borderRadius: 999,
                padding: '2px 8px',
              }}
            >
              <span
                style={{
                  width: 5,
                  height: 5,
                  borderRadius: '50%',
                  background: COLORS.green,
                }}
              />
              {tr('Ready', '就绪')}
            </span>
          </div>

          <button
            type="button"
            aria-label={tr('Close modal', '关闭弹窗')}
            className="vx-btn-ghost"
            onClick={onClose}
            style={{
              width: 28,
              height: 28,
              borderRadius: 8,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              padding: 0,
              cursor: 'pointer',
            }}
          >
            <IconClose size={14} />
          </button>
        </div>

        {/* Body */}
        <div style={{ flex: 1, minHeight: 0, overflowY: 'auto', padding: 16, display: 'grid', gap: 12 }}>
          {/* 1. Live Spatial Telemetry */}
          <section className="vx-card">
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <span style={cardTitleStyle}>{tr('Live Spatial Telemetry', '实时空间遥测')}</span>
              <span
                className="vx-num"
                style={{
                  fontSize: 10.5,
                  color: viewMode === 'live' && inspectionMeta ? COLORS.green : COLORS.amber,
                  background: COLORS.bgTrough,
                  border: BORDER,
                  borderRadius: 6,
                  padding: '2px 8px',
                }}
              >
                {framingStatus}
              </span>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, minmax(0, 1fr))', gap: 8 }}>
              {[
                [tr('Active Asset', '当前素材'), displayAssetLabel],
                [tr('Category', '类型'), selectedAsset.category],
                [tr('Dimensions / Spec', '尺寸 / 规格'), dimensions],
              ].map(([label, value]) => (
                <div
                  key={label}
                  style={{
                    background: COLORS.bgTrough,
                    border: BORDER,
                    borderRadius: 8,
                    padding: '8px 10px',
                    minWidth: 0,
                  }}
                >
                  <div style={{ fontSize: 10, color: COLORS.textTertiary }}>{label}</div>
                  <div
                    style={{
                      fontSize: 12,
                      fontWeight: 500,
                      color: COLORS.textPrimary,
                      marginTop: 3,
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

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, minmax(0, 1fr))', gap: 8 }}>
              {[
                [tr('Chunks', '区块'), stats ? stats.chunks.toLocaleString() : '—', '#5AC8FA'],
                [tr('Bricks', '体素砖'), stats ? stats.bricks.toLocaleString() : '—', COLORS.textPrimary],
                [tr('Cards', '精灵卡'), stats ? stats.cards.toLocaleString() : '—', COLORS.purple],
                [tr('Actors', '角色数'), stats ? stats.actors.toLocaleString() : String(actorIds.length), COLORS.green],
              ].map(([label, value, color]) => (
                <div
                  key={label}
                  style={{
                    background: COLORS.bgTrough,
                    border: BORDER,
                    borderRadius: 8,
                    padding: '8px 10px',
                  }}
                >
                  <div style={{ fontSize: 10, color: COLORS.textTertiary }}>{label}</div>
                  <div className="vx-num" style={{ fontSize: 14, color, fontWeight: 600, marginTop: 3 }}>
                    {value}
                  </div>
                </div>
              ))}
            </div>

            <div>
              <div style={{ fontSize: 10.5, color: COLORS.textTertiary, marginBottom: 6 }}>
                {tr(`Scene Actor IDs (${actorIds.length})`, `场景角色 ID (${actorIds.length})`)}
              </div>
              <div
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 5,
                  maxHeight: 78,
                  overflowY: 'auto',
                  background: COLORS.bgTrough,
                  border: BORDER,
                  borderRadius: 8,
                  padding: 8,
                }}
              >
                {actorIds.length > 0 ? (
                  actorIds.map((id) => {
                    const isPrimary = id === inspectionMeta?.actorId;
                    return (
                      <span
                        key={id}
                        className="vx-num"
                        style={{
                          fontSize: 10.5,
                          color: isPrimary ? '#82c4ff' : COLORS.textSecondary,
                          background: isPrimary ? COLORS.accentSoft : COLORS.bgControl,
                          border: `1px solid ${isPrimary ? COLORS.accentBorder : 'rgba(255,255,255,0.07)'}`,
                          borderRadius: 6,
                          padding: '2px 7px',
                        }}
                      >
                        {id}
                      </span>
                    );
                  })
                ) : (
                  <span style={{ fontSize: 11, color: COLORS.textTertiary }}>
                    {tr('No active actors reported yet', '暂无已上报的活跃角色')}
                  </span>
                )}
              </div>
            </div>
          </section>

          {/* 2. Copyable MCP Server Config */}
          <section className="vx-card">
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <span style={cardTitleStyle}>
                {tr(
                  'MCP Server Config (Claude Code / Cursor / Antigravity)',
                  'MCP 服务配置（Claude Code / Cursor / Antigravity）'
                )}
              </span>
              <button
                type="button"
                className="vx-btn"
                onClick={() => void copyText('mcp', MCP_CONFIG_JSON)}
                style={{
                  padding: '4px 9px',
                  fontSize: 11,
                  color: copiedKey === 'mcp' ? COLORS.green : undefined,
                  borderColor: copiedKey === 'mcp' ? 'rgba(48,209,88,0.4)' : undefined,
                }}
              >
                {copiedKey === 'mcp' ? <IconCheck size={12} /> : <IconCopy size={12} />}
                <span>{copiedKey === 'mcp' ? tr('Copied', '已复制') : tr('Copy JSON', '复制 JSON')}</span>
              </button>
            </div>

            <McpTools />

            <pre
              style={{
                margin: 0,
                padding: '10px 12px',
                background: COLORS.bgTrough,
                border: BORDER,
                borderRadius: 8,
                fontFamily: MONO,
                fontSize: 11,
                color: COLORS.textPrimary,
                overflowX: 'auto',
                lineHeight: 1.5,
              }}
            >
              {MCP_CONFIG_JSON}
            </pre>
          </section>

          {/* 3. Copyable React <VoxletStage /> Snippet */}
          <section className="vx-card">
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <span style={cardTitleStyle}>
                {tr('React <VoxletStage /> Embed Snippet', 'React <VoxletStage /> 嵌入代码')}
              </span>
              <button
                type="button"
                className="vx-btn"
                onClick={() => void copyText('react', reactSnippet)}
                style={{
                  padding: '4px 9px',
                  fontSize: 11,
                  color: copiedKey === 'react' ? COLORS.green : undefined,
                  borderColor: copiedKey === 'react' ? 'rgba(48,209,88,0.4)' : undefined,
                }}
              >
                {copiedKey === 'react' ? <IconCheck size={12} /> : <IconCopy size={12} />}
                <span>{copiedKey === 'react' ? tr('Copied', '已复制') : tr('Copy TSX', '复制 TSX')}</span>
              </button>
            </div>

            <pre
              style={{
                margin: 0,
                padding: '10px 12px',
                background: COLORS.bgTrough,
                border: BORDER,
                borderRadius: 8,
                fontFamily: MONO,
                fontSize: 11,
                color: COLORS.textPrimary,
                overflowX: 'auto',
                lineHeight: 1.5,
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
