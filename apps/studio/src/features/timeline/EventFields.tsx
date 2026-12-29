import React, { useState } from 'react';
import type { VoxletInspectionMeta, VoxletStoryboardEventKind as Cue } from '@voxlet/web';
import { MOTION_IDS, PARTICLE_MOTIONS } from '../../registries';
import { COLORS, localizeEquipment, useI18n } from '../../shared';

type Color = [number, number, number, number];

function NumberInput({ value, change, step, min, max }: {
  value: number; change: (value: number) => void; step: number; min: number; max?: number;
}) {
  // An unfinished negative sign or decimal separator is a valid editing state.
  const [draft, setDraft] = useState<string | null>(null);
  return <input type="number" className="vx-input vx-num" min={min} max={max} step={step}
    value={draft ?? Number(value.toFixed(5))}
    onChange={e => setDraft(e.currentTarget.value)}
    onBlur={() => {
      setDraft(null);
      if (!draft) return;
      const n = Number(draft);
      if (Number.isFinite(n)) change(Math.min(max ?? Infinity, Math.max(min, step === 1 ? Math.round(n) : n)));
    }}
    onKeyDown={e => {
      if (e.key === 'Enter') e.currentTarget.blur();
      if (e.key === 'Escape') setDraft(null);
    }} />;
}

