import React from 'react';
import { BORDER, MONO } from '../../shared';

export type ShowcaseId = 'actions' | 'morph' | 'agent' | 'hd2d' | 'density';

export interface ShowcaseBarProps {
  activeShowcase: Exclude<ShowcaseId, 'density'> | null;
  caption: string;
  onRunShowcase: (id: ShowcaseId) => void;
  onStopShowcase: () => void;
}

const SHOWCASE_BUTTONS: readonly {
  id: ShowcaseId;
  label: string;
  title: string;
  accent: string;
}[] = [
  {
    id: 'actions',
    label: '🎬 多动作衔接秀',
    title: '演示同一角色多动作之间的贝塞尔平滑衔接 + 粒子炸开/归于一点',
    accent: '#38bdf8',
  },
  {
    id: 'morph',
    label: '✨ 跨形态变身秀',
    title: '2.5D↔3D Oklab 粒子变身秀 (Flow / Vortex / Reform)',
    accent: '#38bdf8',
  },
  {
    id: 'agent',
    label: '🦊 Agent 互动秀',
    title: 'Pixel Agent 实机状态机 + 情绪粒子 + 唇动气泡秀',
    accent: '#f59e0b',
  },
  {
    id: 'hd2d',
    label: '🌅 HD-2D 夜景秀',
    title: 'HD-2D 景深视差 + 昼夜渐变 + 夜间光晕环绕巡游',
    accent: '#a78bfa',
  },
  {
    id: 'density',
    label: '🎛️ 像素密度工坊',
    title: '零文件一键试玩 PixelOE 16px↔512px 实时像素密度滑块',
    accent: '#34d399',
  },
];

export const ShowcaseBar: React.FC<ShowcaseBarProps> = ({
  activeShowcase,
  caption,
  onRunShowcase,
  onStopShowcase,
}) => (
  <div
    role="toolbar"
    aria-label="Guided Showcase Demos"
    style={{
      height: 30,
      flexShrink: 0,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'space-between',
      gap: 6,
      padding: '0 8px',
      background: '#0e131d',
      borderBottom: BORDER,
      fontFamily: MONO,
      fontSize: 9.5,
      overflow: 'hidden',
    }}
  >
    <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
      <span
        style={{
          fontSize: 9,
          color: '#64748b',
          letterSpacing: '0.08em',
          textTransform: 'uppercase',
          marginRight: 2,
        }}
      >
        DEMO
      </span>
      {SHOWCASE_BUTTONS.map((btn) => {
        const running = activeShowcase === btn.id;
        return (
          <button
            key={btn.id}
            type="button"
            title={btn.title}
            onClick={() => onRunShowcase(btn.id)}
            style={{
              background: running ? '#16304c' : '#141a26',
              color: running ? '#f0f9ff' : '#cbd5e1',
              border: `1px solid ${running ? btn.accent : '#232d3f'}`,
              borderRadius: 3,
              padding: '2px 6px',
              fontSize: 9.5,
              fontFamily: MONO,
              fontWeight: running ? 600 : 500,
              cursor: 'pointer',
              whiteSpace: 'nowrap',
              boxShadow: running ? `0 0 8px ${btn.accent}33` : 'none',
            }}
          >
            {btn.label}
          </button>
        );
      })}
    </div>

    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 6,
        minWidth: 0,
        flex: 1,
        justifyContent: 'flex-end',
      }}
    >
      {caption ? (
        <span
          title={caption}
          style={{
            color: '#7dd3fc',
            fontSize: 9.5,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            maxWidth: 320,
          }}
        >
          {caption}
        </span>
      ) : null}
      {activeShowcase !== null && (
        <button
          type="button"
          onClick={onStopShowcase}
          style={{
            background: '#2a161c',
            color: '#fca5a5',
            border: '1px solid #9f1239',
            borderRadius: 3,
            padding: '2px 7px',
            fontSize: 9.5,
            fontFamily: MONO,
            fontWeight: 600,
            cursor: 'pointer',
            whiteSpace: 'nowrap',
            flexShrink: 0,
          }}
        >
          ■ Stop Demo
        </button>
      )}
    </div>
  </div>
);
