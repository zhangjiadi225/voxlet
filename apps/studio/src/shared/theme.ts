import type React from 'react';

export const MONO = 'ui-monospace, SFMono-Regular, Menlo, monospace';
export const BORDER = '1px solid #232d3f';

export const sectionTitleStyle: React.CSSProperties = {
  fontSize: 10,
  fontWeight: 600,
  letterSpacing: '0.09em',
  textTransform: 'uppercase',
  color: '#64748b',
  fontFamily: MONO,
  marginBottom: 8,
};

export const panelSectionStyle: React.CSSProperties = {
  padding: '10px 12px',
  borderBottom: BORDER,
};