export function EventFields({ cue, meta, update }: {
  cue: Cue;
  meta: VoxletInspectionMeta | null;
  update: (next: Cue) => void;
}) {
  const { tr, lang } = useI18n();
  const patch = (changes: Partial<Cue>) => update({ ...cue, ...changes } as Cue);
  const row: React.CSSProperties = {
    display: 'grid', gridTemplateColumns: '1fr minmax(0, 1fr)', gap: 6, alignItems: 'center',
    color: COLORS.textSecondary, fontSize: 11,
  };
  const number = (label: string, value: number, change: (n: number) => void, step = 0.1, min = 0, max?: number) =>
    <label style={row}>{label}
      <NumberInput value={value} change={change} step={step} min={min} max={max} />
    </label>;
  const toggle = (label: string, value: boolean, change: (b: boolean) => void) =>
    <label style={row}>{label}
      <input type="checkbox" checked={value} onChange={e => change(e.target.checked)} />
    </label>;
  const color = (label: string, value: Color, change: (c: Color) => void) =>
    <label style={row}>{label}
      <input type="color" value={'#' + value.slice(0, 3).map(n => n.toString(16).padStart(2, '0')).join('')}
        style={{ width: '100%', height: 24, cursor: 'pointer' }} onInput={e => {
          const rgb = parseInt(e.currentTarget.value.slice(1), 16);
          change([rgb >> 16, (rgb >> 8) & 255, rgb & 255, value[3]]);
        }} />
    </label>;

  switch (cue.kind) {
    case 'set_socket_part': {
      const slots = meta?.sockets ?? [];
      const slot = slots.find(s => s.id === cue.socket_id);
      return <>
        <label style={row}>{tr('Socket', '挂点')}
          <select className="vx-input" value={cue.socket_id} onChange={e => patch({ socket_id: e.target.value, part_id: null })}>
            {!slot && <option value={cue.socket_id}>{cue.socket_id || '—'}</option>}
            {slots.map(s => <option key={s.id} value={s.id}>{localizeEquipment(s.label || s.id, lang)}</option>)}
          </select>
        </label>
        <label style={row}>{tr('Part', '配件')}
          <select className="vx-input" value={cue.part_id ?? ''} onChange={e => patch({ part_id: e.target.value || null })}>
            <option value="">{tr('Remove', '取下')}</option>
            {cue.part_id && !slot?.options.some(o => o.id === cue.part_id) &&
              <option value={cue.part_id}>{cue.part_id}</option>}
            {slot?.options.map(o => <option key={o.id} value={o.id}>{localizeEquipment(o.label || o.id, lang)}</option>)}
          </select>
        </label>
      </>;
    }
    case 'spawn_particle_burst':
    case 'set_particle_emitter':
      return <>
        {cue.kind === 'spawn_particle_burst'
          ? number(tr('Particles', '粒子数'), cue.count, count => patch({ count }), 1, 1, 16384)
          : <>
              {toggle(tr('Emit', '发射'), cue.enabled, enabled => patch({ enabled }))}
              {number(tr('Per second', '每秒数量'), cue.rate, rate => patch({ rate }), 1)}
            </>}
        {color(tr('Start color', '初始颜色'), cue.color_rgba, color_rgba => patch({ color_rgba }))}
        {number(tr('Start alpha', '起始不透明度'), cue.color_rgba[3], alpha =>
          patch({ color_rgba: [cue.color_rgba[0], cue.color_rgba[1], cue.color_rgba[2], alpha] }), 1, 0, 255)}
        {color(tr('End color', '结束颜色'), cue.end_color_rgba, end_color_rgba => patch({ end_color_rgba }))}
        {number(tr('End alpha', '结束不透明度'), cue.end_color_rgba[3], alpha =>
          patch({ end_color_rgba: [cue.end_color_rgba[0], cue.end_color_rgba[1], cue.end_color_rgba[2], alpha] }), 1, 0, 255)}
        {number(tr('Lifetime (s)', '寿命（秒）'), cue.lifetime_sec, lifetime_sec => patch({ lifetime_sec }), 0.05, 0.001)}
        {number(tr('Size', '大小'), cue.size, size => patch({ size }), 0.05)}
        {number(tr('Speed', '速度'), cue.speed, speed => patch({ speed }), 0.5, -1e6)}
        {number(tr('Cone (rad)', '扩散角（弧度）'), cue.spread, spread => patch({ spread }), 0.05, 0, Math.PI)}
        {number(tr('Gravity', '重力'), cue.gravity, gravity => patch({ gravity }), 0.5, -1e6)}
        {number(tr('Glow', '自发光'), cue.emissive, emissive => patch({ emissive }))}
        {number(tr('Drag', '阻力'), cue.drag, drag => patch({ drag }))}
        {number(tr('Bounce', '反弹'), cue.bounce, bounce => patch({ bounce }), 0.05, 0, 1)}
        {cue.origin.map((n, i) => <React.Fragment key={i}>
          {number(tr('Origin ', '原点 ') + 'XYZ'[i], n, v => {
            const origin = [...cue.origin] as typeof cue.origin;
            origin[i] = v;
            patch({ origin });
          }, 0.5, -1e6)}
        </React.Fragment>)}
      </>;
    case 'set_render_style':
      return <>
        {toggle(tr('Transparent', '透明背景'), cue.transparent_bg, transparent_bg => patch({ transparent_bg }))}
        {number(tr('Parallax', '视差'), cue.parallax_strength ?? 0, parallax_strength => patch({ parallax_strength }), 0.05, 0, 1)}
        {number(tr('Depth of field', '景深'), cue.dof_strength ?? 0, dof_strength => patch({ dof_strength }), 0.05, 0, 1)}
        {number(tr('Lighting', '精灵光照'), cue.sprite_lighting ?? 0, sprite_lighting => patch({ sprite_lighting }), 0.05, 0, 1)}
      </>;
    case 'set_emotion':
      return <>
        <label style={row}>{tr('Emotion', '情绪')}
          <select className="vx-input" value={cue.emotion} onChange={e => patch({ emotion: e.target.value })}>
            {[...new Set(['sparkle', 'love', 'idea', 'error', 'sleepy', cue.emotion])].map(id =>
              <option key={id} value={id}>{id}</option>)}
          </select>
        </label>
        {number(tr('Intensity', '强度'), cue.intensity, intensity => patch({ intensity }), 0.05, 0, 1)}
      </>;
    case 'play_actor_particles':
      return <>
        <label style={row}>{tr('Motion', '粒子动画')}
          <select className="vx-input" value={cue.motion}
            onChange={e => patch({ motion: e.target.value as typeof cue.motion })}>
            {MOTION_IDS.map(id => <option key={id} value={id}>
              {tr(PARTICLE_MOTIONS[id].label, PARTICLE_MOTIONS[id].labelZh)}
            </option>)}
          </select>
        </label>
        {number(tr('Duration (ms)', '时长（毫秒）'), cue.duration_ms,
          duration_ms => patch({ duration_ms }), 1, 1, 0xffffffff)}
      </>;
    case 'set_shatter':
      return number(tr('Shatter', '碎裂程度'), cue.amount, amount => patch({ amount }), 0.05, 0, 1);
    default:
      return null;
  }
}
