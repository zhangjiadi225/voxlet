import { useEffect, useRef, useState } from 'react';
import type { VoxletAngleKey, VoxletAuthorEdit, VoxletTrsKey } from '@voxlet/web';
import { Slider, useI18n } from '../../../shared';
import { Apply, Field, NumberField, validId, Vector, type ToolProps, type XYZ } from './fields';
import { jointTrack } from './keyframes';

type Mode = 'beat' | 'shared' | 'local' | 'trs';
type Quaternion = VoxletTrsKey['rotation_quat'];

export function MotionKeys(props: ToolProps) {
  const { source, rep, part, action, timeMs, beat, capabilities } = props;
  const { tr } = useI18n();
  const clip = source.actions?.[action];
  const art = source.representations[rep];
  const axis = art.kind === 'surface' ? art.nodes[part].axis : null;
  const sharedAxis = Object.values(source.representations).every(r => r.kind === 'pixels' || r.nodes[part].axis);
  const track = clip && jointTrack(clip, rep, part);
  const local = Object.values(clip?.representation_tracks ?? {}).some(m => Object.hasOwn(m, part));
  const shared = clip?.tracks?.[part];
  const modes: Mode[] = [];
  const [selected, setSelected] = useState<Mode>();
  const labels = {
    beat: tr('Drawing beat · Shared angle', '绘图节拍 · 共享角度'),
    shared: tr('Key · Shared angle', '独立关键帧 · 共享角度'),
    local: tr('Key · Local angle', '独立关键帧 · 仅当前表示的角度'),
    trs: tr('Key · Local 3D transform', '独立关键帧 · 当前表示的三维变换'),
  };
  if (!local && !shared && sharedAxis && (!clip || timeMs === clip.beats_ms[beat])) modes.push('beat');
  if (clip && capabilities?.source_versions.includes(3) && capabilities.key_ops.length) {
    if (track?.kind !== 'trs' && capabilities.track_kinds.includes('angle')) {
      if (!local && sharedAxis) modes.push('shared');
      if (axis || art.kind === 'pixels') modes.push('local');
    }
    if (art.kind === 'surface' && (axis || !source.parts[part].limits_deg) && capabilities.track_kinds.includes('trs')) {
      modes.push('trs');
    }
  }
  if (!modes.length) return <small>{tr(
    'No supported track here. Choose another joint or add a hinge axis.',
    '当前部件没有可用轨道，请切换部件或添加关节轴。'
  )}</small>;
  const mode = selected && modes.includes(selected) ? selected : modes[0];
  const seed = track?.keys.filter(k => k.ms <= timeMs).at(-1);
  return <>
    {clip && <Field label={tr('Motion track', '动作轨道')}>
      <select className="vx-input" value={mode} onChange={e => setSelected(e.target.value as Mode)}>
        {modes.map(key => <option key={key} value={key}>{labels[key]}</option>)}
      </select>
    </Field>}
    {mode !== 'beat' && source.schema_version === 2 &&
      <small>{tr('Creates a v3 draft. Drawing beats stay fixed.', '将生成 v3 草稿，绘图节拍保持不变。')}</small>}
    {(mode === 'trs' || mode === 'local') && (shared || clip?.angles_deg?.[part]) &&
      <small>{tr('Splits the shared track. Other views keep their keys.', '共享轨道将拆分，其他表示保留原关键帧。')}</small>}
    <KeyEditor key={mode + timeMs} {...props} mode={mode} seed={seed} axis={axis} />
  </>;
}

function rotation(axis: XYZ, degrees: number): Quaternion {
  const half = degrees * Math.PI / 360;
  const f = Math.sin(half) / Math.hypot(...axis);
  return [axis[0] * f, axis[1] * f, axis[2] * f, Math.cos(half)];
}

