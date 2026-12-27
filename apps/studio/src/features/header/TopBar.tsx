import React from 'react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import type { LiveShowcase, ShowcaseId, StudioAsset } from '../../registries';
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

const SHOWCASE_ITEMS: readonly {
  id: LiveShowcase;
  label: string;
  labelZh: string;
  title: string;
  titleZh: string;
  Icon: React.FC<{ size?: number; color?: string }>;
}[] = [
  {
    id: 'actions',
    label: 'Action Chain',
    labelZh: '动作连播',
    title: 'Preview smooth multi-action Bezier chaining and universal particle VFX',
    titleZh: '演示多动作平滑衔接与通用粒子炸开/聚拢特效',
    Icon: IconFilm,
  },
  {
    id: 'morph',
    label: 'Morph',
    labelZh: '跨形态变形',
    title: 'Cross-asset Oklab particle morph between 2.5D and 3D (Flow / Vortex / Reform)',
    titleZh: '跨素材 Oklab 粒子变形过渡（流散 / 旋涡 / 重构，2.5D ↔ 3D）',
    Icon: IconShuffle,
  },
  {
    id: 'agent',
    label: 'Agent',
    labelZh: '智能体交互',
    title: 'Interactive agent state machine, emotion bursts, and lip-sync speech bubbles',
    titleZh: '演示像素智能体状态机、情绪爆发与口型同步气泡',
    Icon: IconBot,
  },
  {
    id: 'hd2d',
    label: 'HD-2D Night',
    labelZh: 'HD-2D 夜景',
    title: 'HD-2D sprite lighting, depth parallax, and day-to-night tour',
    titleZh: 'HD-2D 精灵光照、景深视差与昼夜光影巡航',
    Icon: IconMoon,
  },
];

export type ViewMode = 'live' | 'preview';

export interface TopBarProps {
  selectedAsset: StudioAsset;
  inspectionMeta: VoxletInspectionMeta | null;
  viewMode: ViewMode;
  fps: number;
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
  const displayAssetLabel = localizeAssetLabel(selectedAsset.id, selectedAsset.label, lang);

  const specText =
    selectedAsset.category === '3d-voxel'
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
          {SHOWCASE_ITEMS.map(({ id, label, labelZh, title, titleZh, Icon }) => {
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
          onClick={() => onChangeViewMode(viewMode === 'live' ? 'preview' : 'live')}
          title={
            viewMode === 'live'
              ? tr(
                  'Live WebGPU rendering — click to switch to offline Metal reference',
                  'WebGPU 实时渲染中 — 点击切换为离线参考预览'
                )
              : tr(
                  'Offline Metal reference — click to switch to live WebGPU rendering',
                  '离线参考预览中 — 点击切换回 WebGPU 实时渲染'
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
              background: viewMode === 'live' ? COLORS.green : COLORS.amber,
            }}
          />
          <span className="vx-num" style={{ color: COLORS.textPrimary }}>
            {selectedAsset.category === 'video-particle'
              ? `${tr('Video', '视频')} · ${selectedAsset.videoCompare?.fps ?? 60} FPS`
              : viewMode === 'live'
                ? `WebGPU · ${fps} FPS`
                : tr('Metal Ref', '离线参考')}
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
