import React, { useMemo, useRef, useState } from 'react';
import type {
  VoxletAgentState,
  VoxletStoryboardEvent,
  VoxletStoryboardEventKind,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import { BORDER, MONO } from '../../shared';

export interface StoryboardAssetOption {
  id: string;
  title: string;
  bundleUrl?: string;
}

export interface StoryboardEditorProps {
  sequence: VoxletStoryboardSequence;
  playing: boolean;
  playheadMs: number;
  defaultActorId: string;
  availableClips: string[];
  availablePresets: string[];
  availableAssets: StoryboardAssetOption[];
  onChange: (next: VoxletStoryboardSequence) => void;
  onPlay: () => void;
  onStop: () => void;
}

type AddableEventKind =
  | 'play_clip'
  | 'cross_form_morph'
  | 'camera_preset'
  | 'night_blend'
  | 'pixel_upscale'
  | 'agent_state'
  | 'speech_bubble'
  | 'trigger_shatter'
  | 'trigger_implode';

const ADDABLE_KINDS: readonly { value: AddableEventKind; label: string; color: string }[] = [
  { value: 'play_clip', label: 'play_clip', color: '#38bdf8' },
  { value: 'cross_form_morph', label: 'cross_form_morph', color: '#e879f9' },
  { value: 'camera_preset', label: 'camera_preset', color: '#818cf8' },
  { value: 'night_blend', label: 'night_blend', color: '#fbbf24' },
  { value: 'pixel_upscale', label: 'pixel_upscale', color: '#a78bfa' },
  { value: 'agent_state', label: 'agent_state', color: '#34d399' },
  { value: 'speech_bubble', label: 'speech_bubble', color: '#f472b6' },
  { value: 'trigger_shatter', label: 'trigger_shatter', color: '#fb923c' },
  { value: 'trigger_implode', label: 'trigger_implode', color: '#60a5fa' },
];

type NleLaneId = 'motion' | 'morph' | 'camera' | 'look_fx' | 'agent';

const NLE_LANES: readonly { id: NleLaneId; label: string; accent: string }[] = [
  { id: 'motion', label: 'MOTION', accent: '#38bdf8' },
  { id: 'morph', label: 'MORPH', accent: '#e879f9' },
  { id: 'camera', label: 'CAMERA', accent: '#818cf8' },
  { id: 'look_fx', label: 'LOOK/FX', accent: '#fbbf24' },
  { id: 'agent', label: 'AGENT', accent: '#34d399' },
];

const MORPH_STYLE_OPTIONS: readonly { value: number; label: string }[] = [
  { value: 0, label: '0 · Flow' },
  { value: 1, label: '1 · Vortex' },
  { value: 2, label: '2 · Shatter-Reform' },
];

const AGENT_STATES: readonly VoxletAgentState[] = [
  'idle',
  'thinking',
  'coding',
  'talking',
  'celebrate',
  'error',
  'sleeping',
];

function laneForKind(kind: VoxletStoryboardEventKind['kind']): NleLaneId {
  switch (kind) {
    case 'play_clip':
      return 'motion';
    case 'cross_form_morph':
      return 'morph';
    case 'camera_preset':
      return 'camera';
    case 'night_blend':
    case 'pixel_upscale':
    case 'trigger_shatter':
    case 'trigger_implode':
    case 'set_shatter':
      return 'look_fx';
    case 'agent_state':
    case 'speech_bubble':
      return 'agent';
  }
}

function kindColor(kind: VoxletStoryboardEventKind['kind']): string {
  const found = ADDABLE_KINDS.find((k) => k.value === kind);
  return found?.color ?? '#94a3b8';
}

function summarizeEvent(ev: VoxletStoryboardEventKind): string {
  switch (ev.kind) {
    case 'play_clip':
      return `clip:${ev.clip_id}`;
    case 'camera_preset':
      return `cam:${ev.id}`;
    case 'night_blend':
      return `night:${Math.round(ev.value * 100)}%`;
    case 'pixel_upscale':
      return `grid:${ev.upscale}×`;
    case 'agent_state':
      return `state:${ev.state}`;
    case 'speech_bubble':
      return `say:"${ev.text.slice(0, 14)}"`;
    case 'trigger_shatter':
      return 'shatter';
    case 'trigger_implode':
      return 'implode';
    case 'set_shatter':
      return `shatter:${Math.round(ev.amount * 100)}%`;
    case 'cross_form_morph': {
      const styleLabel = ev.style === 1 ? 'vortex' : ev.style === 2 ? 'reform' : 'flow';
      const stem =
        ev.target_bundle_path
          .split('/')
          .pop()
          ?.replace(/\.vxc$/i, '') || 'target';
      return `morph:${stem.slice(0, 10)}·${styleLabel}`;
    }
  }
}

function buildDefaultEvent(
  kind: AddableEventKind,
  actorId: string,
  clips: string[],
  presets: string[],
  assets: StoryboardAssetOption[]
): VoxletStoryboardEventKind {
  switch (kind) {
    case 'play_clip':
      return { kind: 'play_clip', actor_id: actorId, clip_id: clips[0] ?? 'idle' };
    case 'cross_form_morph': {
      const target = assets.find((a) => a.bundleUrl) ?? assets[0];
      return {
        kind: 'cross_form_morph',
        target_bundle_path: target?.bundleUrl || target?.id || '',
        duration_ms: 850,
        style: 0,
      };
    }
    case 'camera_preset':
      return { kind: 'camera_preset', id: presets[0] ?? 'sprite_overview' };
    case 'night_blend':
      return { kind: 'night_blend', value: 1 };
    case 'pixel_upscale':
      return { kind: 'pixel_upscale', upscale: 2 };
    case 'agent_state':
      return { kind: 'agent_state', actor_id: actorId, state: 'talking' };
    case 'speech_bubble':
      return {
        kind: 'speech_bubble',
        actor_id: actorId,
        text: 'Hello from Voxlet!',
        emoji: '✨',
        duration_ms: 1800,
      };
    case 'trigger_shatter':
      return { kind: 'trigger_shatter' };
    case 'trigger_implode':
      return { kind: 'trigger_implode' };
  }
}

interface DragRetimeState {
  pointerId: number;
  eventRef: VoxletStoryboardEvent;
  origIdx: number;
  startClientX: number;
  startTimeMs: number;
  laneWidth: number;
  moved: boolean;
  currentTimeMs: number;
}

function sortEvents(events: VoxletStoryboardEvent[]): VoxletStoryboardEvent[] {
  return [...events].sort((a, b) => a.time_ms - b.time_ms);
}

export const StoryboardEditor: React.FC<StoryboardEditorProps> = ({
  sequence,
  playing,
  playheadMs,
  defaultActorId,
  availableClips,
  availablePresets,
  availableAssets,
  onChange,
  onPlay,
  onStop,
}) => {
  const [newKind, setNewKind] = useState<AddableEventKind>('play_clip');
  const [selectedIndex, setSelectedIndex] = useState<number>(0);
  const [ioNotice, setIoNotice] = useState<string | null>(null);
  const [dragPreview, setDragPreview] = useState<{ origIdx: number; timeMs: number } | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const laneTrackRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<DragRetimeState | null>(null);

  const sorted = useMemo(() => sortEvents(sequence.events), [sequence.events]);
  const safeDuration = Math.max(500, sequence.duration_ms || 4000);
  const clampedSelected =
    sorted.length > 0 ? Math.min(Math.max(0, selectedIndex), sorted.length - 1) : -1;
  const activeEvent = clampedSelected >= 0 ? sorted[clampedSelected] : null;

  const eventsByLane = useMemo(() => {
    const map: Record<NleLaneId, Array<{ item: VoxletStoryboardEvent; idx: number }>> = {
      motion: [],
      morph: [],
      camera: [],
      look_fx: [],
      agent: [],
    };
    sorted.forEach((item, idx) => {
      map[laneForKind(item.event.kind)].push({ item, idx });
    });
    return map;
  }, [sorted]);

  const updateEvents = (nextEvents: VoxletStoryboardEvent[], focusIdx?: number) => {
    const nextSorted = sortEvents(nextEvents);
    onChange({ ...sequence, events: nextSorted });
    if (focusIdx !== undefined) {
      setSelectedIndex(Math.max(0, Math.min(nextSorted.length - 1, focusIdx)));
    }
  };

  const handleAdd = () => {
    const timeMs = Math.min(safeDuration, Math.max(0, Math.round(playheadMs || 0)));
    const nextEv: VoxletStoryboardEvent = {
      time_ms: timeMs,
      event: buildDefaultEvent(
        newKind,
        defaultActorId,
        availableClips,
        availablePresets,
        availableAssets
      ),
    };
    const nextList = sortEvents([...sorted, nextEv]);
    const idx = nextList.indexOf(nextEv);
    onChange({ ...sequence, events: nextList });
    setSelectedIndex(idx >= 0 ? idx : nextList.length - 1);
  };

  const handlePatchEvent = (idx: number, patch: VoxletStoryboardEvent) => {
    const copy = sorted.map((ev, i) => (i === idx ? patch : ev));
    const reSorted = sortEvents(copy);
    const newIdx = reSorted.indexOf(patch);
    onChange({ ...sequence, events: reSorted });
    if (newIdx >= 0) setSelectedIndex(newIdx);
  };

  const handleDelete = (idx: number) => {
    const next = sorted.filter((_, i) => i !== idx);
    updateEvents(next, Math.max(0, idx - 1));
  };

  const handleExportJson = () => {
    const payload: VoxletStoryboardSequence = {
      ...sequence,
      events: sorted,
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${(sequence.id || 'storyboard').replace(/[^a-z0-9_-]+/gi, '_')}.storyboard.json`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1200);
    setIoNotice('Exported storyboard JSON');
    window.setTimeout(() => setIoNotice(null), 1800);
  };

  const handleImportFile = async (file: File) => {
    try {
      const text = await file.text();
      const parsed = JSON.parse(text) as Partial<VoxletStoryboardSequence>;
      if (!parsed || !Array.isArray(parsed.events)) {
        throw new Error('Missing events[] array');
      }
      const next: VoxletStoryboardSequence = {
        id: typeof parsed.id === 'string' && parsed.id ? parsed.id : sequence.id,
        title: typeof parsed.title === 'string' && parsed.title ? parsed.title : sequence.title,
        fps: typeof parsed.fps === 'number' && parsed.fps > 0 ? parsed.fps : sequence.fps,
        duration_ms:
          typeof parsed.duration_ms === 'number' && parsed.duration_ms >= 500
            ? parsed.duration_ms
            : sequence.duration_ms,
        aspect:
          parsed.aspect === 'landscape16x9' ||
          parsed.aspect === 'portrait9x16' ||
          parsed.aspect === 'square1x1' ||
          parsed.aspect === 'custom'
            ? parsed.aspect
            : sequence.aspect,
        transparent_bg: Boolean(parsed.transparent_bg),
        events: sortEvents(parsed.events),
      };
      onChange(next);
      setSelectedIndex(0);
      setIoNotice(`Loaded ${next.events.length} events`);
      window.setTimeout(() => setIoNotice(null), 2000);
    } catch (err) {
      setIoNotice(`Import error: ${(err as Error).message}`);
    }
  };

  const compactBtn: React.CSSProperties = {
    background: '#141a26',
    color: '#e2e8f0',
    border: BORDER,
    borderRadius: 3,
    padding: '3px 8px',
    fontSize: 10,
    fontFamily: MONO,
    cursor: 'pointer',
    whiteSpace: 'nowrap',
  };

  const compactInput: React.CSSProperties = {
    background: '#0b0e14',
    color: '#e2e8f0',
    border: BORDER,
    borderRadius: 3,
    padding: '3px 6px',
    fontSize: 10,
    fontFamily: MONO,
  };

  const playheadPct = Math.max(0, Math.min(100, (playheadMs / safeDuration) * 100));

  return (
    <div
      style={{
        flex: 1,
        minHeight: 0,
        display: 'grid',
        gridTemplateColumns: '1fr 330px',
        overflow: 'hidden',
        fontFamily: MONO,
        fontSize: 10.5,
      }}
    >
      {/* Left: Controls + Sorted Event Timeline Lanes */}
      <div
        style={{
          background: '#0b0e14',
          padding: '8px 12px',
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
          minWidth: 0,
          overflow: 'hidden',
        }}
      >
        {/* Action Bar */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 8,
            flexWrap: 'wrap',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            <button
              onClick={playing ? onStop : onPlay}
              style={{
                ...compactBtn,
                background: playing ? '#2d2218' : '#16304c',
                color: playing ? '#fbbf24' : '#7dd3fc',
                borderColor: playing ? '#784f22' : '#38bdf8',
                fontWeight: 600,
              }}
            >
              {playing ? '■ Stop' : '▶ Play Sequence'}
            </button>

            <select
              value={newKind}
              onChange={(e) => setNewKind(e.target.value as AddableEventKind)}
              style={{ ...compactInput, padding: '3px 6px' }}
            >
              {ADDABLE_KINDS.map((k) => (
                <option key={k.value} value={k.value}>
                  {k.label}
                </option>
              ))}
            </select>
            <button
              onClick={handleAdd}
              style={{
                ...compactBtn,
                color: '#7dd3fc',
                borderColor: '#28456e',
              }}
            >
              + Add Event
            </button>

            <span style={{ color: '#64748b', fontSize: 9.5, marginLeft: 4 }}>Dur(ms)</span>
            <input
              type="number"
              min={500}
              max={60000}
              step={250}
              value={sequence.duration_ms}
              onChange={(e) =>
                onChange({
                  ...sequence,
                  duration_ms: Math.max(500, Math.min(60000, Number(e.target.value) || 4000)),
                })
              }
              style={{ ...compactInput, width: 64 }}
            />
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            {ioNotice && <span style={{ fontSize: 9.5, color: '#7dd3fc' }}>{ioNotice}</span>}
            <input
              ref={fileInputRef}
              type="file"
              accept=".json,application/json"
              style={{ display: 'none' }}
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void handleImportFile(f);
                e.currentTarget.value = '';
              }}
            />
            <button style={compactBtn} onClick={() => fileInputRef.current?.click()}>
              Import JSON
            </button>
            <button style={compactBtn} onClick={handleExportJson}>
              Export JSON
            </button>
          </div>
        </div>

        {/* Time Ruler + 5 Multi-Track NLE Lanes with Pointer Drag-Retime */}
        <div
          style={{
            position: 'relative',
            flex: 1,
            minHeight: 96,
            background: '#111620',
            border: BORDER,
            borderRadius: 4,
            overflowY: 'auto',
            overflowX: 'hidden',
            display: 'flex',
            flexDirection: 'column',
          }}
        >
          {/* Ruler Header Row */}
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: '68px 1fr',
              height: 18,
              borderBottom: BORDER,
              background: '#0e131d',
              fontSize: 8.5,
              color: '#64748b',
              flexShrink: 0,
            }}
          >
            <div
              style={{
                borderRight: BORDER,
                padding: '0 6px',
                display: 'flex',
                alignItems: 'center',
                fontSize: 8,
                letterSpacing: '0.06em',
                color: '#475569',
              }}
            >
              TRACK
            </div>
            <div
              ref={laneTrackRef}
              style={{
                position: 'relative',
                height: '100%',
                margin: '0 8px',
              }}
            >
              {[0, 0.25, 0.5, 0.75, 1].map((frac) => (
                <span
                  key={frac}
                  style={{
                    position: 'absolute',
                    left: `${frac * 100}%`,
                    transform:
                      frac === 1 ? 'translateX(-100%)' : frac === 0 ? 'none' : 'translateX(-50%)',
                    top: 3,
                  }}
                >
                  {((safeDuration * frac) / 1000).toFixed(1)}s
                </span>
              ))}
            </div>
          </div>

          {/* 5 Horizontal NLE Lanes */}
          <div style={{ position: 'relative', flex: 1, display: 'flex', flexDirection: 'column' }}>
            {NLE_LANES.map((lane, laneIndex) => {
              const laneEvents = eventsByLane[lane.id];
              return (
                <div
                  key={lane.id}
                  style={{
                    display: 'grid',
                    gridTemplateColumns: '68px 1fr',
                    minHeight: 24,
                    flex: 1,
                    borderBottom: laneIndex < NLE_LANES.length - 1 ? '1px solid #1a2333' : 'none',
                    background: laneIndex % 2 === 0 ? '#0d121b' : '#101622',
                  }}
                >
                  {/* Lane Label Gutter */}
                  <div
                    style={{
                      borderRight: BORDER,
                      borderLeft: `2px solid ${lane.accent}`,
                      padding: '0 5px',
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      fontSize: 8.5,
                      fontWeight: 600,
                      letterSpacing: '0.04em',
                      color: laneEvents.length > 0 ? '#cbd5e1' : '#475569',
                      background: '#0e131d',
                    }}
                  >
                    <span>{lane.label}</span>
                    {laneEvents.length > 0 && (
                      <span style={{ fontSize: 8, color: lane.accent }}>{laneEvents.length}</span>
                    )}
                  </div>

                  {/* Lane Cue Track */}
                  <div
                    style={{
                      position: 'relative',
                      margin: '0 8px',
                      minHeight: 23,
                    }}
                  >
                    {[0.25, 0.5, 0.75].map((frac) => (
                      <div
                        key={frac}
                        style={{
                          position: 'absolute',
                          left: `${frac * 100}%`,
                          top: 0,
                          bottom: 0,
                          width: 1,
                          background: 'rgba(51, 65, 85, 0.25)',
                          pointerEvents: 'none',
                        }}
                      />
                    ))}

                    {laneEvents.map(({ item, idx }) => {
                      const isDraggingThis = dragPreview?.origIdx === idx;
                      const displayMs = isDraggingThis ? dragPreview.timeMs : item.time_ms;
                      const pct = Math.max(0, Math.min(88, (displayMs / safeDuration) * 100));
                      const color = kindColor(item.event.kind);
                      const selected = idx === clampedSelected;
                      return (
                        <button
                          key={`${idx}-${item.time_ms}-${item.event.kind}`}
                          type="button"
                          onPointerDown={(e) => {
                            if (e.button !== 0) return;
                            e.stopPropagation();
                            e.currentTarget.setPointerCapture(e.pointerId);
                            const laneWidth =
                              laneTrackRef.current?.getBoundingClientRect().width ?? 320;
                            dragRef.current = {
                              pointerId: e.pointerId,
                              eventRef: item,
                              origIdx: idx,
                              startClientX: e.clientX,
                              startTimeMs: item.time_ms,
                              laneWidth,
                              moved: false,
                              currentTimeMs: item.time_ms,
                            };
                          }}
                          onPointerMove={(e) => {
                            const drag = dragRef.current;
                            if (!drag || drag.origIdx !== idx || drag.pointerId !== e.pointerId) {
                              return;
                            }
                            const dx = e.clientX - drag.startClientX;
                            if (!drag.moved && Math.abs(dx) < 3) return;
                            drag.moved = true;
                            const rawMs =
                              drag.startTimeMs +
                              (dx / Math.max(drag.laneWidth, 40)) * safeDuration;
                            const snappedMs = Math.max(
                              0,
                              Math.min(safeDuration, Math.round(rawMs / 50) * 50)
                            );
                            drag.currentTimeMs = snappedMs;
                            setDragPreview({ origIdx: idx, timeMs: snappedMs });
                          }}
                          onPointerUp={(e) => {
                            const drag = dragRef.current;
                            if (!drag || drag.origIdx !== idx || drag.pointerId !== e.pointerId) {
                              return;
                            }
                            if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                              e.currentTarget.releasePointerCapture(e.pointerId);
                            }
                            dragRef.current = null;
                            setDragPreview(null);
                            if (drag.moved && drag.currentTimeMs !== drag.startTimeMs) {
                              handlePatchEvent(drag.origIdx, {
                                ...drag.eventRef,
                                time_ms: drag.currentTimeMs,
                              });
                            } else {
                              setSelectedIndex(drag.origIdx);
                            }
                          }}
                          onPointerCancel={(e) => {
                            const drag = dragRef.current;
                            if (!drag || drag.origIdx !== idx) return;
                            if (e.currentTarget.hasPointerCapture(e.pointerId)) {
                              e.currentTarget.releasePointerCapture(e.pointerId);
                            }
                            dragRef.current = null;
                            setDragPreview(null);
                          }}
                          title={`${displayMs}ms · ${summarizeEvent(item.event)} (drag horizontally to retime)`}
                          style={{
                            position: 'absolute',
                            left: `${pct}%`,
                            top: 2,
                            height: 19,
                            background: isDraggingThis
                              ? '#1e3a5f'
                              : selected
                                ? '#172740'
                                : '#141a26',
                            color: '#e2e8f0',
                            border: `1px solid ${selected || isDraggingThis ? '#38bdf8' : color}`,
                            borderRadius: 3,
                            padding: '0 6px',
                            fontSize: 9,
                            fontFamily: MONO,
                            cursor: isDraggingThis ? 'grabbing' : 'grab',
                            whiteSpace: 'nowrap',
                            display: 'inline-flex',
                            alignItems: 'center',
                            gap: 4,
                            maxWidth: 165,
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            zIndex: isDraggingThis ? 9 : selected ? 5 : 2,
                            boxShadow: isDraggingThis
                              ? '0 0 0 1px rgba(56, 189, 248, 0.55)'
                              : 'none',
                            touchAction: 'none',
                          }}
                        >
                          <span
                            style={{
                              width: 5,
                              height: 5,
                              borderRadius: '50%',
                              background: color,
                              flexShrink: 0,
                            }}
                          />
                          <span style={{ color: '#94a3b8' }}>
                            {(displayMs / 1000).toFixed(isDraggingThis ? 2 : 1)}s
                          </span>
                          <span>{summarizeEvent(item.event)}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              );
            })}

            {/* Continuous Playhead Overlay Across All 5 Lanes */}
            <div
              style={{
                position: 'absolute',
                top: 0,
                bottom: 0,
                left: 76,
                right: 8,
                pointerEvents: 'none',
                zIndex: 6,
              }}
            >
              <div
                style={{
                  position: 'absolute',
                  top: -18,
                  bottom: 0,
                  left: `${playheadPct}%`,
                  width: 1.5,
                  background: '#38bdf8',
                }}
              />
            </div>
          </div>
        </div>
      </div>

      {/* Right: Inline Event Inspector */}
      <div
        style={{
          borderLeft: BORDER,
          background: '#111620',
          padding: '8px 12px',
          display: 'flex',
          flexDirection: 'column',
          gap: 7,
          minHeight: 0,
          overflowY: 'auto',
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
          }}
        >
          <span style={{ fontSize: 10, color: '#94a3b8', letterSpacing: '0.07em', textTransform: 'uppercase' }}>
            {activeEvent ? `CUE #${clampedSelected + 1} · ${activeEvent.event.kind}` : 'EVENT INSPECTOR'}
          </span>
          {activeEvent && (
            <button
              onClick={() => handleDelete(clampedSelected)}
              style={{
                ...compactBtn,
                padding: '2px 6px',
                color: '#fca5a5',
                borderColor: '#7f1d1d',
                background: '#2a161a',
              }}
            >
              Delete
            </button>
          )}
        </div>

        {!activeEvent ? (
          <div style={{ fontSize: 10, color: '#64748b', lineHeight: 1.5 }}>
            Select an event pill on the director track to edit its timestamp and payload, or export JSON for{' '}
            <span style={{ color: '#7dd3fc' }}>voxlet render-video --storyboard</span>.
          </div>
        ) : (
          <div style={{ display: 'grid', gap: 7 }}>
            <label style={{ display: 'grid', gap: 3 }}>
              <span style={{ fontSize: 9.5, color: '#94a3b8' }}>TIMESTAMP (MS)</span>
              <input
                type="number"
                min={0}
                max={safeDuration}
                step={50}
                value={activeEvent.time_ms}
                onChange={(e) =>
                  handlePatchEvent(clampedSelected, {
                    ...activeEvent,
                    time_ms: Math.max(0, Math.min(safeDuration, Number(e.target.value) || 0)),
                  })
                }
                style={compactInput}
              />
            </label>

            {activeEvent.event.kind === 'play_clip' && (
              <>
                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>ACTOR ID</span>
                  <input
                    value={activeEvent.event.actor_id}
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: { ...activeEvent.event, actor_id: e.target.value } as VoxletStoryboardEventKind,
                      })
                    }
                    style={compactInput}
                  />
                </label>
                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>CLIP ID</span>
                  <select
                    value={activeEvent.event.clip_id}
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: { ...activeEvent.event, clip_id: e.target.value } as VoxletStoryboardEventKind,
                      })
                    }
                    style={compactInput}
                  >
                    {Array.from(new Set([activeEvent.event.clip_id, ...availableClips])).map((c) => (
                      <option key={c} value={c}>
                        {c}
                      </option>
                    ))}
                  </select>
                </label>
              </>
            )}

            {activeEvent.event.kind === 'camera_preset' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 9.5, color: '#94a3b8' }}>CAMERA PRESET</span>
                <select
                  value={activeEvent.event.id}
                  onChange={(e) =>
                    handlePatchEvent(clampedSelected, {
                      ...activeEvent,
                      event: { kind: 'camera_preset', id: e.target.value },
                    })
                  }
                  style={compactInput}
                >
                  {Array.from(new Set([activeEvent.event.id, ...availablePresets])).map((p) => (
                    <option key={p} value={p}>
                      {p}
                    </option>
                  ))}
                </select>
              </label>
            )}

            {activeEvent.event.kind === 'night_blend' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 9.5, color: '#94a3b8' }}>
                  NIGHT BLEND ({Math.round(activeEvent.event.value * 100)}%)
                </span>
                <input
                  type="range"
                  min={0}
                  max={1}
                  step={0.05}
                  value={activeEvent.event.value}
                  onChange={(e) =>
                    handlePatchEvent(clampedSelected, {
                      ...activeEvent,
                      event: { kind: 'night_blend', value: Number(e.target.value) },
                    })
                  }
                />
              </label>
            )}

            {activeEvent.event.kind === 'pixel_upscale' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 9.5, color: '#94a3b8' }}>
                  PIXEL UPSCALE ({activeEvent.event.upscale}×)
                </span>
                <input
                  type="range"
                  min={1}
                  max={6}
                  step={1}
                  value={activeEvent.event.upscale}
                  onChange={(e) =>
                    handlePatchEvent(clampedSelected, {
                      ...activeEvent,
                      event: { kind: 'pixel_upscale', upscale: Number(e.target.value) },
                    })
                  }
                />
              </label>
            )}

            {activeEvent.event.kind === 'agent_state' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 9.5, color: '#94a3b8' }}>AGENT STATE</span>
                <select
                  value={activeEvent.event.state}
                  onChange={(e) =>
                    handlePatchEvent(clampedSelected, {
                      ...activeEvent,
                      event: {
                        kind: 'agent_state',
                        actor_id:
                          activeEvent.event.kind === 'agent_state'
                            ? activeEvent.event.actor_id
                            : defaultActorId,
                        state: e.target.value as VoxletAgentState,
                      },
                    })
                  }
                  style={compactInput}
                >
                  {AGENT_STATES.map((st) => (
                    <option key={st} value={st}>
                      {st}
                    </option>
                  ))}
                </select>
              </label>
            )}

            {activeEvent.event.kind === 'speech_bubble' && (
              <>
                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>TEXT</span>
                  <input
                    value={activeEvent.event.text}
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: {
                          ...activeEvent.event,
                          text: e.target.value,
                        } as VoxletStoryboardEventKind,
                      })
                    }
                    style={compactInput}
                  />
                </label>
                <div style={{ display: 'grid', gridTemplateColumns: '64px 1fr', gap: 6 }}>
                  <label style={{ display: 'grid', gap: 3 }}>
                    <span style={{ fontSize: 9.5, color: '#94a3b8' }}>EMOJI</span>
                    <input
                      value={activeEvent.event.emoji ?? ''}
                      onChange={(e) =>
                        handlePatchEvent(clampedSelected, {
                          ...activeEvent,
                          event: {
                            ...activeEvent.event,
                            emoji: e.target.value || null,
                          } as VoxletStoryboardEventKind,
                        })
                      }
                      style={compactInput}
                    />
                  </label>
                  <label style={{ display: 'grid', gap: 3 }}>
                    <span style={{ fontSize: 9.5, color: '#94a3b8' }}>DURATION (MS)</span>
                    <input
                      type="number"
                      min={400}
                      max={10000}
                      step={200}
                      value={activeEvent.event.duration_ms}
                      onChange={(e) =>
                        handlePatchEvent(clampedSelected, {
                          ...activeEvent,
                          event: {
                            ...activeEvent.event,
                            duration_ms: Math.max(400, Number(e.target.value) || 1800),
                          } as VoxletStoryboardEventKind,
                        })
                      }
                      style={compactInput}
                    />
                  </label>
                </div>
              </>
            )}

            {activeEvent.event.kind === 'cross_form_morph' && (
              <>
                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>TARGET ASSET / BUNDLE</span>
                  <select
                    value={activeEvent.event.target_bundle_path}
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: {
                          ...activeEvent.event,
                          target_bundle_path: e.target.value,
                        } as VoxletStoryboardEventKind,
                      })
                    }
                    style={compactInput}
                  >
                    {!availableAssets.some(
                      (a) =>
                        (a.bundleUrl || a.id) ===
                        (activeEvent.event.kind === 'cross_form_morph'
                          ? activeEvent.event.target_bundle_path
                          : '')
                    ) && (
                      <option value={activeEvent.event.target_bundle_path}>
                        {activeEvent.event.target_bundle_path || '(custom path)'}
                      </option>
                    )}
                    {availableAssets.map((a) => {
                      const val = a.bundleUrl || a.id;
                      return (
                        <option key={a.id} value={val}>
                          {a.title}
                        </option>
                      );
                    })}
                  </select>
                </label>

                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>BUNDLE PATH / ID</span>
                  <input
                    value={activeEvent.event.target_bundle_path}
                    placeholder="bundle.vxc or asset id"
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: {
                          ...activeEvent.event,
                          target_bundle_path: e.target.value,
                        } as VoxletStoryboardEventKind,
                      })
                    }
                    style={compactInput}
                  />
                </label>

                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>DURATION (MS)</span>
                  <input
                    type="number"
                    min={100}
                    max={5000}
                    step={50}
                    value={activeEvent.event.duration_ms}
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: {
                          ...activeEvent.event,
                          duration_ms: Math.max(100, Math.min(5000, Number(e.target.value) || 850)),
                        } as VoxletStoryboardEventKind,
                      })
                    }
                    style={compactInput}
                  />
                </label>

                <div style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 9.5, color: '#94a3b8' }}>MORPH STYLE</span>
                  <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                    {MORPH_STYLE_OPTIONS.map((opt) => {
                      const active =
                        activeEvent.event.kind === 'cross_form_morph' &&
                        activeEvent.event.style === opt.value;
                      return (
                        <button
                          key={opt.value}
                          type="button"
                          onClick={() =>
                            handlePatchEvent(clampedSelected, {
                              ...activeEvent,
                              event: {
                                ...activeEvent.event,
                                style: opt.value,
                              } as VoxletStoryboardEventKind,
                            })
                          }
                          style={{
                            ...compactBtn,
                            padding: '3px 4px',
                            fontSize: 9,
                            background: active ? '#2b1636' : '#141a26',
                            color: active ? '#f0abfc' : '#94a3b8',
                            borderColor: active ? '#e879f9' : '#232d3f',
                          }}
                        >
                          {opt.label}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </>
            )}

            {(activeEvent.event.kind === 'trigger_shatter' ||
              activeEvent.event.kind === 'trigger_implode') && (
              <div style={{ fontSize: 9.5, color: '#94a3b8' }}>
                One-shot GPU pixel deformer pulse triggered at {activeEvent.time_ms} ms.
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
