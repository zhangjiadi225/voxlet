import React from 'react';
import type {
  VoxletAgentState,
  VoxletParticleParams,
  VoxletSocketMeta,
  VoxletStoryboardEventKind,
} from '@voxlet/web';
import { AGENT_STATE_OPTIONS, EMOTION_BURST_OPTIONS } from '../../registries';
import { COLORS, Slider, Switch, useI18n } from '../../shared';
import type { StoryboardAssetOption } from './storyboardEvents';

interface FieldsProps {
  event: VoxletStoryboardEventKind;
  onChange: (event: VoxletStoryboardEventKind) => void;
  defaultActorId: string;
  sockets: VoxletSocketMeta[];
  availableAssets: StoryboardAssetOption[];
  availableClips: string[];
  availablePresets: string[];
}

const field = { display: 'grid', gap: 3, minWidth: 0, fontSize: 10, color: COLORS.textTertiary };
const control = { minWidth: 0, width: '100%', padding: '4px 8px', fontSize: 11 };
const row = { display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 };
const pair = { display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 };

function NumberField({ label, value, onChange, min, max, step = 'any' }: {
  label: string;
  value: number;
  onChange: (next: number) => void;
  min?: number;
  max?: number;
  step?: number | 'any';
}) {
  // Keep incomplete input such as a minus sign out of the exported event.
  const [draft, setDraft] = React.useState<string | null>(null);
  return (
    <label style={field}>
      {label}
      <input
        type="number"
        className="vx-input vx-num"
        style={control}
        min={min}
        max={max}
        step={step}
        value={draft ?? value}
        onBlur={() => setDraft(null)}
        onChange={(e) => {
          setDraft(e.currentTarget.value);
          const next = e.currentTarget.valueAsNumber;
          if (!Number.isFinite(next)) return;
          const n = step === 'any' ? next : Math.round(next);
          onChange(Math.max(min ?? -Infinity, Math.min(max ?? Infinity, n)));
        }}
      />
    </label>
  );
}

function Amount({ label, value, onChange }: {
  label: string;
  value: number;
  onChange: (value: number) => void;
}) {
  return (
    <div style={field}>
      <div style={row}>
        <span>{label}</span>
        <span className="vx-num">{Math.round(value * 100)}%</span>
      </div>
      <Slider min={0} max={1} value={value} onChange={onChange} ariaLabel={label} />
    </div>
  );
}

type Rgba = VoxletParticleParams['color_rgba'];

function ParticleColor({ label, value, onChange }: {
  label: string;
  value: Rgba;
  onChange: (next: Rgba) => void;
}) {
  const { tr } = useI18n();
  const rgb = value.slice(0, 3).map((v) => v.toString(16).padStart(2, '0')).join('');
  return (
    <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 4 }}>
      <label style={field}>
        {label}
        <input
          type="color"
          value={'#' + rgb}
          style={{ width: '100%', height: 24, cursor: 'pointer' }}
          onChange={(e) => {
            const color = Number.parseInt(e.target.value.slice(1), 16);
            onChange([color >> 16, (color >> 8) & 255, color & 255, value[3]]);
          }}
        />
      </label>
      <NumberField label={tr('Alpha', '不透明度')} value={value[3]} min={0} max={255} step={1}
        onChange={(alpha) => onChange([value[0], value[1], value[2], alpha])} />
    </div>
  );
}

function ParticleFields({ event, onChange }: Pick<FieldsProps, 'onChange'> & {
  event: Extract<VoxletStoryboardEventKind, VoxletParticleParams>;
}) {
  const { tr } = useI18n();
  const fields = [
    ['speed', tr('Speed', '速度')],
    ['spread', tr('Spread (rad)', '扩散角 (弧度)'), 0, Math.PI],
    ['lifetime_sec', tr('Lifetime (s)', '寿命 (秒)'), 0],
    ['gravity', tr('Gravity (Z)', '重力 (Z)')],
    ['size', tr('Size', '尺寸'), 0],
    ['emissive', tr('Emission', '自发光'), 0],
    ['drag', tr('Drag', '阻力'), 0],
    ['bounce', tr('Bounce', '弹性'), 0, 1],
  ] as const;
  return (
    <>
      {event.kind === 'spawn_particle_burst' ? (
        <NumberField label={tr('Particle count', '粒子数')} value={event.count} min={1} max={0xffffffff} step={1}
          onChange={(count) => onChange({ ...event, count })} />
      ) : (
        <div style={pair}>
          <div style={row}>
            {tr('Emit', '持续发射')}
            <Switch checked={event.enabled} ariaLabel={tr('Emit', '持续发射')}
              onChange={(enabled) => onChange({ ...event, enabled })} />
          </div>
          <NumberField label={tr('Particles / s', '每秒粒子数')} value={event.rate} min={0}
            onChange={(rate) => onChange({ ...event, rate })} />
        </div>
      )}
      <div style={{ ...pair, gridTemplateColumns: 'repeat(3, 1fr)' }}>
        {['X', 'Y', 'Z'].map((axis, i) => (
          <NumberField key={axis} label={tr('Origin ', '原点 ') + axis} value={event.origin[i]}
            onChange={(n) => {
              const origin: VoxletParticleParams['origin'] = [...event.origin];
              origin[i] = n;
              onChange({ ...event, origin });
            }} />
        ))}
      </div>
      <div style={pair}>
        <ParticleColor label={tr('Start', '起始颜色')} value={event.color_rgba}
          onChange={(color_rgba) => onChange({ ...event, color_rgba })} />
        <ParticleColor label={tr('End', '结束颜色')} value={event.end_color_rgba}
          onChange={(end_color_rgba) => onChange({ ...event, end_color_rgba })} />
        {fields.map(([key, label, min, max]) => (
          <NumberField key={key} label={label} value={event[key]} min={min} max={max}
            onChange={(next) => onChange({ ...event, [key]: next })} />
        ))}
      </div>
    </>
  );
}

