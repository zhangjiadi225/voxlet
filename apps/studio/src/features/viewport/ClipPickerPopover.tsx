import React, { useEffect, useRef } from 'react';
import { BORDER, COLORS, IconClose, IconFilm, SANS, useI18n } from '../../shared';

export interface ClipPickerItem {
  id: string;
  label: string;
  lengthLabel: string;
}

export interface ClipPickerPopoverProps {
  clips: ClipPickerItem[];
  activeClipId: string;
  open: boolean;
  onToggle: () => void;
  onClose: () => void;
  onSelectClip: (clipId: string) => void;
}

export const ClipPickerPopover: React.FC<ClipPickerPopoverProps> = ({
  clips,
  activeClipId,
  open,
  onClose,
  onSelectClip,
}) => {
  const { tr } = useI18n();
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (containerRef.current && target && !containerRef.current.contains(target)) {
        onClose();
      }
    };
    window.addEventListener('pointerdown', onPointerDown);
    return () => window.removeEventListener('pointerdown', onPointerDown);
  }, [open, onClose]);

  if (clips.length === 0 || !open) return null;

  return (
    <div
      ref={containerRef}
      role="dialog"
      aria-label={tr('Quick clip picker', '快速切换动作')}
      className="vx-glass-dock"
      style={{
        position: 'absolute',
        bottom: 66,
        left: '50%',
        transform: 'translateX(-50%)',
        zIndex: 30,
        width: 272,
        maxHeight: 280,
        display: 'flex',
        flexDirection: 'column',
        overflow: 'hidden',
        fontFamily: SANS,
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '8px 11px',
          borderBottom: BORDER,
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
          <IconFilm size={13} color={COLORS.accent} />
          <span style={{ fontSize: 11.5, fontWeight: 600, color: COLORS.textPrimary }}>
            {tr('Switch Clip', '切换动作')}
          </span>
          <span className="vx-num" style={{ fontSize: 10, color: COLORS.textTertiary }}>
            {clips.length}
          </span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
          <span className="vx-num" style={{ fontSize: 9.5, color: COLORS.textTertiary }}>
            ESC
          </span>
          <button
            type="button"
            aria-label={tr('Close clip picker', '关闭动作列表')}
            onClick={onClose}
            className="vx-btn-ghost"
            style={{
              width: 20,
              height: 20,
              borderRadius: 5,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              padding: 0,
              cursor: 'pointer',
            }}
          >
            <IconClose size={12} />
          </button>
        </div>
      </div>

      <div style={{ overflowY: 'auto', padding: 6, display: 'grid', gap: 4 }}>
        {clips.map((clip, idx) => {
          const selected = activeClipId === clip.id;
          return (
            <button
              key={clip.id}
              type="button"
              onClick={() => onSelectClip(clip.id)}
              className="vx-pill"
              data-active={selected ? 'true' : 'false'}
              style={{
                width: '100%',
                justifyContent: 'space-between',
                padding: '6px 9px',
                borderRadius: 7,
              }}
            >
              <span
                style={{
                  whiteSpace: 'nowrap',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  textAlign: 'left',
                }}
              >
                <span className="vx-num" style={{ opacity: 0.48, marginRight: 6 }}>
                  {String(idx).padStart(2, '0')}
                </span>
                {clip.label}
              </span>
              <span
                className="vx-num"
                style={{
                  fontSize: 10,
                  opacity: selected ? 0.9 : 0.55,
                  flexShrink: 0,
                  marginLeft: 8,
                }}
              >
                {clip.lengthLabel}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
};
