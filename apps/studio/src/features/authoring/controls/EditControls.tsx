import { useMemo, useState } from 'react';
import { SegmentedControl, useI18n } from '../../../shared';
import { Field, NumberField, type EditControlsProps } from './fields';
import { motionTimes } from './keyframes';
import { PixelTools, pixelFrames } from './PixelTools';
import { ParticleTools } from './ParticleTools';
import { MotionTools, JointTools } from './MotionTools';
import { TransferTools } from './TransferTools';
import './controls.css';

type Tool = 'art' | 'motion' | 'joint' | 'transfer';

export function EditControls(props: EditControlsProps) {
  const { source, rep, busy, onQuery, onSeek } = props;
  const { tr } = useI18n();
  const art = source.representations[rep];
  const frames = useMemo(() => pixelFrames(props.locations), [props.locations]);
  const names = Object.keys(source.parts);
  const actions = Object.keys(source.actions ?? {});
  const [tool, setTool] = useState<Tool>('art');
  const [part, setPart] = useState(() => {
    if (art.kind === 'surface') return names.find(id => Object.keys(art.nodes[id].patches ?? {}).length) ?? names[0];
    const drawn = frames.find(f => f.action === '__rest')?.parts;
    const editable = art.layers.filter(l => !source.parts[l.part].locked?.includes('color'));
    return editable.find(l => drawn?.[l.part].runs.length)?.part ?? editable[0]?.part ?? names[0];
  });
  const [action, setAction] = useState('__rest');
  const [position, setPosition] = useState(0);
  const [invalidTime, setInvalidTime] = useState<number>();
  const clip = source.actions?.[action];
  const beats = clip?.beats_ms ?? [0];
  const duration = beats[beats.length - 1];
  const timed = !!clip && (tool === 'motion' || (tool === 'art' && art.kind === 'surface')) &&
    (source.schema_version === 3 || props.capabilities?.source_versions.includes(3));
  const samples = useMemo(() => motionTimes(source, rep, action, part), [source, rep, action, part]);
  const times = timed ? samples : beats;
  const beat = Math.max(0, beats.filter(ms => ms <= position).length - 1);
  const timeMs = timed ? position : beats[beat];
  const valid = !timed || invalidTime === undefined;
  function seek(ms: number) {
    if (!Number.isInteger(ms) || ms < 0 || ms > duration) return setInvalidTime(ms);
    setInvalidTime(undefined);
    setPosition(ms);
    onSeek(action, ms);
  }
  const { role, locked = [] } = source.parts[part];
  const params = { ...props, part, action, beat, timeMs, times };
  const tools = [
    { value: 'art' as const, label: art.kind === 'pixels' ? tr('Pixels', '像素') : tr('Surface', '粒子') },
    { value: 'motion' as const, label: tr('Motion', '动作') },
    ...(art.kind === 'surface' ? [{ value: 'joint' as const, label: tr('Joint', '关节') }] : []),
    { value: 'transfer' as const, label: tr('Transfer', '迁移') },
  ];
  const locks = { motion: tr('motion', '动作'), color: tr('color', '颜色'), shape: tr('shape', '形状') };
  return (
    <fieldset className="vx-edit" disabled={busy} aria-label={tr('Edit entity', '编辑实体')}>
      <SegmentedControl<Tool> fullWidth options={tools} value={tool} onChange={next => {
        setTool(next);
        setInvalidTime(undefined);
      }} disabled={busy}
        ariaLabel={tr('Editing tools', '编辑工具')} />
      {tool !== 'transfer' && (
        <>
          <div className="vx-edit-row">
            <Field label={tr('Part', '部件')}>
              <select className="vx-input" value={part} onChange={e => setPart(e.target.value)}>
                {names.map(id => <option key={id} value={id}>{id} · {source.parts[id].role}</option>)}
              </select>
            </Field>
            <button className="vx-btn" type="button" title={role}
              onClick={() => onQuery({ op: 'describe', selector: { id: part } })}>{tr('Inspect', '查看详情')}</button>
          </div>
          {locked.length > 0 && <small>{tr('Locked · ', '已锁定 · ')}{locked.map(field => locks[field]).join(' / ')}</small>}
        </>
      )}
      {tool !== 'joint' && (
        <div className="vx-edit-row">
          <Field label={tr('Action', '动作')}>
            <select className="vx-input" value={action} onChange={e => {
              setAction(e.target.value);
              setPosition(0);
              setInvalidTime(undefined);
              onSeek(e.target.value, 0);
            }}>
              <option value="__rest">{tr('Rest pose', '静止姿态')}</option>
              {actions.map(id => <option key={id} value={id}>{id}</option>)}
            </select>
          </Field>
          {tool !== 'transfer' && (
            <>
              <Field label={timed ? tr('Key / beat', '关键帧或节拍') : tr('Beat', '节拍')}>
                <select className="vx-input" value={times.includes(timeMs) ? timeMs : ''} onChange={e => seek(Number(e.target.value))}>
                  {timed && !times.includes(timeMs) && <option value="" disabled>{tr('Custom', '自定')}</option>}
                  {times.map((ms, i) => <option key={ms} value={ms}>{timed ? '' : i + ' · '}{ms} ms</option>)}
                </select>
              </Field>
              {!timed && <button className="vx-btn" type="button" onClick={() => seek(timeMs)}>{tr('Seek', '定位')}</button>}
            </>
          )}
        </div>
      )}
      {timed && <div className="vx-edit-row">
        <NumberField label={tr('Time · ms', '时间 · 毫秒')} value={invalidTime ?? timeMs} set={seek} min={0} max={duration} step={1} />
        <button className="vx-btn" type="button" disabled={!valid} onClick={() => seek(timeMs)}>{tr('Seek', '定位')}</button>
      </div>}
      {!valid && <small role="alert">{tr('Whole milliseconds', '请输入整数毫秒')} · 0–{duration}</small>}
      <fieldset className="vx-edit" disabled={!valid}
        key={tool === 'transfer' ? tool : JSON.stringify([part, action, tool === 'motion' ? null : timeMs])}>
        {tool === 'art' && (art.kind === 'pixels'
          ? <PixelTools {...params} pixels={art} frames={frames} />
          : <ParticleTools {...params} surface={art} />)}
        {tool === 'motion' && <MotionTools {...params} />}
        {tool === 'joint' && art.kind === 'surface' && <JointTools {...params} surface={art} />}
        {tool === 'transfer' && <TransferTools {...params} />}
      </fieldset>
    </fieldset>
  );
}
