import { useState } from 'react';
import type { VoxletAuthorResult } from '@voxlet/web';
import { previewAsset, SOURCE_PATHS, sourceLabel, type StudioAsset } from '../../registries';
import { useI18n } from '../../shared';
import { download, loadCatalog } from './library';
import type { Query, Reply, SourceProject, Trial, Version } from './session';
import { sceneCommand, sceneTemplate } from './scene';
import type { Run } from './useCompiler';

interface Props {
  version: Version;
  rep: string;
  busy: boolean;
  draft: boolean;
  run: Run;
  stage: (command: Trial) => void;
  query: (query: Query) => Promise<VoxletAuthorResult | undefined>;
  show: (asset: StudioAsset) => void;
  inspect: (result: VoxletAuthorResult) => void;
}

function SceneEditor({ version, rep, busy, run, show, inspect }: Props) {
  const { tr, lang } = useI18n();
  const [other, setOther] = useState<SourceProject>();
  const [distance, setDistance] = useState(64);
  const [custom, setCustom] = useState('');
  const [output, setOutput] = useState<Reply>();
  const template = sceneTemplate(version, rep, distance, other?.source);
  const [mixed, setMixed] = useState(false);
  function selectOther(path: string) {
    setOutput(undefined);
    if (!path) setOther(undefined);
    else void run(async () => {
      const project = await loadCatalog(path);
      if (!Object.keys(project.source?.representations ?? {}).length) {
        throw new Error(tr('No representations in this source.', '所选源文件没有可用的表现形式。'));
      }
      setOther(project);
    });
  }

  function compose() {
    void run(async send => {
      const scene = sceneCommand(version, template, custom, other?.source);
      const reply = await send(scene.message);
      const bytes = reply.files.get('scene.vxc');
      if (!bytes) throw new Error('Missing scene.vxc');
      setMixed(scene.mixed);
      setOutput(reply);
      inspect(reply.result);
      show(previewAsset(scene.cast.id, bytes, scene.surface, scene.notice, Object.keys(scene.cast.actors)[0]));
    });
  }

  return <details className="vx-card">
    <summary>{tr('Compose & inspect a scene', '组合场景与空间检查')}</summary>
    <div className="vx-stack">
      <label>{tr('Second actor', '第二个角色')}
        <select className="vx-input" disabled={busy} value={other?.path ?? ''} onChange={e => selectOther(e.target.value)}>
          <option value="">{tr('Reuse this version', '复用当前版本')}</option>
          {SOURCE_PATHS.map(p => <option key={p} value={p}>{sourceLabel(p, lang)}</option>)}
        </select>
      </label>
      <label>{tr('Spacing', '角色间距')}
        <input className="vx-input" type="number" disabled={busy || !!custom} value={distance}
          onChange={e => { setDistance(Number(e.target.value)); setOutput(undefined); }} />
      </label>
      <details>
        <summary>{tr('Actors, cameras & probes', '角色、镜头与探针')}</summary>
        <small>{tr('Use directory “current” for the open source and “other” for the second selection. Reset to rebuild the template.',
          '用目录名 current 引用当前源文件，用 other 引用第二个素材。点击还原可按当前选择重新生成模板。')}</small>
        <textarea disabled={busy} aria-label="Scene JSON" rows={10} value={custom || JSON.stringify(template, null, 2)}
          onChange={e => { setCustom(e.target.value); setOutput(undefined); }} />
        <button className="vx-btn" disabled={busy} onClick={() => { setCustom(''); setOutput(undefined); }}>{tr('Reset', '还原')}</button>
      </details>
      <button className="vx-btn" disabled={busy} onClick={compose}>{tr('Compose & measure', '生成场景并测量')}</button>
      {output && mixed && <small>{tr('Check mixed 2D/3D visibility in the render.', '混合 2D 和 3D 的可见性需要在渲染画面中确认。')}</small>}
      {output && <div className="vx-author-row">
        {Array.from(output.files, ([path, bytes]) => <button key={path} className="vx-btn"
          onClick={() => download(path, bytes)}>{path}</button>)}
      </div>}
    </div>
  </details>;
}

export function Tools(props: Props) {
  const { version, rep, query, stage, busy, draft } = props;
  const { tr } = useI18n();
  const [budget, setBudget] = useState(3);
  const [input, setInput] = useState('{"op":"describe"}');
  const [error, setError] = useState('');

  function execute() {
    setError('');
    try {
      const parsed = JSON.parse(input);
      if (parsed.op === 'trial') {
        if (draft) throw new Error(tr('Resolve the draft first', '请先处理当前草稿'));
        stage({ op: 'trial', base_revision: version.revision, changes: parsed.changes, add_goals: parsed.add_goals });
      } else {
        void query(parsed);
      }
    } catch (err) { setError(String(err)); }
  }

  return <>
    <SceneEditor {...props} />
    <details className="vx-card">
      <summary>{tr('Queries, edits & repair', '查询、批量试改与修复')}</summary>
      <div className="vx-stack">
        {!draft && <div className="vx-author-row">
          <label>{tr('Attempts', '尝试次数')}</label>
          <input className="vx-input" aria-label={tr('Repair budget', '修复次数上限')} type="number"
            min={1} max={65535} step={1} value={budget} onChange={e => setBudget(Number(e.target.value))} />
          <button className="vx-btn" disabled={busy || !Number.isInteger(budget) || budget < 1 || budget > 65535}
            onClick={() => stage({ op: 'repair', base_revision: version.revision, budget })}>{tr('Repair', '试修复')}</button>
        </div>}
        <small>{tr('Entity query or trial for this revision', '当前版本的实体查询或试改命令')}</small>
        <div className="vx-author-row">
          <button className="vx-btn" onClick={() => setInput('{"op":"describe"}')}>{tr('Describe', '结构')}</button>
          <button className="vx-btn" onClick={() => setInput(JSON.stringify({
            op: 'source', rep, part: Object.keys(version.source.parts)[0],
          }, null, 2))}>{tr('Source', '源数据')}</button>
          {!draft && <button className="vx-btn" onClick={() => setInput(JSON.stringify({
            op: 'trial', changes: [{ rep, ops: [] }], add_goals: { rules: {} },
          }, null, 2))}>{tr('Batch', '批量')}</button>}
        </div>
        <textarea aria-label="Entity JSON" rows={7} value={input} spellCheck={false} onChange={e => setInput(e.target.value)} />
        {error && <span role="alert" className="err">{error}</span>}
        <button className="vx-btn" disabled={busy} onClick={execute}>{tr('Run', '执行')}</button>
      </div>
    </details>
  </>;
}