function KeyEditor(props: ToolProps & {
  mode: Mode; seed?: VoxletAngleKey | VoxletTrsKey; axis?: XYZ | null;
}) {
  const { source, part, action, beat, timeMs: ms, onTrial, onPreview, mode, seed, axis } = props;
  const { tr } = useI18n();
  const clip = source.actions?.[action];
  const spec = source.parts[part];
  const locked = spec.locked?.includes('motion');
  const initial = seed && 'deg' in seed ? seed.deg : 0;
  const transform = seed && 'translation' in seed ? seed : undefined;
  const [degrees, setDegrees] = useState(initial);
  const [translation, setTranslation] = useState<XYZ>(transform?.translation ?? [0, 0, 0]);
  const [scale, setScale] = useState<XYZ>(transform?.scale ?? [1, 1, 1]);
  const [quat, setQuat] = useState<Quaternion>(() =>
    transform?.rotation_quat ?? (axis ? rotation(axis, initial) : [0, 0, 0, 1]));
  const [name, setName] = useState('');
  const [duration, setDuration] = useState(800);
  const [previewing, setPreviewing] = useState(false);
  const preview = useRef(onPreview);
  preview.current = onPreview;
  useEffect(() => {
    if (previewing) return () => preview.current(part, null);
  }, [previewing, part]);

  const validAngle = (n: number) => Number.isFinite(n) &&
    (!spec.limits_deg || (n >= spec.limits_deg[0] && n <= spec.limits_deg[1]));
  const [min, max] = spec.limits_deg ?? [Math.min(-180, initial), Math.max(180, initial)];
  const norm = Math.hypot(...quat);
  const unit = Math.abs(norm * norm - 1) <= 1e-4;
  const valid = mode === 'trs'
    ? unit && translation.every(Number.isFinite) && scale.every(n => Number.isFinite(n) && n > 0)
    : validAngle(degrees);
  const exists = Object.hasOwn(source.actions ?? {}, name);
  const create = validId(name) && name !== '__rest' && !exists &&
    Number.isInteger(duration) && duration >= 16 && duration <= 0xffffffff;
  const endpoint = ms === 0 || ms === clip?.beats_ms.at(-1);
  const current = seed?.ms === ms;
  const op = current ? 'update_key' : 'insert_key';
  const supported = props.capabilities?.key_ops;
  const local = mode === 'local' || mode === 'trs';

  function rotate(value: number) {
    setDegrees(value);
    if (!axis || !validAngle(value)) return setPreviewing(false);
    onPreview(part, rotation(axis, value));
    setPreviewing(true);
  }

  function trial(edit: VoxletAuthorEdit) {
    setPreviewing(false);
    onTrial([edit]);
  }

  function write() {
    if (mode === 'trs') {
      trial({ op, part, action, local: true, key: { ms, translation, rotation_quat: quat, scale } });
    } else if (mode !== 'beat') {
      trial({ op, part, action, local, key: { ms, deg: degrees } });
    } else if (!clip) {
      trial({ op: 'animate', part, action: name, beats_ms: [0, Math.floor(duration / 2), duration],
        angles_deg: [0, degrees, 0], looped: true });
    } else if (clip.angles_deg?.[part]) {
      trial({ op: 'angle', part, action, beat, degrees });
    } else {
      const last = clip.beats_ms.length - 1;
      const angles_deg = clip.beats_ms.map((_, i) =>
        i === beat || (clip.looped && endpoint && (i === 0 || i === last)) ? degrees : 0);
      trial({ op: 'animate', part, action, beats_ms: clip.beats_ms, looped: clip.looped, angles_deg });
    }
  }

  return <>
    {!clip && !locked && <>
      <small>{tr('New loop · Rest → angle → rest', '新建循环动作 · 静止 → 旋转 → 静止')}</small>
      <div className="vx-edit-row">
        <Field label={tr('Action ID', '动作 ID')}>
          <input className="vx-input" value={name} onChange={e => setName(e.target.value)} />
        </Field>
        <NumberField label={tr('Duration · ms', '时长 · ms')} min={16} step={1} value={duration} set={setDuration} />
      </div>
      {exists && <small role="alert">{tr('This ID is already in use.', '该动作 ID 已被占用。')}</small>}
    </>}
    {mode !== 'beat' && !current && seed &&
      <small>{tr('Starting values from', '初值取自')} {seed.ms} ms</small>}
    {mode === 'trs' ? <>
      <small>{tr('Translation · Parent space', '位移 · 父部件坐标系')}</small>
      <Vector labels={['X', 'Y', 'Z']} value={translation} set={setTranslation} />
      <small>{tr('Rotation · Unit quaternion', '旋转 · 单位四元数')}</small>
      {spec.limits_deg && <small>{tr('Hinge axis', '关节轴')} {axis?.join(', ')} · {min}° – {max}°</small>}
      <Vector labels={['X', 'Y', 'Z', 'W']} value={quat} set={q => { setQuat(q); setPreviewing(false); }} />
      {!unit && <button type="button" className="vx-btn" disabled={!Number.isFinite(norm) || !norm}
        onClick={() => setQuat([quat[0] / norm, quat[1] / norm, quat[2] / norm, quat[3] / norm])}>
        {tr('Normalize quaternion', '归一化四元数')}
      </button>}
      <small>{tr('Scale · Relative to rest', '缩放 · 相对静止姿态')}</small>
      <Vector labels={['X', 'Y', 'Z']} value={scale} set={setScale} min={0} />
      {!valid && <small role="alert">{tr('Use finite values, a unit rotation and positive scale.', '请输入有限数值，旋转需为单位四元数，缩放需大于零。')}</small>}
      <button type="button" className="vx-btn" disabled={!unit} onClick={() => {
        if (!previewing) onPreview(part, quat);
        setPreviewing(!previewing);
      }}>{previewing ? tr('Clear preview', '清除预览') : tr('Preview rotation only', '仅预览旋转')}</button>
    </> : <>
      <NumberField label={tr('Angle · degrees', '旋转角度 · °')} value={degrees} set={rotate}
        min={spec.limits_deg?.[0]} max={spec.limits_deg?.[1]} />
      <Slider min={min} max={max} step={0.5} value={valid ? degrees : 0}
        onChange={rotate} disabled={props.busy} ariaLabel={tr('Rotate', '旋转')} />
      {!valid && <small role="alert">{tr('Enter an angle within joint limits.', '请输入关节限制内的角度。')}</small>}
      {axis && <button type="button" className="vx-btn" disabled={!previewing}
        onClick={() => setPreviewing(false)}>{tr('Clear live rotation', '清除实时旋转预览')}</button>}
    </>}
    {!locked && (mode === 'beat' ? (
      <Apply disabled={!valid || (!clip && !create) || degrees === initial} run={write}>
        {seed ? tr('Adjust beat', '修改节拍') : clip ? tr('Add angle track', '添加旋转轨道') : tr('Create action', '创建动作')}
      </Apply>
    ) : endpoint && !current ? (
      <small>{tr('Choose an interior time. The compiler adds both endpoints.', '请选择动作中间的时间，编译器会自动补齐首尾帧。')}</small>
    ) : <>
      {endpoint && clip?.looped && <small>{tr('Loop endpoints change together.', '循环动作的首尾关键帧会一起更新。')}</small>}
      <div className="vx-edit-row">
        {supported?.includes(op) && <Apply disabled={!valid} run={write}>
          {current ? tr('Update key', '修改关键帧') : tr('Insert key', '插入关键帧')}
        </Apply>}
        {current && !endpoint && supported?.includes('remove_key') &&
          <button type="button" className="vx-btn" onClick={() => trial({ op: 'remove_key', part, action, local, ms })}>
            {tr('Remove key', '删除关键帧')}
          </button>}
      </div>
    </>)}
  </>;
}
