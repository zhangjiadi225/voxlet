import React, { useMemo, useRef, useState } from 'react';
import type {
  VoxletAgentState,
  VoxletInspectionMeta,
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
  Slider,
  localizeEquipment, localizePresetLabel, shortClipLabel,
  triggerDownload,
  useI18n,
} from '../../shared';

import { matchesBundle } from '../projects/bundlePath';
import { PARTICLE_MOTIONS } from '../../registries';
import { PARTICLE_EFFECT, reuseParticleEffect } from '../projects';
import { AGENT_STATES, parseStoryboard, sparkParams, standaloneEvents } from '../../playback';
import { EventFields } from './EventFields';
import { useCueBinding, type InspectBinding } from './useCueBinding';

export interface StoryboardAssetOption {
  id: string;
  title: string;
  bundleUrl?: string;
  primary?: boolean;
  localOnly?: boolean;
}

export interface StoryboardEditorProps {
  sequence: VoxletStoryboardSequence;
  meta: VoxletInspectionMeta | null;
  playing: boolean;
  playheadMs: number;
  defaultActorId: string;
  availableClips: string[];
  availablePresets: string[];
  availableAssets: StoryboardAssetOption[];
  inspectBinding: InspectBinding;
  onRetarget: (index: number, key: string) => void;
  onChange: (next: VoxletStoryboardSequence) => void;
  onPlay: () => void;
  onStop: () => void;
}

type AddableEventKind = VoxletStoryboardEventKind['kind'];

const ADDABLE_KINDS: readonly { value: AddableEventKind; label: string; labelZh: string; color: string }[] = [
  { value: 'play_clip', label: 'Play clip', labelZh: '播放动作', color: '#0A84FF' },
  { value: 'cross_form_morph', label: 'Morph', labelZh: '跨素材变形', color: '#BF5AF2' },
  { value: 'camera_preset', label: 'Camera', labelZh: '切换机位', color: '#5E5CE6' },
  { value: 'night_blend', label: 'Day / night', labelZh: '昼夜混合', color: '#FF9F0A' },
  { value: 'pixel_upscale', label: 'Pixel scale', labelZh: '像素缩放', color: '#64D2FF' },
  { value: 'agent_state', label: 'Agent state', labelZh: '智能体状态', color: '#30D158' },
  { value: 'speech_bubble', label: 'Speech', labelZh: '对话气泡', color: '#FF375F' },
  { value: 'trigger_shatter', label: 'Shatter', labelZh: '粒子炸开', color: '#FF9F0A' },
  { value: 'trigger_implode', label: 'Implode', labelZh: '粒子聚拢', color: '#64D2FF' },
  { value: 'play_actor_particles', label: 'Actor particles', labelZh: '角色粒子动画', color: '#64D2FF' },
  { value: 'set_shatter', label: 'Shatter amount', labelZh: '碎裂程度', color: '#FF9F0A' },
  { value: 'set_socket_part', label: 'Accessory', labelZh: '更换配件', color: '#30D158' },
  { value: 'spawn_particle_burst', label: 'Particle burst', labelZh: '瞬发粒子', color: '#FFD60A' },
  { value: 'set_particle_emitter', label: 'Emitter', labelZh: '持续发射', color: '#FF9F0A' },
  { value: 'set_render_style', label: 'Render style', labelZh: '渲染样式', color: '#64D2FF' },
  { value: 'set_emotion', label: 'Emotion', labelZh: '设置情绪', color: '#FF375F' },
];

type NleLaneId = 'motion' | 'morph' | 'camera' | 'look_fx' | 'agent';

const NLE_LANES: readonly { id: NleLaneId; label: string; labelZh: string; accent: string }[] = [
  { id: 'motion', label: 'MOTION', labelZh: '动作', accent: '#0A84FF' },
  { id: 'morph', label: 'MORPH', labelZh: '变形', accent: '#BF5AF2' },
  { id: 'camera', label: 'CAMERA', labelZh: '镜头', accent: '#5E5CE6' },
  { id: 'look_fx', label: 'LOOK/FX', labelZh: '光影特效', accent: '#FF9F0A' },
  { id: 'agent', label: 'AGENT', labelZh: '智能体', accent: '#30D158' },
];

