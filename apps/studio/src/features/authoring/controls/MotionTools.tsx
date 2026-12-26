import { useState } from 'react';
import type { VoxletAuthorEdit, VoxletMotionSampleTime, VoxletParticleSurface, VoxletPixelLayers } from '@voxlet/web';
import { useI18n } from '../../../shared';
import { Apply, Field, validId, Vector, type ToolProps, type XY, type XYZ } from './fields';
import { MotionKeys } from './MotionKeys';

function NamePose({ layer, action, beat, onTrial }: ToolProps & { layer: VoxletPixelLayers['layers'][number] }) {
  const { tr } = useI18n();
  const key = layer.keys?.[action]?.[beat];
  const [pose, setPose] = useState('');
  const [frame, setFrame] = useState(key?.frame ?? 0);
  const [shift, setShift] = useState<XY>(key?.shift ?? [0, 0]);
  const [hidden, setHidden] = useState(key?.hidden ?? false);
  const exists = Object.hasOwn(layer.poses ?? {}, pose);
  return (
    <details>
      <summary>{tr('Name a drawing for transfer', '命名姿态以供迁移')}</summary>
      <div className="vx-edit-stack">
        <Field label={tr('Pose ID', '姿态 ID')}>
          <input className="vx-input" value={pose} onChange={e => setPose(e.target.value)} />
        </Field>
        <Field label={tr('Source frame', '源帧')}>
          <select className="vx-input" value={frame} onChange={e => setFrame(Number(e.target.value))}>
            {layer.frames.map((_, i) => <option key={i}>{i}</option>)}
          </select>
        </Field>
        <Vector labels={['X · px', 'Y · px']} value={shift} set={setShift} />
        <label><input type="checkbox" checked={hidden} onChange={e => setHidden(e.target.checked)} />
          {tr('Hidden', '隐藏图层')}</label>
        <Apply disabled={!validId(pose) || !shift.every(Number.isFinite)}
          run={() => onTrial([{ op: 'name_pose', part: layer.part, pose, key: { frame, shift, hidden } }])}>
          {exists ? tr('Update pose', '更新已有姿态') : tr('Name pose', '命名姿态')}
        </Apply>
      </div>
    </details>
  );
}

export function MotionTools(props: ToolProps) {
  const { source, rep, part, action, beat, timeMs, times, onQuery } = props;
  const { tr } = useI18n();
  const art = source.representations[rep];
  const clip = source.actions?.[action];
  const drawing = clip?.looped && timeMs === clip.beats_ms.at(-1) ? 0 : beat;
  const layer = art.kind === 'pixels' ? art.layers.find(l => l.part === part) : undefined;
  const [sample, setSample] = useState<VoxletMotionSampleTime>();

  async function trace() {
    const result = await onQuery({
      op: 'trace', rep, marker: { part }, action,
      times_ms: times.includes(timeMs) ? times : [...times, timeMs].sort((a, b) => a - b),
    });
    const samples = result?.evidence?.samples;
    if (result?.revision === props.revision && Array.isArray(samples)) {
      setSample(samples.find(s => s.time_ms === timeMs));
    }
  }

  return (
    <>
      {clip && <button type="button" className="vx-btn" onClick={trace}>
        {tr('Trace keys & beats', '追踪关键帧与节拍')}
      </button>}
      {sample?.time_ms === timeMs && <small>
        {sample.time_ms} ms · {tr('Drawing', '绘图节拍')} {sample.sampled_beat} · {sample.source_keys?.join(', ') || tr('Between keys', '帧间采样')}
      </small>}
      {layer && !source.parts[part].locked?.includes('motion') && (
        <NamePose key={drawing} {...props} beat={drawing} layer={layer} />
      )}
      <MotionKeys {...props} />
    </>
  );
}

