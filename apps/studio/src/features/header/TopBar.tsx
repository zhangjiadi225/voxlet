import React from 'react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import type { StudioAsset } from '../../registries';
import {
  BORDER,
  COLORS,
  IconBrandVoxel,
  IconDownload,
  IconGlobe,
  IconTerminal,
  SANS,
  localizeAssetLabel,
  useI18n,
} from '../../shared';

export interface TopBarProps {
  selectedAsset: StudioAsset;
  inspectionMeta: VoxletInspectionMeta | null;
  fps: number | null;
  onOpenExporter: () => void;
  onOpenMcpModal: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  selectedAsset,
  inspectionMeta,
  fps,
  onOpenExporter,
  onOpenMcpModal,
}) => {
  const { lang, toggleLang, tr } = useI18n();
  const displayAssetLabel = localizeAssetLabel(selectedAsset, lang);

  const video = selectedAsset.category === 'video-particle';
  const specText =
    video || selectedAsset.category === '3d-voxel'
      ? selectedAsset.specBadge
      : inspectionMeta && inspectionMeta.totalFrames > 0
        ? `${inspectionMeta.totalFrames}f · ${inspectionMeta.cardWidth}×${inspectionMeta.cardHeight}`
        : selectedAsset.specBadge;

  return (
    <header
      style={{
        height: 46,
        display: 'grid',
        gridTemplateColumns: 'minmax(0, 1fr) auto',
        alignItems: 'center',
        gap: 10,
        padding: '0 14px',
        background: COLORS.bgPanel,
        borderBottom: BORDER,
        fontFamily: SANS,
        userSelect: 'none',
      }}
    >
      {/* Left: Brand mark + active asset pill */}
      <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexShrink: 0 }}>
          <div
            style={{
              width: 24,
              height: 24,
              borderRadius: 6,
              background: COLORS.accentSoft,
              border: `1px solid ${COLORS.accentBorder}`,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              color: '#5AC8FA',
            }}
          >
            <IconBrandVoxel size={14} />
          </div>
          <span
            style={{
              fontSize: 13,
              fontWeight: 600,
              letterSpacing: '-0.015em',
              color: COLORS.textPrimary,
              whiteSpace: 'nowrap',
            }}
          >
            Voxlet Studio
          </span>
        </div>

        <span
          aria-hidden="true"
          style={{
            width: 1,
            height: 15,
            background: 'rgba(255, 255, 255, 0.1)',
            flexShrink: 0,
          }}
        />

        <div
          title={`${displayAssetLabel} · ${specText}`}
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            gap: 6,
            padding: '3px 9px',
            borderRadius: 7,
            background: COLORS.bgCard,
            border: BORDER,
            minWidth: 0,
            maxWidth: 230,
          }}
        >
          <span
            style={{
              fontSize: 11.5,
              fontWeight: 500,
              color: COLORS.textPrimary,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {displayAssetLabel}
          </span>
        </div>
      </div>

      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 6 }}>
        <button
          type="button"
          className="vx-btn"
          onClick={onOpenMcpModal}
          title={tr(
            'MCP & Spatial Inspector (Live scene graph, MCP config, React embed snippet)',
            'MCP 与空间诊断（实时场景图、MCP 配置、React 嵌入代码）'
          )}
          style={{ padding: '5px 8px', fontSize: 11.5 }}
        >
          <IconTerminal size={13} color={COLORS.textSecondary} />
          <span>MCP</span>
          <span
            aria-hidden="true"
            style={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              background: COLORS.green,
              boxShadow: '0 0 6px rgba(48, 209, 88, 0.55)',
            }}
          />
        </button>

        <span
          title={video ? tr('Video comparison', '视频对比') : tr('WebGPU render loop rate', 'WebGPU 实时渲染帧率')}
          style={{
            display: 'inline-flex', alignItems: 'center', gap: 6, padding: '5px 8px', fontSize: 11,
            borderRadius: 7, background: COLORS.bgTrough, color: COLORS.textPrimary,
          }}
        >
          <span aria-hidden="true" style={{
            width: 6, height: 6, borderRadius: '50%',
            background: !video && fps !== null ? COLORS.green : COLORS.amber,
          }} />
          <span className="vx-num">
            {video ? tr('Video comparison', '视频对比') : `WebGPU · ${fps ?? '—'} FPS`}
          </span>
        </span>

        <button
          type="button"
          className="vx-btn vx-btn-primary"
          onClick={onOpenExporter}
          style={{ padding: '5px 11px', fontSize: 11.5, fontWeight: 600 }}
        >
          <IconDownload size={13} />
          <span>{tr('Export', '导出')}</span>
        </button>

        <button
          type="button"
          className="vx-btn"
          data-testid="lang-toggle"
          onClick={toggleLang}
          title={lang === 'en' ? '切换为中文界面' : 'Switch to English UI'}
          aria-label={lang === 'en' ? 'Switch language to Chinese' : '切换语言为英文'}
          style={{
            padding: '5px 8px',
            fontSize: 11,
            gap: 4,
            minWidth: 52,
            justifyContent: 'center',
          }}
        >
          <IconGlobe size={12} color={COLORS.textSecondary} />
          <span>{lang === 'en' ? '中文' : 'EN'}</span>
        </button>
      </div>
    </header>
  );
};
