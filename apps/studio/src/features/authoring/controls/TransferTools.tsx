import { useRef, useState } from 'react';
import type { VoxletActionPattern, VoxletAuthorPolicy } from '@voxlet/web';
import { useI18n } from '../../../shared';
import { download } from '../library';
import { Apply, Field, validId, type Changes, type ToolProps } from './fields';

interface Plan {
  status: 'can_generate';
  binding: Record<string, string>;
  changes: Changes;
  add_goals: VoxletAuthorPolicy;
  pixel_only_parts: string[];
  goal_scope: { rep: string; part: string }[];
}

export function TransferTools({ source, action, revision, onQuery, onTransfer }: ToolProps) {
  const { tr } = useI18n();
  const picker = useRef<HTMLInputElement>(null);
  const [name, setName] = useState('');
  const [pattern, setPattern] = useState<VoxletActionPattern>();
  const [plan, setPlan] = useState<Plan>();
  const [message, setMessage] = useState('');
  const clip = source.actions?.[action];
  const timed = !!clip && !!(Object.keys(clip.tracks ?? {}).length || Object.keys(clip.representation_tracks ?? {}).length);
  const exists = Object.hasOwn(source.actions ?? {}, name);
  const invalid = !validId(name) || name === '__rest' || exists;

  async function exportPattern() {
    setMessage('');
    const result = await onQuery({ op: 'action', action });
    if (result?.revision !== revision) return;
    const template = result.evidence?.pattern;
    if (!template) {
      setMessage(String(result.evidence?.transfer_blocked ?? tr('No pattern.', '无可迁移的模板。')));
      return;
    }
    download(source.entity_id + '-' + action + '.motion.json', { action, pattern: template });
  }

  async function loadPattern(file: File) {
    setPlan(undefined);
    setMessage('');
    setPattern(undefined);
    try {
      const data = JSON.parse(await file.text());
      const template = data?.pattern ?? data;
      if (!Array.isArray(template?.beats_ms) || !template.tracks || typeof template.tracks !== 'object') {
        throw new Error(tr('Choose an exported motion pattern.', '请选择已导出的动作模板。'));
      }
      setPattern(template);
      setName(typeof data.action === 'string' ? data.action : '');
    } catch (error) {
      setMessage(String(error));
    }
  }

  async function resolve() {
    setPlan(undefined);
    setMessage('');
    if (!pattern || invalid) return;
    const result = await onQuery({ op: 'action', action: name, pattern });
    if (result?.revision !== revision) return;
    const evidence = result.evidence;
    if (evidence?.status === 'can_generate' && Array.isArray(evidence.changes)) {
      setPlan(evidence as unknown as Plan);
    } else {
      setMessage(String(evidence?.reason ?? tr('No matching tracks.', '无法匹配动作轨道。')));
    }
  }

  return (
    <>
      <small>{tr('Export a gesture, then import it on the target entity.', '从原实体导出动作模板，再在目标实体中导入。')}</small>
      {timed && <small>{tr('Beat patterns cannot carry independent keys.', '节拍模板无法保留独立关键帧。')}</small>}
      <div className="vx-edit-row">
        <button type="button" className="vx-btn" disabled={action === '__rest' || timed} onClick={exportPattern}>
          {tr('Export pattern', '导出动作模板')}
        </button>
        <button type="button" className="vx-btn" onClick={() => picker.current?.click()}>{tr('Import', '导入模板')}</button>
        <input hidden type="file" accept=".json" ref={picker} onChange={e => {
          const file = e.target.files?.[0];
          e.target.value = '';
          if (file) void loadPattern(file);
        }} />
      </div>
      {pattern && (
        <>
          <small>{Object.keys(pattern.tracks).length}{tr(' tracks · ', ' 条轨道 · ')}
            {pattern.beats_ms.length}{tr(' beats', ' 个关键帧')}</small>
          <Field label={tr('New action ID', '新动作 ID')}>
            <input className="vx-input" value={name} onChange={e => {
              setName(e.target.value);
              setPlan(undefined);
              setMessage('');
            }} />
          </Field>
          {exists && <small role="alert">{tr('This action exists. Choose a new ID.', '动作已存在，请使用新的 ID。')}</small>}
          <button type="button" className="vx-btn" disabled={invalid} onClick={resolve}>{tr('Match parts', '匹配部件')}</button>
        </>
      )}
      {message && <small role="alert">{message}</small>}
      {plan && (
        <>
          <div>
            {Object.entries(plan.binding).map(([from, to]) => (
              <div key={from}>{from} → {to} {plan.pixel_only_parts.includes(to) && tr('(pixel only)', '（仅像素）')}</div>
            ))}
          </div>
          <small>{plan.goal_scope.length}{tr(' tracks to check · ', ' 条轨道需检查 · ')}
            {Object.keys(plan.add_goals.rules ?? {}).length}{tr(' contact rules', ' 条接触规则')}</small>
          <Apply disabled={!onTransfer} run={() => onTransfer?.(plan.changes, plan.add_goals)}>
            {tr('Try transfer', '试用迁移动作')}
          </Apply>
        </>
      )}
    </>
  );
}