export function JointTools({ part, surface, source, onTrial }: ToolProps & { surface: VoxletParticleSurface }) {
  const { tr } = useI18n();
  const spec = source.parts[part];
  const node = surface.nodes[part];
  const [parent, setParent] = useState(spec.parent ?? '');
  const [move, setMove] = useState(false);
  const [pivot, setPivot] = useState<XYZ>(node.offset ?? [0, 0, 0]);
  const [addAxis, setAddAxis] = useState(!!node.axis);
  const [axis, setAxis] = useState<XYZ>(node.axis ?? [0, -1, 0]);
  const [limited, setLimited] = useState(!!spec.limits_deg);
  const [limits, setLimits] = useState<XY>(spec.limits_deg ?? [-90, 90]);
  const binding = node.binding;
  const [blend, setBlend] = useState(binding?.kind === 'blend');
  const [start, setStart] = useState<XYZ>(binding?.kind === 'blend' ? binding.start : [0, 0, -1]);
  const [end, setEnd] = useState<XYZ>(binding?.kind === 'blend' ? binding.end : [0, 0, 1]);

  if (spec.locked?.includes('motion')) return <small>{tr('This joint is locked.', '关节动作已锁定。')}</small>;
  const parents = Object.keys(source.parts).filter(id => {
    for (let p: string | null | undefined = id; p; p = source.parts[p].parent) {
      if (p === part) return false;
    }
    return true;
  });
  const valid = (!move || pivot.every(Number.isFinite)) && (!addAxis || (axis.every(Number.isFinite) && axis.some(Boolean)))
    && (!limited || (limits.every(Number.isFinite) && limits[0] <= 0 && limits[1] >= 0));
  const changed = parent !== (spec.parent ?? '') || (move && pivot.some((v, i) => v !== (node.offset?.[i] ?? 0)))
    || (addAxis && axis.some((v, i) => v !== node.axis?.[i]))
    || (limited ? limits.some((v, i) => v !== spec.limits_deg?.[i]) : !!spec.limits_deg);
  const edit: VoxletAuthorEdit = {
    op: 'set_joint', part, parent: parent || null, axis: addAxis ? axis : undefined,
    pivot: move ? pivot : undefined, limits_deg: limited ? limits : null,
  };
  return (
    <>
      {Object.keys(source.representations).length === 1 && binding?.kind !== 'blend' ? (
        <>
          <Field label={tr('Parent', '父部件')}>
            <select className="vx-input" value={parent} onChange={e => { setParent(e.target.value); setMove(false); }}>
              <option value="">{tr('Root', '根节点')}</option>
              {parents.map(id => <option key={id} value={id}>{id}</option>)}
            </select>
          </Field>
          {!node.axis && <label><input type="checkbox" checked={addAxis} onChange={e => setAddAxis(e.target.checked)} />
            {tr('Add hinge axis', '添加关节轴')}</label>}
          {addAxis && <Vector labels={['X', 'Y', 'Z'].map(s => tr('Axis ', '轴 ') + s)} value={axis} set={setAxis} />}
          <label><input type="checkbox" checked={move} onChange={e => setMove(e.target.checked)} />
            {tr('Move pivot in parent space', '在父部件坐标系内移动支点')}</label>
          {move && <Vector labels={['X', 'Y', 'Z']} value={pivot} set={setPivot} />}
          <label><input type="checkbox" checked={limited} onChange={e => setLimited(e.target.checked)} />
            {tr('Limit rotation', '限制角度')}</label>
          {limited && <Vector labels={[tr('Min °', '最小角度'), tr('Max °', '最大角度')]} value={limits} set={setLimits} />}
          <Apply disabled={!valid || !changed} run={() => onTrial([edit])}>{tr('Update joint', '更新关节')}</Apply>
        </>
      ) : <small>{tr('Pivot edits require a single surface and a rigid subtree.', '支点编辑要求单一表面表示和刚性子树。')}</small>}
      {spec.parent && (
        <details>
          <summary>{tr('Skin binding', '蒙皮绑定')}</summary>
          <div className="vx-edit-stack">
            <label><input type="checkbox" checked={blend} onChange={e => setBlend(e.target.checked)} />
              {tr('Blend with parent', '与父部件混合')}</label>
            {blend && (
              <>
                <Vector labels={['X₀', 'Y₀', 'Z₀']} value={start} set={setStart} />
                <Vector labels={['X₁', 'Y₁', 'Z₁']} value={end} set={setEnd} />
              </>
            )}
            <Apply disabled={blend && (![...start, ...end].every(Number.isFinite) || start.every((v, i) => v === end[i]))}
              run={() => onTrial([{ op: 'bind', part, binding: blend ? { kind: 'blend', start, end } : { kind: 'rigid' } }])}>
              {tr('Update binding', '更新绑定')}
            </Apply>
          </div>
        </details>
      )}
    </>
  );
}
