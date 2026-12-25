import React, { useEffect, useRef } from 'react';
import { BORDER, MONO } from '../../shared';

export interface ClipPickerItem {
  id: string;
  label: string;
  frames: number;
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
  onToggle,
  onClose,
  onSelectClip,
}) => {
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

  if (clips.length === 0) return null;

  return (
    <div
      ref={containerRef}
      style={{ position: 'absolute', bottom: 10, right: 10, zIndex: 30 }}
    >
      {open && (
        <div
          role="dialog"
          aria-label="Action clips picker"
          style={{
            position: 'absolute',
            bottom: 34,
            right: 0,
            width: 256,
            maxHeight: 300,
            background: 'rgba(15, 21, 32, 0.96)',
            backdropFilter: 'blur(10px)',
            border: '1px solid #334a6b',
            borderRadius: 6,
            boxShadow: '0 14px 36px rgba(0, 0, 0, 0.58)',
            display: 'flex',
            flexDirection: 'column',
            overflow: 'hidden',
          }}
        >
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: '7px 10px',
              borderBottom: BORDER,
              fontFamily: MONO,
              fontSize: 10,
              color: '#94a3b8',
              flexShrink: 0,
            }}
          >
            <span style={{ fontWeight: 600, letterSpacing: '0.07em', color: '#cbd5e1' }}>
              ACTION CLIPS ({clips.length})
            </span>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <span style={{ fontSize: 9, color: '#475569' }}>ESC</span>
              <button
                aria-label="Close clips panel"
                onClick={onClose}
                style={{
                  background: 'transparent',
                  border: 'none',
                  color: '#64748b',
                  fontSize: 13,
                  lineHeight: 1,
                  cursor: 'pointer',
                  padding: 0,
                }}
              >
                ×
              </button>
            </div>
          </div>
          <div style={{ overflowY: 'auto', padding: 6, display: 'grid', gap: 4 }}>
            {clips.map((clip, idx) => {
              const selected = activeClipId === clip.id;
              return (
                <button
                  key={clip.id}
                  onClick={() => onSelectClip(clip.id)}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    width: '100%',
                    padding: '6px 8px',
                    background: selected ? '#172740' : '#141a26',
                    color: selected ? '#e0f2fe' : '#cbd5e1',
                    border: `1px solid ${selected ? '#38bdf8' : '#232d3f'}`,
                    borderRadius: 4,
                    fontSize: 10.5,
                    fontFamily: MONO,
                    cursor: 'pointer',
                    textAlign: 'left',
                  }}
                >
                  <span style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                    <span style={{ color: '#475569', marginRight: 5 }}>
                      {String(idx).padStart(2, '0')}
                    </span>
                    {clip.label}
                  </span>
                  <span
                    style={{
                      color: selected ? '#38bdf8' : '#475569',
                      fontSize: 9.5,
                      flexShrink: 0,
                      marginLeft: 6,
                    }}
                  >
                    {clip.frames}f
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      <button
        aria-expanded={open}
        onClick={onToggle}
        title="Switch action clip (C)"
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 6,
          background: open ? 'rgba(22, 48, 76, 0.96)' : 'rgba(11, 14, 20, 0.86)',
          color: open ? '#e0f2fe' : '#cbd5e1',
          border: `1px solid ${open ? '#38bdf8' : '#334a6b'}`,
          borderRadius: 4,
          padding: '5px 10px',
          fontSize: 10.5,
          fontFamily: MONO,
          cursor: 'pointer',
          boxShadow: '0 4px 16px rgba(0, 0, 0, 0.42)',
        }}
      >
        <span style={{ color: '#38bdf8', fontSize: 9 }}>▶</span>
        <span>
          Clips · <strong style={{ color: '#f1f5f9' }}>{activeClipId}</strong> ({clips.length})
        </span>
        <span style={{ fontSize: 9, color: '#94a3b8' }}>{open ? '▴' : '▾'}</span>
      </button>
    </div>
  );
};