const MORPH_STYLE_OPTIONS: readonly { value: number; label: string; labelZh: string }[] = [
  { value: 0, label: 'Flow', labelZh: '流散' },
  { value: 1, label: 'Vortex', labelZh: '旋涡' },
  { value: 2, label: 'Reform', labelZh: '重构' },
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
    case 'play_actor_particles':
    case 'set_shatter':
    case 'spawn_particle_burst':
    case 'set_particle_emitter':
    case 'set_render_style':
      return 'look_fx';
    case 'agent_state':
    case 'speech_bubble':
    case 'set_socket_part':
    case 'set_emotion':
      return 'agent';
  }
}

function kindColor(kind: VoxletStoryboardEventKind['kind']): string {
  const found = ADDABLE_KINDS.find((k) => k.value === kind);
  return found?.color ?? COLORS.textSecondary;
}

function buildDefaultEvent(
  kind: AddableEventKind,
  actorId: string,
  clips: string[],
  presets: string[],
  assets: StoryboardAssetOption[],
  meta: VoxletInspectionMeta | null,
): VoxletStoryboardEventKind {
  switch (kind) {
    case 'play_clip':
      return { kind: 'play_clip', actor_id: actorId, clip_id: clips[0] ?? 'idle' };
    case 'cross_form_morph': {
      const target = assets.find(a => !a.primary && !a.localOnly) ?? assets.find(a => !a.primary);
      return {
        kind: 'cross_form_morph',
        target_bundle_path: target?.id || '',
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
        emoji: null,
        duration_ms: 1800,
      };
    case 'trigger_shatter':
      return { kind: 'trigger_shatter' };
    case 'trigger_implode':
      return { kind: 'trigger_implode' };
    case 'play_actor_particles':
      return { kind, actor_id: actorId, motion: 'eclipse', duration_ms: PARTICLE_MOTIONS.eclipse.ms };
    case 'set_shatter':
      return { kind, amount: 0.5 };
    case 'set_socket_part': {
      const slot = meta?.sockets?.[0];
      return { kind, actor_id: actorId, socket_id: slot?.id ?? '', part_id: slot?.options[0]?.id ?? null };
    }
    case 'spawn_particle_burst':
      return { kind, count: 320, ...sparkParams(meta?.cameraGoal ?? meta?.camera) };
    case 'set_particle_emitter':
      return { kind, enabled: true, rate: 180, ...sparkParams(meta?.cameraGoal ?? meta?.camera) };
    case 'set_render_style':
      return { kind, transparent_bg: true };
    case 'set_emotion':
      return { kind, actor_id: actorId, emotion: 'sparkle', intensity: 1 };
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
  meta,
  playing,
  playheadMs,
  defaultActorId,
  availableClips,
  availablePresets,
  availableAssets,
  inspectBinding,
  onRetarget,
  onChange,
  onPlay,
  onStop,
}) => {
  const { lang, tr } = useI18n();
  const [newKind, setNewKind] = useState<AddableEventKind>('play_clip');
  const [selectedIndex, setSelectedIndex] = useState<number>(0);
  const [ioNotice, setIoNotice] = useState<string | null>(null);
  const [dragPreview, setDragPreview] = useState<{ origIdx: number; timeMs: number } | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const laneTrackRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<DragRetimeState | null>(null);

  const sorted = useMemo(() => sortEvents(sequence.events), [sequence.events]);
  const safeDuration = Math.max(1, sequence.duration_ms || 4000);
  const lastTime = safeDuration - 1;
  const describe = (event: VoxletStoryboardEventKind) => {
    const kind = ADDABLE_KINDS.find(k => k.value === event.kind)!;
    const label = tr(kind.label, kind.labelZh);
    switch (event.kind) {
      case 'play_clip': return shortClipLabel(event.clip_id, lang);
      case 'camera_preset': return localizePresetLabel(event.id, event.id, lang);
      case 'night_blend': return tr('Night ', '夜色 ') + Math.round(event.value * 100) + '%';
      case 'pixel_upscale': return label + ' · ' + event.upscale + '×';
      case 'agent_state': return label + ' · ' + event.state;
      case 'speech_bubble': return label + ' · ' + event.text.slice(0, 14);
      case 'play_actor_particles': {
        const preset = PARTICLE_MOTIONS[event.motion];
        return tr(preset.label, preset.labelZh) + ' · ' + (event.duration_ms / 1000) + 's';
      }
      case 'set_shatter': return label + ' · ' + Math.round(event.amount * 100) + '%';
      case 'cross_form_morph': {
        const target = availableAssets.find(a => a.id === event.target_bundle_path || matchesBundle(a.bundleUrl, event.target_bundle_path));
        const style = MORPH_STYLE_OPTIONS.find(s => s.value === event.style);
        return (style ? tr(style.label, style.labelZh) : label) + ' → ' + (target?.title ?? event.target_bundle_path);
      }
      case 'set_socket_part': {
        const slot = meta?.actorId === event.actor_id && meta.sockets?.find(s => s.id === event.socket_id);
        const part = slot && slot.options.find(p => p.id === event.part_id);
        return localizeEquipment(slot && slot.label || event.socket_id, lang) + ' · ' +
          (event.part_id ? localizeEquipment(part && part.label || event.part_id, lang) : tr('Remove', '取下'));
      }
      case 'spawn_particle_burst': return tr('Burst ', '瞬发 ') + event.count;
      case 'set_particle_emitter': return event.enabled ? tr('Emit ', '发射 ') + Math.round(event.rate) + '/s' : tr('Stop emitter', '停止发射');
      case 'set_render_style': return event.transparent_bg ? tr('Transparent', '透明背景') : tr('Opaque', '不透明背景');
      case 'set_emotion': return label + ' · ' + event.emotion;
      default: return label;
    }
  };
  const clampedSelected =
    sorted.length > 0 ? Math.min(Math.max(0, selectedIndex), sorted.length - 1) : -1;
  const activeEvent = clampedSelected >= 0 ? sorted[clampedSelected] : null;
  const morphTarget = activeEvent?.event.kind === 'cross_form_morph' ? activeEvent.event.target_bundle_path : undefined;
  const boundTarget = availableAssets.find(a => morphTarget && (a.id === morphTarget || matchesBundle(a.bundleUrl, morphTarget)));
  const binding = useCueBinding(sorted, clampedSelected, meta, inspectBinding);
  const selected = activeEvent?.event;

  const eventsByLane = useMemo(() => {
    // One marker per lane and timestamp. Each cue is still independently editable.
    const map: Record<NleLaneId, Map<number, number[]>> = {
      motion: new Map(), morph: new Map(), camera: new Map(), look_fx: new Map(), agent: new Map(),
    };
    sorted.forEach((item, idx) => {
      const lane = map[laneForKind(item.event.kind)];
      const group = lane.get(item.time_ms);
      if (group) group.push(idx);
      else lane.set(item.time_ms, [idx]);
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

  const unavailable = (kind: AddableEventKind) =>
    (kind === 'set_socket_part' && !meta?.sockets?.length) ||
    (kind === 'play_clip' && !availableClips.length) ||
    (kind === 'camera_preset' && !availablePresets.length) ||
    (kind === 'cross_form_morph' && (!availableAssets.some(a => !a.primary) || !!meta?.actors?.some(a => a.layerCanvas)));

  const handleAdd = () => {
    const timeMs = Math.min(lastTime, Math.max(0, Math.round(playheadMs || 0)));
    const nextEv: VoxletStoryboardEvent = {
      time_ms: timeMs,
      event: buildDefaultEvent(
        newKind,
        defaultActorId,
        availableClips,
        availablePresets,
        availableAssets,
        meta,
      ),
    };
    if (nextEv.event.kind === 'play_actor_particles') {
      nextEv.event.duration_ms = Math.min(nextEv.event.duration_ms, safeDuration - timeMs);
    }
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
      events: standaloneEvents(sorted, defaultActorId),
    };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
    triggerDownload(blob, `${(sequence.id || 'storyboard').replace(/[^a-z0-9_-]+/gi, '_')}.storyboard.json`);
    setIoNotice(tr('Exported storyboard JSON', '已导出分镜 JSON'));
    window.setTimeout(() => setIoNotice(null), 1800);
  };

  const handleImportFile = async (file: File) => {
    try {
      const data = JSON.parse(await file.text());
      const next = data?.kind === PARTICLE_EFFECT
        ? reuseParticleEffect(data, sequence, meta?.cameraGoal ?? meta?.camera)
        : parseStoryboard(data, sequence);
      onChange(next);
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
              onClick={playing ? onStop : onPlay}
              style={{ padding: '4px 9px', fontSize: 11 }}
            >
              {playing ? <IconStop size={11} /> : <IconPlay size={11} />}
              <span>{playing ? tr('Stop', '停止') : tr('Play', '播放')}</span>
            </button>

            <select
              aria-label={tr('Event type', '事件类型')}
              value={newKind}
              onChange={(e) => setNewKind(e.target.value as AddableEventKind)}
              className="vx-input"
              style={{ padding: '3px 7px', fontSize: 11 }}
            >
              {ADDABLE_KINDS.map((k) => (
                <option key={k.value} value={k.value} disabled={unavailable(k.value)}>
                  {tr(k.label, k.labelZh)}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="vx-btn"
              disabled={unavailable(newKind)}
              onClick={handleAdd}
              style={{ padding: '4px 8px', fontSize: 11 }}
            >
              <IconPlus size={12} />
              <span>{tr('Add Event', '添加事件')}</span>
            </button>

            <span style={{ color: COLORS.textTertiary, fontSize: 10.5, marginLeft: 4 }}>
              {tr('Duration', '总时长')}
            </span>
            <input
              type="number"
              className="vx-input vx-num"
              min={1}
              max={60000}
              step={250}
              value={sequence.duration_ms}
              onChange={(e) =>
                onChange({
                  ...sequence,
                  duration_ms: Math.max(1, Math.min(60000, Math.round(Number(e.target.value)) || 1)),
                })
              }
              style={{ width: 68, padding: '3px 6px', fontSize: 11 }}
            />
            <span className="vx-num" style={{ color: COLORS.textTertiary, fontSize: 10 }}>
              ms
            </span>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
            {ioNotice && <span style={{ fontSize: 10.5, color: '#82c4ff' }}>{ioNotice}</span>}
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
              const groups = Array.from(eventsByLane[lane.id].values());
              const cueCount = groups.reduce((total, group) => total + group.length, 0);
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
                      color: cueCount > 0 ? COLORS.textSecondary : COLORS.textTertiary,
                      background: COLORS.bgPanelSubtle,
                    }}
                  >
                    <span>{lang === 'zh' ? lane.labelZh : lane.label}</span>
                    {cueCount > 0 && (
                      <span className="vx-num" style={{ fontSize: 8.5, color: lane.accent }}>
                        {cueCount}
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

                    {groups.map((group, position) => {
                      const active = group.indexOf(clampedSelected);
                      const idx = group[Math.max(0, active)];
                      const item = sorted[idx];
                      const next = group[(active + 1) % group.length];
                      const title = group.map(i => describe(sorted[i].event)).join(' · ');
                      const isDraggingThis = dragPreview?.origIdx === idx;
                      const displayMs = isDraggingThis ? dragPreview.timeMs : item.time_ms;
                      const pct = (displayMs / safeDuration) * 100;
                      const nextGroup = groups[position + 1];
                      const end = nextGroup ? sorted[nextGroup[0]].time_ms : safeDuration;
                      const gap = ((end - displayMs) / safeDuration) * 100;
                      const compact = gap < 7 && !isDraggingThis;
                      const color = item.event.kind === 'spawn_particle_burst'
                        ? `rgb(${item.event.color_rgba.slice(0, 3).join(',')})` : kindColor(item.event.kind);
                      const selected = idx === clampedSelected;
                      return (
                        <button
                          key={`${lane.id}-${item.time_ms}`}
                          type="button" aria-pressed={selected}
                          aria-label={`${displayMs} ms · ${title}`}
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
                              Math.min(lastTime, e.altKey ? Math.round(rawMs) : Math.round(rawMs / 50) * 50)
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
                              setSelectedIndex(next);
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
                          onClick={e => { if (!e.detail) setSelectedIndex(next); }}
                          title={`${displayMs}ms · ${title} · ${group.length > 1
                            ? tr('Click to cycle, drag one cue', '点击切换，拖动单条事件')
                            : tr('Drag to retime', '拖动调整时间')}`}
                          style={{
                            position: 'absolute',
                            left: `min(${pct}%, calc(100% - 9px))`,
                            top: 1.5,
                            height: 18,
                            background: isDraggingThis
                              ? COLORS.accentSoft
                              : selected
                                ? '#232b3a'
                                : COLORS.bgCard,
                            color: COLORS.textPrimary,
                            border: `1px solid ${selected || isDraggingThis ? COLORS.accent : 'rgba(255,255,255,0.12)'}`,
                            borderRadius: compact ? 3 : 5,
                            padding: compact ? 0 : '0 6px',
                            justifyContent: compact ? 'center' : 'flex-start',
                            fontSize: 9.5,
                            cursor: isDraggingThis ? 'grabbing' : 'grab',
                            whiteSpace: 'nowrap',
                            display: 'inline-flex',
                            alignItems: 'center',
                            gap: 4,
                            width: compact ? `clamp(8px, calc(${gap}% - 2px), 26px)` : undefined,
                            maxWidth: compact ? undefined : `min(170px, calc(${Math.max(7, gap)}% - 2px))`,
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
                              width: compact ? 3 : 5,
                              height: compact ? 10 : 5,
                              borderRadius: compact ? 1 : '50%',
                              background: color,
                              flexShrink: 0,
                            }}
                          />
                          {!compact && <>
                          <span className="vx-num" style={{ color: COLORS.textTertiary }}>
                            {(displayMs / 1000).toFixed(isDraggingThis ? 3 : 1)}s
                          </span>
                          {group.length > 1 && <b style={{ color: lane.accent }}>×{group.length}</b>}
                          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{describe(item.event)}</span>
                          </>}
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
          {activeEvent ? (
            <select className="vx-input" aria-label={tr('Selected cue', '选中事件')}
              style={{ minWidth: 0, flex: 1, marginRight: 6, fontSize: 11 }}
              value={clampedSelected} onChange={e => setSelectedIndex(Number(e.target.value))}>
              {sorted.map((cue, i) => (
                <option key={i} value={i}>#{i + 1} · {cue.time_ms} ms · {describe(cue.event)}</option>
              ))}
            </select>
          ) : <span style={{ fontSize: 11 }}>{tr('Event Inspector', '事件属性')}</span>}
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

        {!activeEvent ? (
          <div style={{ fontSize: 11, color: COLORS.textTertiary, lineHeight: 1.5 }}>
            {tr(
              'Drag a cue to retime it. JSON contains cues only. Download a project in Create to keep the assets.',
              '拖动事件调整时刻。JSON 仅包含分镜，需要带走素材时请在「创作」中下载工程。'
            )}
          </div>
        ) : (
          <div style={{ display: 'grid', gap: 7 }}>
            <label style={{ display: 'grid', gap: 3 }}>
              <span style={{ fontSize: 10, color: COLORS.textTertiary }}>
                {tr('Trigger Time (ms)', '触发时间 (ms)')}
              </span>
              <input
                type="number"
                className="vx-input vx-num"
                min={0}
                max={lastTime}
                step={50}
                value={activeEvent.time_ms}
                onChange={(e) =>
                  handlePatchEvent(clampedSelected, {
                    ...activeEvent,
                    time_ms: Math.max(0, Math.min(lastTime, Math.round(Number(e.target.value)) || 0)),
                  })
                }
                style={{ padding: '4px 8px', fontSize: 11 }}
              />
            </label>

            {binding.loading && <span role="status">{tr('Reading target…', '正在读取目标素材…')}</span>}
            {binding.error && <span role="alert" style={{ color: COLORS.amber }}>{binding.error}</span>}
            {selected && 'actor_id' in selected && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 10, color: COLORS.textTertiary }}>{tr('Actor', '角色')}</span>
                <select className="vx-input" aria-label={tr('Cue actor', '事件角色')} value={selected.actor_id}
                  disabled={!binding.meta} onChange={e => handlePatchEvent(clampedSelected, {
                    ...activeEvent, event: { ...selected, actor_id: e.target.value },
                  })}>
                  {binding.unknownActor && <option disabled value={selected.actor_id}>
                    {tr('Missing', '不存在')} · {selected.actor_id}
                  </option>}
                  <option value="">{tr('Default actor', '默认角色')}</option>
                  {binding.actors.map(a => <option key={a.id} value={a.id}>{a.id}</option>)}
                  <option value="*">{tr('All actors', '所有角色')}</option>
                </select>
              </label>
            )}
            <EventFields cue={activeEvent.event} meta={binding.unknownActor ? null : binding.meta}
              update={event => handlePatchEvent(clampedSelected, { ...activeEvent, event })} />

            {selected?.kind === 'play_clip' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 10, color: COLORS.textTertiary }}>{tr('Clip', '动作')}</span>
                <select className="vx-input" aria-label={tr('Cue clip', '事件动作')} value={selected.clip_id}
                  disabled={!binding.meta || binding.unknownActor}
                  onChange={e => handlePatchEvent(clampedSelected, {
                    ...activeEvent, event: { ...selected, clip_id: e.target.value },
                  })}>
                  {!binding.clips.some(c => c.id === selected.clip_id) && <option disabled value={selected.clip_id}>
                    {binding.meta && tr('Unavailable · ', '不可用 · ')}{selected.clip_id}
                  </option>}
                  {binding.clips.map(c => <option key={c.id} value={c.id}>{shortClipLabel(c.id, lang)} · {c.durationMs} ms</option>)}
                </select>
              </label>
            )}

            {selected?.kind === 'camera_preset' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 10, color: COLORS.textTertiary }}>{tr('Camera', '机位')}</span>
                <select className="vx-input" value={selected.id} disabled={!binding.meta}
                  onChange={e => handlePatchEvent(clampedSelected, {
                    ...activeEvent, event: { kind: 'camera_preset', id: e.target.value },
                  })}>
                  {!binding.presets.some(c => c.id === selected.id) && <option disabled value={selected.id}>
                    {binding.meta && tr('Unavailable · ', '不可用 · ')}{selected.id}
                  </option>}
                  {binding.presets.map(c => <option key={c.id} value={c.id}>{localizePresetLabel(c.id, c.name || c.id, lang)}</option>)}
                </select>
              </label>
            )}

            {activeEvent.event.kind === 'night_blend' && (
              <div style={{ display: 'grid', gap: 3 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 10.5, color: COLORS.textSecondary }}>
                  <span>Lighting (Night Blend)</span>
                  <span className="vx-num">{Math.round(activeEvent.event.value * 100)}%</span>
                </div>
                <Slider
                  min={0}
                  max={1}
                  step={0.05}
                  value={activeEvent.event.value}
                  onChange={(val) =>
                    handlePatchEvent(clampedSelected, {
                      ...activeEvent,
                      event: { kind: 'night_blend', value: val },
                    })
                  }
                />
              </div>
            )}

            {activeEvent.event.kind === 'pixel_upscale' && (
              <div style={{ display: 'grid', gap: 3 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 10.5, color: COLORS.textSecondary }}>
                  <span>Pixel Grid Scale</span>
                  <span className="vx-num">{activeEvent.event.upscale}×</span>
                </div>
                <Slider
                  min={1}
                  max={6}
                  step={1}
                  value={activeEvent.event.upscale}
                  onChange={(val) =>
                    handlePatchEvent(clampedSelected, {
                      ...activeEvent,
                      event: { kind: 'pixel_upscale', upscale: val },
                    })
                  }
                />
              </div>
            )}

            {activeEvent.event.kind === 'agent_state' && (
              <label style={{ display: 'grid', gap: 3 }}>
                <span style={{ fontSize: 10, color: COLORS.textTertiary }}>Agent</span>
                <select
                  className="vx-input"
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
                  style={{ padding: '4px 8px', fontSize: 11 }}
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
                  <span style={{ fontSize: 10, color: COLORS.textTertiary }}>Speech</span>
                  <input
                    className="vx-input"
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
                    style={{ padding: '4px 8px', fontSize: 11 }}
                  />
                </label>
                <div style={{ display: 'grid', gridTemplateColumns: '64px 1fr', gap: 6 }}>
                  <label style={{ display: 'grid', gap: 3 }}>
                    <span style={{ fontSize: 10, color: COLORS.textTertiary }}>Icon</span>
                    <input
                      className="vx-input"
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
                      style={{ padding: '4px 8px', fontSize: 11 }}
                    />
                  </label>
                  <label style={{ display: 'grid', gap: 3 }}>
                    <span style={{ fontSize: 10, color: COLORS.textTertiary }}>Duration (ms)</span>
                    <input
                      type="number"
                      className="vx-input vx-num"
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
                      style={{ padding: '4px 8px', fontSize: 11 }}
                    />
                  </label>
                </div>
              </>
            )}

            {activeEvent.event.kind === 'cross_form_morph' && (
              <>
                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 10, color: COLORS.textTertiary }}>{tr('Target Asset', '变形目标')}</span>
                  <select className="vx-input" aria-label={tr('Morph destination', '变形目标')}
                    value={boundTarget?.id ?? morphTarget}
                    onChange={e => onRetarget(clampedSelected, e.target.value)}
                    style={{ padding: '4px 8px', fontSize: 11 }}
                  >
                    {!boundTarget && (
                      <option value={activeEvent.event.target_bundle_path}>
                        {activeEvent.event.target_bundle_path || '(Custom path)'}
                      </option>
                    )}
                    {availableAssets.map(a => (
                      <option key={a.id} value={a.id}>{a.title}</option>
                    ))}
                  </select>
                </label>

                <label style={{ display: 'grid', gap: 3 }}>
                  <span style={{ fontSize: 10, color: COLORS.textTertiary }}>{tr('Duration (ms)', '时长（毫秒）')}</span>
                  <input
                    type="number"
                    className="vx-input vx-num"
                    min={100}
                    max={4000}
                    step={50}
                    value={activeEvent.event.duration_ms}
                    onChange={(e) =>
                      handlePatchEvent(clampedSelected, {
                        ...activeEvent,
                        event: {
                          ...activeEvent.event,
                          duration_ms: Math.max(100, Math.min(4000, Number(e.target.value) || 850)),
                        } as VoxletStoryboardEventKind,
                      })
                    }
                    style={{ padding: '4px 8px', fontSize: 11 }}
                  />
                </label>

                <div style={{ display: 'grid', gap: 4 }}>
                  <span style={{ fontSize: 10, color: COLORS.textTertiary }}>Morph Style</span>
                  <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 4 }}>
                    {MORPH_STYLE_OPTIONS.map((opt) => {
                      const active =
                        activeEvent.event.kind === 'cross_form_morph' &&
                        activeEvent.event.style === opt.value;
                      return (
                        <button
                          key={opt.value}
                          type="button"
                          className="vx-pill"
                          data-active={active ? 'true' : 'false'}
                          onClick={() =>
                            handlePatchEvent(clampedSelected, {
                              ...activeEvent,
                              event: {
                                ...activeEvent.event,
                                style: opt.value,
                              } as VoxletStoryboardEventKind,
                            })
                          }
                          style={{ padding: '4px 4px', fontSize: 10.5 }}
                        >
                          {lang === 'zh' ? opt.labelZh : opt.label}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </>
            )}

            {(activeEvent.event.kind === 'trigger_shatter' ||
              activeEvent.event.kind === 'trigger_implode') && (
              <div style={{ fontSize: 10.5, color: COLORS.textTertiary }}>
                Triggers a GPU particle VFX burst at <span className="vx-num">{activeEvent.time_ms} ms</span>.
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
