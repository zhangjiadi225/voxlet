import React from 'react';

export interface IconProps {
  size?: number;
  color?: string;
  style?: React.CSSProperties;
  className?: string;
}

const baseProps = (size: number, color?: string, style?: React.CSSProperties, className?: string) => ({
  width: size,
  height: size,
  viewBox: '0 0 16 16',
  fill: 'none',
  stroke: color ?? 'currentColor',
  strokeWidth: 1.6,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  style: { flexShrink: 0, display: 'block', ...style },
  className,
  'aria-hidden': true as const,
});

export const IconBrandVoxel: React.FC<IconProps> = ({ size = 15, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.1 13.2 5v6L8 13.9 2.8 11V5L8 2.1Z" />
    <path d="M2.8 5 8 8l5.2-3" />
    <path d="M8 8v5.9" />
  </svg>
);

export const IconPlay: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M5 3.4 12.2 8 5 12.6V3.4Z" fill="currentColor" stroke="currentColor" strokeWidth={1.2} />
  </svg>
);

export const IconPause: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="4.2" y="3.2" width="2.4" height="9.6" rx="0.8" fill="currentColor" stroke="none" />
    <rect x="9.4" y="3.2" width="2.4" height="9.6" rx="0.8" fill="currentColor" stroke="none" />
  </svg>
);

export const IconStop: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="4" y="4" width="8" height="8" rx="1.6" fill="currentColor" stroke="none" />
  </svg>
);

export const IconSkipStart: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M3.5 3.6v8.8" />
    <path d="M12.2 3.8 6.4 8l5.8 4.2V3.8Z" fill="currentColor" stroke="none" />
  </svg>
);

export const IconSkipEnd: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M12.5 3.6v8.8" />
    <path d="M3.8 3.8 9.6 8l-5.8 4.2V3.8Z" fill="currentColor" stroke="none" />
  </svg>
);

export const IconStepBack: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M10.2 3.5 5.4 8l4.8 4.5" />
  </svg>
);

export const IconStepForward: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M5.8 3.5 10.6 8l-4.8 4.5" />
  </svg>
);

export const IconSparkles: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.2 9.3 5.8 12.9 7 9.3 8.2 8 11.8 6.7 8.2 3.1 7l3.6-1.2L8 2.2Z" />
    <path d="M12.5 11.2v2.4M11.3 12.4h2.4" />
  </svg>
);

export const IconLayers: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.6 13.6 5.6 8 8.6 2.4 5.6 8 2.6Z" />
    <path d="M2.4 8.3 8 11.3l5.6-3" />
    <path d="M2.4 10.9 8 13.9l5.6-3" />
  </svg>
);

export const IconBot: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.3v2" />
    <rect x="2.8" y="4.5" width="10.4" height="8.2" rx="2.4" />
    <circle cx="6.1" cy="8.4" r="0.8" fill="currentColor" stroke="none" />
    <circle cx="9.9" cy="8.4" r="0.8" fill="currentColor" stroke="none" />
    <path d="M6.4 10.8h3.2" />
  </svg>
);

export const IconMoon: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M12.6 9.8A5.2 5.2 0 0 1 6.2 3.4a5.2 5.2 0 1 0 6.4 6.4Z" />
  </svg>
);

export const IconSun: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="8" cy="8" r="2.8" />
    <path d="M8 2v1.4M8 12.6V14M2 8h1.4M12.6 8H14M3.8 3.8l1 1M11.2 11.2l1 1M12.2 3.8l-1 1M4.8 11.2l-1 1" />
  </svg>
);

export const IconSliders: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11" />
    <circle cx="5.5" cy="4.5" r="1.4" fill="var(--bg-panel, #16171a)" />
    <circle cx="10.5" cy="8" r="1.4" fill="var(--bg-panel, #16171a)" />
    <circle cx="6.8" cy="11.5" r="1.4" fill="var(--bg-panel, #16171a)" />
  </svg>
);

export const IconDownload: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.6v7.4" />
    <path d="M5.2 7.4 8 10.2l2.8-2.8" />
    <path d="M3 12.6h10" />
  </svg>
);

export const IconUpload: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 10.4V3" />
    <path d="M5.2 5.6 8 2.8l2.8 2.8" />
    <path d="M3 12.8h10" />
  </svg>
);

export const IconPlus: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 3.2v9.6M3.2 8h9.6" />
  </svg>
);

export const IconSearch: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="7.1" cy="7.1" r="4.3" />
    <path d="M10.4 10.4 13.4 13.4" />
  </svg>
);

export const IconGrid2: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1" />
    <rect x="9" y="2.5" width="4.5" height="4.5" rx="1" />
    <rect x="2.5" y="9" width="4.5" height="4.5" rx="1" />
    <rect x="9" y="9" width="4.5" height="4.5" rx="1" />
  </svg>
);

export const IconGrid3: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="2.2" y="2.2" width="2.8" height="2.8" rx="0.6" />
    <rect x="6.6" y="2.2" width="2.8" height="2.8" rx="0.6" />
    <rect x="11" y="2.2" width="2.8" height="2.8" rx="0.6" />
    <rect x="2.2" y="6.6" width="2.8" height="2.8" rx="0.6" />
    <rect x="6.6" y="6.6" width="2.8" height="2.8" rx="0.6" />
    <rect x="11" y="6.6" width="2.8" height="2.8" rx="0.6" />
    <rect x="2.2" y="11" width="2.8" height="2.8" rx="0.6" />
    <rect x="6.6" y="11" width="2.8" height="2.8" rx="0.6" />
    <rect x="11" y="11" width="2.8" height="2.8" rx="0.6" />
  </svg>
);

