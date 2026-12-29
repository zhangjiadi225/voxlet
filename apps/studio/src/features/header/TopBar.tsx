import React from 'react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import { SHOWCASE_ITEMS, type LiveShowcase, type ShowcaseId, type StudioAsset } from '../../registries';
import {
  BORDER,
  COLORS,
  IconBot,
  IconBrandVoxel,
  IconFilm,
  IconMoon,
  IconShuffle,
  IconDownload,
  IconGlobe,
  IconSliders,
  IconStop,
  IconTerminal,
  SANS,
  localizeAssetLabel,
  useI18n,
} from '../../shared';

const icons = { actions: IconFilm, morph: IconShuffle, agent: IconBot, hd2d: IconMoon };

export type ViewMode = 'live' | 'preview';

export interface TopBarProps {
  selectedAsset: StudioAsset;
  inspectionMeta: VoxletInspectionMeta | null;
  viewMode: ViewMode;
  fps: number | null;
  activeShowcase: LiveShowcase | null;
  examples: React.ReactNode;
  onRunShowcase: (id: ShowcaseId) => void;
  onStopShowcase: () => void;
  onChangeViewMode: (mode: ViewMode) => void;
  onOpenExporter: () => void;
  onOpenMcpModal: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  selectedAsset,
  inspectionMeta,
  viewMode,
  fps,
  activeShowcase,
  examples,
  onRunShowcase,
  onStopShowcase,
  onChangeViewMode,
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
        gridTemplateColumns: 'minmax(150px, 1fr) auto minmax(360px, 1fr)',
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

      {/* Center: Segmented 4-Demo Strip + Stop */}
      <div
        role="toolbar"
        aria-label={tr('Showcase presets', '演示预设')}
        style={{ display: 'flex', alignItems: 'center', gap: 6, justifyContent: 'center' }}
      >
        {examples}
        <div className="vx-seg" style={{ padding: 3, borderRadius: 9 }}>
          {SHOWCASE_ITEMS.map(({ id, label, labelZh, title, titleZh }) => {
            const Icon = icons[id];
            const running = activeShowcase === id;
            return (
              <button
                key={id}
                type="button"
                title={lang === 'zh' ? titleZh : title}
                data-accent={running ? 'true' : 'false'}
                className="vx-seg-item"
                onClick={() => onRunShowcase(id)}
                style={{ padding: '4px 10px', fontSize: 11.5, gap: 5 }}
              >
                <Icon size={13} />
                <span>{lang === 'zh' ? labelZh : label}</span>
              </button>
            );
          })}
        </div>

        {activeShowcase !== null && (
          <button
            type="button"
            className="vx-btn vx-btn-danger"
            onClick={onStopShowcase}
            title={tr('Stop active showcase', '停止当前演示')}
            style={{ padding: '5px 9px', fontSize: 11.5, borderRadius: 8 }}
          >
            <IconStop size={12} />
            <span>{tr('Stop', '停止')}</span>
          </button>
        )}
      </div>

      {/* Right: Pixel Lab, MCP, Renderer Status Pill, Export Primary CTA, Language Toggle */}
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 6 }}>
        <button
          type="button"
          className="vx-btn"
          onClick={() => onRunShowcase('density')}
          title={tr(
            'Pixel Lab · Try PixelOE pixel density studio and asset importer with built-in samples',
            '像素工坊 · 打开 PixelOE 动态像素密度工坊与素材导入（内置示例）'
          )}
          style={{ padding: '5px 9px', fontSize: 11.5 }}
        >
          <IconSliders size={13} color={COLORS.textSecondary} />
          <span>{tr('Pixel Lab', '像素工坊')}</span>
        </button>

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

        <button
          type="button"
          className="vx-btn"
          disabled={video}
          onClick={() => onChangeViewMode(viewMode === 'live' ? 'preview' : 'live')}
          title={
            video ? tr('Pre-rendered video comparison', '预渲染视频对比')
            : viewMode === 'live'
              ? tr(
                  'WebGPU render loop rate. Click for a preview.',
                  'WebGPU 渲染循环的采样帧率，点击切换到预览'
                )
              : tr(
                  'Preview. Click for live WebGPU rendering.',
                  '预览中，点击切换回 WebGPU 实时渲染'
                )
          }
          style={{
            padding: '5px 8px',
            fontSize: 11,
            background: COLORS.bgTrough,
            color: COLORS.textSecondary,
          }}
        >
          <span
            aria-hidden="true"
            style={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              background: !video && viewMode === 'live' && fps !== null ? COLORS.green : COLORS.amber,
            }}
          />
          <span className="vx-num" style={{ color: COLORS.textPrimary }}>
            {video
              ? tr('Video comparison', '视频对比')
              : viewMode === 'live'
                ? `WebGPU · ${fps ?? '—'} FPS`
                : tr('Preview', '预览')}
          </span>
        </button>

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
