import React, { useMemo, useRef, useState } from 'react';
import type {
  VoxletSocketMeta,
  VoxletStoryboardEvent,
  VoxletStoryboardEventKind,
  VoxletStoryboardSequence,
} from '@voxlet/web';
import {
  BORDER,
  COLORS,
  IconDownload,
  IconPlay,
  IconPlus,
  IconStop,
  IconTrash,
  IconUpload,
  SANS,
  useI18n,
} from '../../shared';
import { StoryboardFields } from './StoryboardFields';
import {
  EVENT_TYPES,
  buildDefaultEvent,
  isStoryboardEvent,
  lastStoryboardSampleMs,
  type EventKind,
  type LaneId,
  type StoryboardAssetOption,
} from './storyboardEvents';

export interface StoryboardEditorProps {
  sequence: VoxletStoryboardSequence;
  playing: boolean;
  playbackError: string | null;
  playheadMs: number;
  defaultActorId: string;
  availableClips: string[];
  availablePresets: string[];
  availableAssets: StoryboardAssetOption[];
  sockets: VoxletSocketMeta[];
  onChange: (next: VoxletStoryboardSequence, imported?: boolean) => void;
  onPlay: () => void;
  onStop: () => void;
}

const NLE_LANES: readonly { id: LaneId; label: string; labelZh: string; accent: string }[] = [
  { id: 'motion', label: 'MOTION', labelZh: '动作', accent: '#0A84FF' },
  { id: 'morph', label: 'MORPH', labelZh: '变形', accent: '#BF5AF2' },
  { id: 'camera', label: 'CAMERA', labelZh: '镜头', accent: '#5E5CE6' },
  { id: 'look_fx', label: 'LOOK/FX', labelZh: '光影特效', accent: '#FF9F0A' },
  { id: 'agent', label: 'AGENT', labelZh: '智能体', accent: '#30D158' },
];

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
    case 'set_socket_part':
      return `equip:${ev.socket_id}=${ev.part_id ?? 'none'}`;
    case 'spawn_particle_burst':
      return `burst:${ev.count}`;
    case 'set_particle_emitter':
      return ev.enabled ? `emit:${Math.round(ev.rate)}/s` : 'emit:off';
    case 'set_render_style':
      return ev.transparent_bg ? 'style:alpha' : 'style:opaque';
    case 'set_emotion':
      return `mood:${ev.emotion}`;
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
  playbackError,
  playheadMs,
  defaultActorId,
  availableClips,
  availablePresets,
  availableAssets,
  sockets,
  onChange,
  onPlay,
  onStop,
}) => {
  const { lang, tr } = useI18n();
  const [newKind, setNewKind] = useState<EventKind>('play_clip');
  const [selectedIndex, setSelectedIndex] = useState<number>(0);
  const [ioNotice, setIoNotice] = useState<string | null>(null);
  const [dragPreview, setDragPreview] = useState<{ origIdx: number; timeMs: number } | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const laneTrackRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<DragRetimeState | null>(null);

  const sorted = useMemo(() => sortEvents(sequence.events), [sequence.events]);
  const safeDuration = Math.max(500, sequence.duration_ms || 4000);
  const lastSampleMs = lastStoryboardSampleMs(safeDuration, sequence.fps);
  const eventTime = (ms: number) => Math.max(0, Math.min(lastSampleMs, Math.round(ms) || 0));
  // Keep out-of-range events intact when importing a project or shortening its duration.
  const firstLate = sorted.findIndex(item => item.time_ms > lastSampleMs);
  const lateCount = firstLate < 0 ? 0 : sorted.length - firstLate;
  const clampedSelected =
    sorted.length > 0 ? Math.min(Math.max(0, selectedIndex), sorted.length - 1) : -1;
  const activeEvent = clampedSelected >= 0 ? sorted[clampedSelected] : null;

  const eventsByLane = useMemo(() => {
    const map: Record<LaneId, Array<{ item: VoxletStoryboardEvent; idx: number }>> = {
      motion: [],
      morph: [],
      camera: [],
      look_fx: [],
      agent: [],
    };
    sorted.forEach((item, idx) => {
      map[EVENT_TYPES[item.event.kind].lane].push({ item, idx });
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

  const newEvent = buildDefaultEvent(
    newKind, defaultActorId, availableClips, availablePresets, availableAssets, sockets
  );
  const handleAdd = () => {
    if (!newEvent) return;
    const timeMs = eventTime(playheadMs);
    const nextEv: VoxletStoryboardEvent = { time_ms: timeMs, event: newEvent };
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
    setIoNotice(tr('Exported storyboard JSON', '已导出分镜 JSON'));
    window.setTimeout(() => setIoNotice(null), 1800);
  };

  const handleImportFile = async (file: File) => {
    try {
      const text = await file.text();
      const parsed = JSON.parse(text) as Partial<VoxletStoryboardSequence>;
      if (!parsed || !Array.isArray(parsed.events)) {
        throw new Error('Missing events[] array');
      }
      const invalid = parsed.events.findIndex((item) => !isStoryboardEvent(item));
      if (invalid !== -1) {
        throw new Error(tr(`Invalid event #${invalid + 1}`, `第 ${invalid + 1} 条事件无效`));
      }
      const next: VoxletStoryboardSequence = {
        id: typeof parsed.id === 'string' && parsed.id ? parsed.id : sequence.id,
        title: typeof parsed.title === 'string' && parsed.title ? parsed.title : sequence.title,
        fps: typeof parsed.fps === 'number' && Number.isInteger(parsed.fps) && parsed.fps > 0 ? parsed.fps : sequence.fps,
        duration_ms:
          typeof parsed.duration_ms === 'number' && Number.isSafeInteger(parsed.duration_ms) && parsed.duration_ms >= 500
            ? parsed.duration_ms
            : sequence.duration_ms,
        aspect:
          parsed.aspect === 'landscape16x9' ||
          parsed.aspect === 'portrait9x16' ||
          parsed.aspect === 'square1x1' ||
          parsed.aspect === 'custom'
            ? parsed.aspect
            : sequence.aspect,
        transparent_bg: parsed.transparent_bg === true,
        events: sortEvents(parsed.events),
      };
      onStop();
      onChange(next, true);
      setSelectedIndex(0);
      setIoNotice(
        tr(`Imported ${next.events.length} storyboard events`, `已导入 ${next.events.length} 条分镜事件`)
      );
      window.setTimeout(() => setIoNotice(null), 2000);
    } catch (err) {
      setIoNotice(tr(`Import failed: ${(err as Error).message}`, `导入失败：${(err as Error).message}`));
    }
  };

  const playheadPct = Math.max(0, Math.min(100, (playheadMs / safeDuration) * 100));

  return (
    <div
      style={{
        flex: 1,
        minHeight: 0,
        display: 'grid',
        gridTemplateColumns: '1fr 316px',
        overflow: 'hidden',
        fontFamily: SANS,
        fontSize: 11,
      }}
    >
      {/* Left: Controls + 5-Lane NLE Track */}
      <div
        style={{
          background: COLORS.bgApp,
          padding: '6px 12px 8px',
          display: 'flex',
          flexDirection: 'column',
          gap: 6,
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
            flexShrink: 0,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            <button
              type="button"
              className={playing ? 'vx-btn vx-btn-danger' : 'vx-btn vx-btn-primary'}
              onClick={() => playing ? onStop() : onPlay()}
              style={{ padding: '4px 9px', fontSize: 11 }}
            >
              {playing ? <IconStop size={11} /> : <IconPlay size={11} />}
              <span>{playing ? tr('Stop', '停止') : tr('Play', '播放')}</span>
            </button>

            <select
              aria-label={tr('Event type', '事件类型')}
              value={newKind}
              onChange={(e) => setNewKind(e.target.value as EventKind)}
              className="vx-input"
              style={{ padding: '3px 7px', fontSize: 11 }}
            >
              {Object.entries(EVENT_TYPES).map(([kind, spec]) => (
                <option key={kind} value={kind}>
                  {tr(spec.label, spec.labelZh)}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="vx-btn"
              onClick={handleAdd}
              disabled={!newEvent}
              style={{ padding: '4px 8px', fontSize: 11 }}
            >
              <IconPlus size={12} />
              <span>{tr('Add Event', '添加事件')}</span>
            </button>

            {!newEvent && (
              <span role="status" style={{ color: COLORS.amber }}>
                {newKind === 'set_socket_part'
                  ? tr('Select an actor with sockets.', '请选择带挂点的角色。')
                  : newKind === 'camera_preset'
                    ? tr('No camera presets.', '当前无镜头预设。')
                    : tr('No scene bundles.', '当前无场景包。')}
              </span>
            )}

            <span style={{ color: COLORS.textTertiary, fontSize: 10.5, marginLeft: 4 }}>
              {tr('Duration', '总时长')}
            </span>
            <input
              type="number"
              className="vx-input vx-num"
              min={500}
              max={60000}
              step={250}
              value={sequence.duration_ms}
              onChange={(e) =>
                onChange({
                  ...sequence,
                  duration_ms: Math.max(500, Math.min(60000, Math.round(Number(e.target.value)) || 4000)),
                })
              }
              style={{ width: 68, padding: '3px 6px', fontSize: 11 }}
            />
            <span className="vx-num" style={{ color: COLORS.textTertiary, fontSize: 10 }}>
              ms
            </span>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            {(ioNotice || playbackError) && (
              <span role="status" title={ioNotice || playbackError || undefined} style={{
                fontSize: 10.5, color: ioNotice ? '#82c4ff' : COLORS.amber,
                maxWidth: 230, whiteSpace: 'nowrap', textOverflow: 'ellipsis', overflow: 'hidden',
              }}>
                {ioNotice || playbackError}
              </span>
            )}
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
            <button
              type="button"
              className="vx-btn"
              onClick={() => fileInputRef.current?.click()}
              style={{ padding: '4px 8px', fontSize: 10.5 }}
            >
              <IconUpload size={11} color={COLORS.textSecondary} />
              <span>{tr('Import JSON', '导入 JSON')}</span>
            </button>
            <button
              type="button"
              className="vx-btn"
              onClick={handleExportJson}
              style={{ padding: '4px 8px', fontSize: 10.5 }}
            >
              <IconDownload size={11} color={COLORS.textSecondary} />
              <span>{tr('Export JSON', '导出 JSON')}</span>
            </button>
          </div>
        </div>

        {/* Time Ruler + 5 Multi-Track NLE Lanes */}
        <div
          style={{
            position: 'relative',
            flex: 1,
            minHeight: 72,
            background: COLORS.bgPanel,
            border: BORDER,
            borderRadius: 8,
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
              gridTemplateColumns: '70px 1fr',
              height: 18,
              borderBottom: BORDER,
              background: COLORS.bgPanelSubtle,
              fontSize: 9,
              color: COLORS.textTertiary,
              flexShrink: 0,
            }}
          >
            <div
              style={{
                borderRight: BORDER,
                padding: '0 7px',
                display: 'flex',
                alignItems: 'center',
                fontSize: 9,
                fontWeight: 600,
                color: COLORS.textTertiary,
              }}
            >
              {tr('Tracks', '轨道')}
            </div>
            <div
              ref={laneTrackRef}
              className="vx-num"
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
                    gridTemplateColumns: '70px 1fr',
                    minHeight: 22,
                    flex: 1,
                    borderBottom:
                      laneIndex < NLE_LANES.length - 1 ? '1px solid rgba(255,255,255,0.05)' : 'none',
                    background: laneIndex % 2 === 0 ? '#121316' : '#16171a',
                  }}
                >
                  {/* Lane Label Gutter */}
                  <div
                    style={{
                      borderRight: BORDER,
                      borderLeft: `2px solid ${lane.accent}`,
                      padding: '0 6px',
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      fontSize: 8.5,
                      fontWeight: 600,
                      letterSpacing: '0.04em',
                      color: laneEvents.length > 0 ? COLORS.textSecondary : COLORS.textTertiary,
                      background: COLORS.bgPanelSubtle,
                    }}
                  >
                    <span>{lang === 'zh' ? lane.labelZh : lane.label}</span>
                    {laneEvents.length > 0 && (
                      <span className="vx-num" style={{ fontSize: 8.5, color: lane.accent }}>
                        {laneEvents.length}
                      </span>
                    )}
                  </div>

                  {/* Lane Cue Track */}
                  <div style={{ position: 'relative', margin: '0 8px', minHeight: 21 }}>
                    {[0.25, 0.5, 0.75].map((frac) => (
                      <div
                        key={frac}
                        style={{
                          position: 'absolute',
                          left: `${frac * 100}%`,
                          top: 0,
                          bottom: 0,
                          width: 1,
                          background: 'rgba(255, 255, 255, 0.04)',
                          pointerEvents: 'none',
                        }}
                      />
                    ))}

                    {laneEvents.map(({ item, idx }) => {
                      const isDraggingThis = dragPreview?.origIdx === idx;
                      const displayMs = isDraggingThis ? dragPreview.timeMs : item.time_ms;
                      const pct = Math.max(0, Math.min(88, (displayMs / safeDuration) * 100));
                      const color = EVENT_TYPES[item.event.kind].color;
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
                              Math.min(drag.startTimeMs, lastSampleMs) +
                              (dx / Math.max(drag.laneWidth, 40)) * safeDuration;
                            const snappedMs = eventTime(Math.round(rawMs / 50) * 50);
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
                          title={`${displayMs}ms · ${summarizeEvent(item.event)} (Drag left/right to retime)`}
                          style={{
                            position: 'absolute',
                            left: `${pct}%`,
                            top: 1.5,
                            height: 18,
                            background: isDraggingThis
                              ? COLORS.accentSoft
                              : selected
                                ? '#232b3a'
                                : COLORS.bgCard,
                            color: COLORS.textPrimary,
                            border: `1px solid ${selected || isDraggingThis ? COLORS.accent : 'rgba(255,255,255,0.12)'}`,
                            borderRadius: 5,
                            padding: '0 6px',
                            fontSize: 9.5,
                            cursor: isDraggingThis ? 'grabbing' : 'grab',
                            whiteSpace: 'nowrap',
                            display: 'inline-flex',
                            alignItems: 'center',
                            gap: 4,
                            maxWidth: 170,
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            zIndex: isDraggingThis ? 9 : selected ? 5 : 2,
                            boxShadow: isDraggingThis
                              ? '0 0 0 2px rgba(10, 132, 255, 0.35)'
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
                          <span className="vx-num" style={{ color: displayMs > lastSampleMs ? COLORS.amber : COLORS.textTertiary }}>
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

            {/* Playhead Overlay */}
            <div
              style={{
                position: 'absolute',
                top: 0,
                bottom: 0,
                left: 78,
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
                  background: COLORS.accent,
                }}
              />
            </div>
          </div>
        </div>
      </div>

      {/* Right: Inline Cue Inspector */}
      <div
        style={{
          borderLeft: BORDER,
          background: COLORS.bgPanel,
          padding: '8px 12px',
          display: 'flex',
          flexDirection: 'column',
          gap: 7,
          minHeight: 0,
          overflowY: 'auto',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <span style={{ fontSize: 11, fontWeight: 600, color: COLORS.textSecondary }}>
            {activeEvent
              ? `#${clampedSelected + 1} · ${tr(EVENT_TYPES[activeEvent.event.kind].label, EVENT_TYPES[activeEvent.event.kind].labelZh)}`
              : tr('Event Inspector', '事件属性')}
          </span>
          {activeEvent && (
            <button
              type="button"
              className="vx-btn vx-btn-danger"
              onClick={() => handleDelete(clampedSelected)}
              style={{ padding: '3px 7px', fontSize: 10 }}
            >
              <IconTrash size={11} />
              <span>{tr('Delete', '删除')}</span>
            </button>
          )}
        </div>

        {lateCount > 0 && (
          <div role="status" style={{ color: COLORS.amber, lineHeight: 1.5 }}>
            {tr(
              `${lateCount === 1 ? '1 event' : lateCount + ' events'} after the last frame (${lastSampleMs} ms). Adjust the timing or extend the duration.`,
              `${lateCount} 个事件晚于末帧（${lastSampleMs} ms）。请提前触发或延长总时长。`
            )}{' '}
            <button type="button" className="vx-btn"
              onClick={() => setSelectedIndex(clampedSelected >= firstLate && clampedSelected + 1 < sorted.length
                ? clampedSelected + 1 : firstLate)}>
              {tr('Locate', '定位')}
            </button>
          </div>
        )}

        {!activeEvent ? (
          <div style={{ fontSize: 11, color: COLORS.textTertiary, lineHeight: 1.5 }}>
            {tr(
              'Select or drag an event pill on the tracks to adjust its timestamp and parameters. Export JSON for batch CLI video rendering.',
              '点击或左右拖动轨道上的事件胶囊可微调触发时间与参数，导出 JSON 可用于 CLI 离线批量渲染视频。'
            )}
          </div>
        ) : (
          <div style={{ display: 'grid', gap: 7 }}>
            <label style={{ display: 'grid', gap: 3 }}>
              <span style={{ fontSize: 10, color: COLORS.textTertiary }}>
                {tr('Trigger Time', '触发时间')} · 0–{lastSampleMs} ms
              </span>
              <input
                type="number"
                className="vx-input vx-num"
                min={0}
                max={lastSampleMs}
                step={1}
                aria-invalid={activeEvent.time_ms > lastSampleMs}
                value={activeEvent.time_ms}
                onChange={(e) =>
                  handlePatchEvent(clampedSelected, {
                    ...activeEvent,
                    time_ms: eventTime(Number(e.target.value)),
                  })
                }
                style={{ padding: '4px 8px', fontSize: 11 }}
              />
            </label>

            <StoryboardFields
              event={activeEvent.event}
              onChange={(event) => handlePatchEvent(clampedSelected, { ...activeEvent, event })}
              defaultActorId={defaultActorId}
              availableClips={availableClips}
              availablePresets={availablePresets}
              availableAssets={availableAssets}
              sockets={sockets}
            />

            {(activeEvent.event.kind === 'trigger_shatter' ||
              activeEvent.event.kind === 'trigger_implode') && (
              <div style={{ fontSize: 10.5, color: COLORS.textTertiary }}>
                {tr(`Triggers at ${activeEvent.time_ms} ms.`, `在 ${activeEvent.time_ms} ms 触发特效。`)}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
