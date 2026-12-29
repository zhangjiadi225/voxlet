import { useState } from 'react';
import type { VoxletSessionReplacement } from '@voxlet/web';
import { useI18n } from '../../../shared';

/** Only edit requests. Sequence IDs, timestamps and receipts stay engine-owned. */
export function InputEditor({ initial, apply, locked }: {
  initial: VoxletSessionReplacement;
  apply: (change: VoxletSessionReplacement) => void;
  locked: boolean;
}) {
  const { tr } = useI18n();
  const [value, update] = useState(initial);
  const [json, setJson] = useState<string>();
  const field = (input: number | string, label: string, change: (next: string) => void,
    limits?: [number, number, number]) =>
    <label className="vx-color-row">{label}<input className="vx-input"
      type={limits ? 'number' : 'text'} value={input} disabled={locked || json != null}
      min={limits?.[0]} max={limits?.[1]} step={limits?.[2]}
      onChange={e => change(e.target.value)} /></label>;

  const edit = value.op === 'host' ? value.edit : null;
  const advanced = value.op === 'effect' || (value.op === 'act' && value.packets.some(p => p.cmd !== 'playActorClip'));
  const draft = json ?? JSON.stringify(value, null, 2);
  const changed = draft !== JSON.stringify(initial, null, 2);
  let parsed: VoxletSessionReplacement | undefined;
  try { parsed = JSON.parse(draft); } catch { /* still typing */ }
  return <>
    {edit?.cmd === 'setActorPoseLayers' && value.op === 'host' &&
      edit.layers.map((layer, i) => <div key={layer.root_bone_id}>{field(layer.weight,
        layer.root_bone_id + ' · ' + tr('Weight', '权重'), v => update({ ...value,
          edit: { ...edit, layers: edit.layers.map((l, j) => i === j ? { ...l, weight: Number(v) } : l) },
        }), [0, 1, 0.05])}</div>)}
    {edit?.cmd === 'setActorJointSprings' && value.op === 'host' &&
      edit.joints.map((joint, i) => <div key={joint.bone_id}>{field(joint.initial_deg,
        joint.bone_id + ' · ' + tr('Start angle', '起始角度'), v => update({ ...value,
          edit: { ...edit, joints: edit.joints.map((j, k) => i === k ? { ...j, initial_deg: Number(v) } : j) },
        }), [joint.rest_deg - joint.max_deg, joint.rest_deg + joint.max_deg, 1])}</div>)}
    {edit?.cmd === 'setLayerFrame' && value.op === 'host' &&
      field(edit.frame ?? '', edit.part + ' · ' + tr('Frame (from 0)', '画帧（从 0 起）'),
        v => update({ ...value, edit: { ...edit, frame: v === '' ? null : Number(v) } }), [0, 65535, 1])}
    {value.op === 'act' && value.packets.map((p, i) => p.cmd === 'playActorClip' &&
      <div key={i}>{field(p.clip_id, p.actor_id + ' · ' + tr('Clip', '动作'), v => update({
        ...value, packets: value.packets.map((packet, j) => i === j ? { ...p, clip_id: v } : packet),
      }))}</div>)}
    <details open={advanced || json != null}>
      <summary>{tr('Request JSON', '操作参数 JSON')}</summary>
      <textarea aria-label={tr('Recorded request', '已录入的操作')} className="vx-input" spellCheck={false}
        value={draft} disabled={locked} onChange={e => setJson(e.target.value)} />
    </details>
    <div className="vx-color-row">
      <button type="button" className="vx-btn" disabled={locked || (!changed && json == null)}
        onClick={() => { update(initial); setJson(undefined); }}>{tr('Reset input', '重置输入')}</button>
      <button type="button" className="vx-btn vx-btn-primary" disabled={locked || !parsed || !changed}
        onClick={() => parsed && apply(parsed)}>{tr('Recalculate copy', '重算副本')}</button>
    </div>
  </>;
}