export function StoryboardFields({
  event, onChange, defaultActorId, sockets, availableClips, availablePresets, availableAssets,
}: FieldsProps) {
  const { tr } = useI18n();
  const actor = 'actor_id' in event && (
    <label style={field}>
      {tr('Actor ID', '角色 ID')}
      <input className="vx-input vx-num" value={event.actor_id} style={control}
        onChange={(e) => onChange({ ...event, actor_id: e.target.value })} />
    </label>
  );

  switch (event.kind) {
    case 'play_clip':
      return <>
        {actor}
        <label style={field}>
          {tr('Clip', '动作')}
          <select className="vx-input" style={control} value={event.clip_id}
            onChange={(e) => onChange({ ...event, clip_id: e.target.value })}>
            {Array.from(new Set([event.clip_id, ...availableClips])).map((id) => (
              <option key={id} value={id}>{id}</option>
            ))}
          </select>
        </label>
      </>;
    case 'set_socket_part': {
      const available = event.actor_id === defaultActorId || event.actor_id === '*' ? sockets : [];
      const socket = available.find(({ id }) => id === event.socket_id);
      return <>
        {actor}
        <div style={pair}>
          <label style={field}>
            {tr('Socket', '挂点')}
            <select className="vx-input" style={control} value={event.socket_id}
              onChange={(e) => onChange({ ...event, socket_id: e.target.value, part_id: null })}>
              {!socket && <option disabled value={event.socket_id}>{event.socket_id}</option>}
              {available.map((s) => <option key={s.id} value={s.id}>{s.label || s.id}</option>)}
            </select>
          </label>
          <label style={field}>
            {tr('Part', '配件')}
            <select className="vx-input" style={control} value={event.part_id ?? ''}
              onChange={(e) => onChange({ ...event, part_id: e.target.value || null })}>
              <option value="">{tr('Detach', '卸下')}</option>
              {event.part_id && !socket?.options.some(({ id }) => id === event.part_id) && (
                <option disabled value={event.part_id}>{event.part_id}</option>
              )}
              {socket?.options.map((part) => <option key={part.id} value={part.id}>{part.label || part.id}</option>)}
            </select>
          </label>
        </div>
        {!socket && <span style={field}>{tr('Inspect the target actor to see its sockets.', '请在舞台选中目标角色以查看其挂点。')}</span>}
      </>;
    }
    case 'camera_preset':
      return <label style={field}>
        {tr('Camera', '镜头')}
        <select className="vx-input" style={control} value={event.id}
          onChange={(e) => onChange({ ...event, id: e.target.value })}>
          {!availablePresets.includes(event.id) && (
            <option disabled value={event.id}>{event.id} · {tr('Unavailable', '当前不可用')}</option>
          )}
          {availablePresets.map((id) => <option key={id} value={id}>{id}</option>)}
        </select>
      </label>;
    case 'set_shatter':
      return <Amount label={tr('Shatter amount', '炸开程度')} value={event.amount}
        onChange={(amount) => onChange({ ...event, amount })} />;
    case 'night_blend':
      return <Amount label={tr('Night blend', '夜景强度')} value={event.value}
        onChange={(value) => onChange({ ...event, value })} />;
    case 'pixel_upscale':
      return <div style={field}>
        <div style={row}>
          <span>{tr('Pixel scale', '像素倍率')}</span>
          <span className="vx-num">{event.upscale}×</span>
        </div>
        <Slider min={1} max={6} step={1} value={event.upscale} ariaLabel={tr('Pixel scale', '像素倍率')}
          onChange={(upscale) => onChange({ ...event, upscale })} />
      </div>;
    case 'agent_state':
      return <>
        {actor}
        <label style={field}>
          {tr('Agent state', '智能体状态')}
          <select className="vx-input" style={control} value={event.state}
            onChange={(e) => onChange({ ...event, state: e.target.value as VoxletAgentState })}>
            {AGENT_STATE_OPTIONS.map((s) => <option key={s.id} value={s.id}>{tr(s.label, s.labelZh)}</option>)}
          </select>
        </label>
      </>;
    case 'set_emotion':
      return <>
        {actor}
        <label style={field}>
          {tr('Emotion', '情绪')}
          <select className="vx-input" style={control} value={event.emotion}
            onChange={(e) => onChange({ ...event, emotion: e.target.value })}>
            {!EMOTION_BURST_OPTIONS.some(({ id }) => id === event.emotion) && (
              <option value={event.emotion}>{event.emotion || tr('None', '无')}</option>
            )}
            {EMOTION_BURST_OPTIONS.map((s) => <option key={s.id} value={s.id}>{tr(s.label, s.labelZh)}</option>)}
          </select>
        </label>
        <Amount label={tr('Intensity', '强度')} value={event.intensity}
          onChange={(intensity) => onChange({ ...event, intensity })} />
      </>;
    case 'set_render_style':
      return <>
        <div style={row}>
          {tr('Transparent background', '透明背景')}
          <Switch checked={event.transparent_bg} ariaLabel={tr('Transparent background', '透明背景')}
            onChange={(transparent_bg) => onChange({ ...event, transparent_bg })} />
        </div>
        <Amount label={tr('Sprite lighting', '精灵打光')} value={event.sprite_lighting ?? 0}
          onChange={(sprite_lighting) => onChange({ ...event, sprite_lighting })} />
        <Amount label={tr('Parallax', '分层视差')} value={event.parallax_strength ?? 0}
          onChange={(parallax_strength) => onChange({ ...event, parallax_strength })} />
        <Amount label={tr('Depth of field', '景深虚化')} value={event.dof_strength ?? 0}
          onChange={(dof_strength) => onChange({ ...event, dof_strength })} />
      </>;
    case 'spawn_particle_burst':
    case 'set_particle_emitter':
      return <ParticleFields event={event} onChange={onChange} />;
    case 'speech_bubble':
      return <>
        {actor}
        <label style={field}>
          {tr('Speech', '对话')}
          <input className="vx-input" value={event.text} style={control}
            onChange={(e) => onChange({ ...event, text: e.target.value })} />
        </label>
        <div style={{ ...pair, gridTemplateColumns: '64px 1fr' }}>
          <label style={field}>
            {tr('Icon', '表情')}
            <input className="vx-input" value={event.emoji ?? ''} style={control}
              onChange={(e) => onChange({ ...event, emoji: e.target.value || null })} />
          </label>
          <NumberField label={tr('Duration (ms)', '时长 (ms)')} value={event.duration_ms} min={400} max={10000} step={200}
            onChange={(duration_ms) => onChange({ ...event, duration_ms })} />
        </div>
      </>;
    case 'cross_form_morph':
      return <>
        <label style={field}>
          {tr('Target asset', '目标素材')}
          <select className="vx-input" style={control} value={event.target_bundle_path}
            onChange={(e) => onChange({ ...event, target_bundle_path: e.target.value })}>
            {!availableAssets.some((a) => (a.bundleUrl || a.id) === event.target_bundle_path) && (
              <option value={event.target_bundle_path}>{event.target_bundle_path}</option>
            )}
            {availableAssets.map((a) => <option key={a.id} value={a.bundleUrl || a.id}>{a.title}</option>)}
          </select>
        </label>
        <NumberField label={tr('Duration (ms)', '时长 (ms)')} value={event.duration_ms} min={100} max={5000} step={50}
          onChange={(duration_ms) => onChange({ ...event, duration_ms })} />
        <div style={{ ...pair, gridTemplateColumns: 'repeat(3, 1fr)' }}>
          {[tr('Flow', '流散'), tr('Vortex', '旋涡'), tr('Reform', '重构')].map((label, style) => (
            <button key={style} type="button" className="vx-pill" data-active={event.style === style}
              aria-pressed={event.style === style} onClick={() => onChange({ ...event, style })}
              style={{ padding: '4px', fontSize: 10.5 }}>
              {label}
            </button>
          ))}
        </div>
      </>;
    case 'trigger_shatter':
    case 'trigger_implode':
      return null;
  }
}
