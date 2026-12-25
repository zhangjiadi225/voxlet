import type React from 'react';

export const SANS =
  '-apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", "PingFang SC", "Hiragino Sans GB", sans-serif';
export const MONO = '"SF Mono", ui-monospace, SFMono-Regular, Menlo, monospace';
export const BORDER = '1px solid rgba(255, 255, 255, 0.08)';
export const BORDER_STRONG = '1px solid rgba(255, 255, 255, 0.14)';

export const COLORS = {
  bgApp: '#0e0f11',
  bgPanel: '#16171a',
  bgPanelSubtle: '#131417',
  bgCard: '#1e2024',
  bgTrough: '#101114',
  bgControl: '#27292e',
  bgControlHover: '#31343b',
  textPrimary: '#f5f5f7',
  textSecondary: 'rgba(245, 245, 247, 0.68)',
  textTertiary: 'rgba(245, 245, 247, 0.44)',
  accent: '#0A84FF',
  accentSoft: 'rgba(10, 132, 255, 0.16)',
  accentBorder: 'rgba(10, 132, 255, 0.45)',
  green: '#30D158',
  amber: '#FF9F0A',
  ice: '#64D2FF',
  red: '#FF453A',
  purple: '#BF5AF2',
} as const;

export const cardTitleStyle: React.CSSProperties = {
  fontSize: 12,
  fontWeight: 600,
  letterSpacing: '-0.01em',
  color: COLORS.textPrimary,
  fontFamily: SANS,
};

export const sectionTitleStyle: React.CSSProperties = {
  fontSize: 11,
  fontWeight: 600,
  letterSpacing: '0.02em',
  color: COLORS.textSecondary,
  fontFamily: SANS,
  marginBottom: 8,
};

export const panelSectionStyle: React.CSSProperties = {
  padding: '10px 12px',
  borderBottom: BORDER,
};