export const IconList: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M5.4 4.2h8M5.4 8h8M5.4 11.8h8" />
    <circle cx="2.9" cy="4.2" r="0.7" fill="currentColor" stroke="none" />
    <circle cx="2.9" cy="8" r="0.7" fill="currentColor" stroke="none" />
    <circle cx="2.9" cy="11.8" r="0.7" fill="currentColor" stroke="none" />
  </svg>
);

export const IconReset: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M3.2 7.8a4.9 4.9 0 1 1 1.4 3.5" />
    <path d="M3.2 4.3v3.5h3.5" />
  </svg>
);

export const IconOrbit: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="8" cy="8" r="2.2" />
    <ellipse cx="8" cy="8" rx="6" ry="2.6" transform="rotate(-24 8 8)" />
  </svg>
);

export const IconHand: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.4v11.2M2.4 8h11.2" />
    <path d="M6.2 4.2 8 2.4l1.8 1.8M6.2 11.8 8 13.6l1.8-1.8M4.2 6.2 2.4 8l1.8 1.8M11.8 6.2 13.6 8l-1.8 1.8" />
  </svg>
);

export const IconBurst: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
    <path d="M8 2.2v2.3M8 11.5v2.3M2.2 8h2.3M11.5 8h2.3" />
    <path d="M3.9 3.9l1.6 1.6M10.5 10.5l1.6 1.6M12.1 3.9l-1.6 1.6M5.5 10.5l-1.6 1.6" />
  </svg>
);

export const IconConverge: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="8" cy="8" r="1.5" fill="currentColor" stroke="none" />
    <circle cx="8" cy="8" r="4.5" strokeDasharray="2.5 2.5" />
    <path d="M3 3l2.2 2.2M13 3l-2.2 2.2M3 13l2.2-2.2M13 13l-2.2-2.2" />
  </svg>
);

export const IconShuffle: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M2.4 5h2.2c1.4 0 2.3 1 3.4 3s2 3 3.4 3h2.2" />
    <path d="M2.4 11h2.2c1 0 1.8-.5 2.5-1.5" />
    <path d="M9.1 6.5C9.8 5.5 10.6 5 11.6 5h2" />
    <path d="M11.8 3.2 13.6 5l-1.8 1.8" />
    <path d="M11.8 9.2 13.6 11l-1.8 1.8" />
  </svg>
);

export const IconTerminal: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="2.2" y="3" width="11.6" height="10" rx="2" />
    <path d="M4.8 6.4 6.8 8 4.8 9.6" />
    <path d="M8.4 9.6h2.6" />
  </svg>
);

export const IconChevronDown: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M4.2 6.2 8 10l3.8-3.8" />
  </svg>
);

export const IconFilm: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="2.2" y="3" width="11.6" height="10" rx="1.8" />
    <path d="M5.2 3v10M10.8 3v10M2.2 6.3h3M10.8 6.3h3M2.2 9.7h3M10.8 9.7h3" />
  </svg>
);

export const IconClose: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M4.2 4.2 11.8 11.8M11.8 4.2 4.2 11.8" />
  </svg>
);

export const IconHeart: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 13.1 3.4 8.7a3 3 0 0 1 4.2-4.2L8 4.9l.4-.4a3 3 0 0 1 4.2 4.2L8 13.1Z" />
  </svg>
);

export const IconBulb: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M6.2 11.5h3.6M6.7 13.5h2.6" />
    <path d="M5.8 9.8c0-.9-.5-1.4-1-2.1a3.8 3.8 0 1 1 6.4 0c-.5.7-1 1.2-1 2.1H5.8Z" />
  </svg>
);

export const IconZap: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8.8 2.2 3.8 8.6h4l-.6 5.2 5-6.4h-4l.6-5.2Z" />
  </svg>
);

export const IconCheck: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M3.4 8.3 6.5 11.4 12.8 4.8" />
  </svg>
);

export const IconCopy: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="5.5" y="5.5" width="7.5" height="7.5" rx="1.4" />
    <path d="M10.5 5.5V4.2A1.2 1.2 0 0 0 9.3 3H4.2A1.2 1.2 0 0 0 3 4.2v5.1a1.2 1.2 0 0 0 1.2 1.2h1.3" />
  </svg>
);

export const IconTrash: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M3 4.5h10M6.2 4.5V3.2h3.6v1.3M4.6 4.5l.6 8.3a1 1 0 0 0 1 .9h3.6a1 1 0 0 0 1-.9l.6-8.3" />
  </svg>
);

export const IconImage: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <rect x="2.4" y="3" width="11.2" height="10" rx="1.8" />
    <circle cx="5.8" cy="6.2" r="1" fill="currentColor" stroke="none" />
    <path d="M2.8 11.2 6.2 8l2.5 2.4 1.8-1.6 3.1 2.4" />
  </svg>
);

export const IconCube: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <path d="M8 2.2 13 5v6l-5 2.8L3 11V5l5-2.8Z" />
    <path d="M3 5l5 2.8L13 5M8 7.8v6" />
  </svg>
);

export const IconSocket: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="5" cy="5" r="2.2" />
    <rect x="8.6" y="8.6" width="4.6" height="4.6" rx="1.2" />
    <path d="M6.6 6.6 8.8 8.8" />
  </svg>
);

export const IconGlobe: React.FC<IconProps> = ({ size = 14, color, style, className }) => (
  <svg {...baseProps(size, color, style, className)}>
    <circle cx="8" cy="8" r="5.6" />
    <ellipse cx="8" cy="8" rx="2.7" ry="5.6" />
    <path d="M2.6 8h10.8" />
  </svg>
);
