import React from 'react';
import { BORDER, COLORS, IconBot, IconFilm, IconMoon, IconShuffle, IconStop, SANS, useI18n } from '../../shared';

export type ShowcaseId = 'actions' | 'morph' | 'agent' | 'hd2d' | 'density';

export interface ShowcaseBarProps {
  activeShowcase: Exclude<ShowcaseId, 'density'> | null;
  caption: string;
  onRunShowcase: (id: ShowcaseId) => void;
  onStopShowcase: () => void;
}

export const SHOWCASE_ITEMS: readonly {
  id: Exclude<ShowcaseId, 'density'>;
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

export const ShowcaseBar: React.FC<ShowcaseBarProps> = ({
  activeShowcase,
  caption,
  onRunShowcase,
  onStopShowcase,
}) => {
  const { lang, tr } = useI18n();
  return (
    <div
      role="toolbar"
      aria-label={tr('Guided Showcase Demos', '一键能力演示')}
      style={{
        height: 36,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 8,
        padding: '0 12px',
        background: COLORS.bgPanel,
        borderBottom: BORDER,
        fontFamily: SANS,
        fontSize: 11,
      }}
    >
      <div className="vx-seg">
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
            >
              <Icon size={13} />
              <span>{lang === 'zh' ? labelZh : label}</span>
            </button>
          );
        })}
      </div>

      <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
        {caption && (
          <span
            title={caption}
            style={{
              color: COLORS.textSecondary,
              fontSize: 11,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              maxWidth: 300,
            }}
          >
            {caption}
          </span>
        )}
        {activeShowcase !== null && (
          <button
            type="button"
            className="vx-btn vx-btn-danger"
            onClick={onStopShowcase}
            style={{ padding: '3px 8px', fontSize: 11 }}
          >
            <IconStop size={12} />
            <span>{tr('Stop', '停止')}</span>
          </button>
        )}
      </div>
    </div>
  );
};
