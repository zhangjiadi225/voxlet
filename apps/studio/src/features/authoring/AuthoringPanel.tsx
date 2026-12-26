import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { VoxletAuthorResult } from '@voxlet/web';
import { PREVIEW_ID, previewAsset, type StudioAsset } from '../../registries';
import { useI18n } from '../../shared';
import { EditControls, type EditControlsProps } from './controls';
import { ProjectShelf } from './ProjectShelf';
import { NewSource } from './NewSource';
import { MediaTools } from './MediaTools';
import { Tools } from './Tools';
import { download, saveVersion } from './library';
import { projectFile, type Project, type Trial, type Version, type Workspace } from './session';
import { useCompiler, type Send } from './useCompiler';
import './authoring.css';

interface Props {
  active: boolean;
  scriptedMorph: boolean;
  asset: StudioAsset;
  show: (asset: StudioAsset) => void;
  add: (asset: StudioAsset, activate: boolean) => void;
  onSeek: EditControlsProps['onSeek'];
  onPreview: EditControlsProps['onPreview'];
}

export function AuthoringPanel({ active, scriptedMorph, asset, show, add, onSeek, onPreview }: Props) {
  const { tr } = useI18n();
  const [workspace, setWorkspace] = useState<Workspace>();
  const [rep, setRep] = useState('');
  const { run, busy, error, setError } = useCompiler(workspace, rep);
  const [generation, setGeneration] = useState(0);
  const [saved, setSaved] = useState('');
  const [evidence, setEvidence] = useState<VoxletAuthorResult>();
  const [compare, setCompare] = useState(false);
  const draft = workspace?.draft;
  const version = draft?.version ?? workspace?.base;
  const product = version?.products[rep];
  const art = version?.source.representations[rep];
  const current = useRef({ active, asset });
  current.current = { active, asset };

  useEffect(() => {
    if (!draft) return;
    const warn = (e: BeforeUnloadEvent) => { e.preventDefault(); e.returnValue = true; };
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [draft]);

  const preview = (v: Version, key: string, path?: string) => {
    const item = v.products[key];
    const entity = v.source;
    const next = previewAsset(
      `${entity.display_name || entity.entity_id} · ${key}`,
      v.files.get(item.vxc_path)!, entity.representations[key].kind === 'surface',
      [entity.license, v.revision].filter(Boolean).join(' · '), item.asset.actor_id, path
    );
    next.resolution = item.resolution;
    next.clips = item.clip_ids.map(id => ({
      id, label: id, frames: entity.actions?.[id]?.beats_ms.length ?? 1, previewGif: next.dayImage,
    }));
    return next;
  };

  // Don't take back the stage if the user selected another asset while the worker was busy.
  const canPresent = () => {
    const latest = current.current;
    return latest.active && latest.asset.id === asset.id && latest.asset.bundleBytes === asset.bundleBytes;
  };
  const present = (next: StudioAsset) => {
    if (canPresent()) show(next);
  };

  function display(next: Workspace, key?: string) {
    const v = next.draft?.version ?? next.base;
    const preferred = key && Object.hasOwn(v.products, key) ? key : Object.keys(v.products)[0];
    setCompare(false);
    setWorkspace(next);
    setRep(preferred);
    setSaved('');
    setEvidence(undefined);
    present(preview(v, preferred, next.path));
  }

  async function open(send: Send, project: Project) {
    const result = await send({ kind: 'open', project });
    if (!result.workspace) throw new Error('Missing project');
    display(result.workspace, project.rep);
  }

  async function save(next: Workspace) {
    await saveVersion(next, rep);
    setGeneration(n => n + 1);
    setSaved(tr('Saved locally', '已保存到本机'));
  }

  function stage(command: Trial) {
    if (!workspace || draft) return;
    void run(async send => {
      const reply = await send({ kind: 'step', command });
      if (reply.draft) display({ ...workspace, draft: reply.draft }, rep);
      else setEvidence(reply.result);
    });
  }

  function resolveDraft(accept: boolean) {
    if (!workspace || !draft) return;
    const candidate_revision = draft.version.revision;
    void run(async send => {
      if (accept) {
        // Preserve both revisions before the engine consumes the draft. If the
        // second write fails, replay this record to retry or discard it to undo.
        await saveVersion(workspace, rep);
        setGeneration(n => n + 1);
        const { result } = await send({ kind: 'step', command: {
          op: 'accept', base_revision: workspace.base.revision, candidate_revision,
        } });
        if (result.revision !== candidate_revision) throw new Error('Revision mismatch');
        const base = { ...draft.version, result: { ...draft.version.result, ...result } };
        const next = { base, path: workspace.path };
        display(next, rep);
        await save(next);
      } else {
        await send({ kind: 'step', command: { op: 'discard', candidate_revision } });
        display({ ...workspace, draft: undefined }, rep);
      }
    });
  }

  const query: EditControlsProps['onQuery'] = request => run(async send => {
    if (!version) return;
    const reply = await send({ kind: 'step', command: { op: 'query', request, revision: version.revision } });
    setEvidence(reply.result);
    return reply.result;
  });

  const visible = compare ? workspace?.base : version;
  const showing = !scriptedMorph && !!visible && asset.id === PREVIEW_ID && asset.bundleBytes === visible.files.get(visible.products[rep].vxc_path);
  const evidenceText = useMemo(() => evidence && JSON.stringify(evidence, null, 2), [evidence]);
  const trialText = useMemo(() => draft && JSON.stringify(draft.report, null, 2), [draft]);
  const trial = draft?.report.trial;
  const visual = version?.result.requires_visual_review;
  const stem = version && `${version.source.entity_id}-${rep}-${version.revision}${draft ? '-draft' : ''}`;
  const checks = Object.values((version?.result.checks?.checks ?? {}) as Record<string, { status: string }>);
  const passed = checks.filter(check => check.status === 'pass').length;

  return <div className="vx-author" hidden={!active} aria-busy={busy}>
    {active && <>
      {busy && <div className="status" role="status">{tr('Processing…', '处理中…')}<progress /></div>}
      {error && <div role="alert" className="status err">{error} <button className="vx-btn" onClick={() => setError('')}>×</button></div>}
      <ProjectShelf asset={asset} open={open} run={run} generation={generation} locked={busy || !!draft} />
      {workspace && version && art && product && <>
        <section className="vx-card vx-stack">
          <div className="vx-author-row">
            <strong>{version.source.entity_id}</strong>
            <span className={draft ? 'draft' : 'note'}>{draft ? tr('Draft', '草稿') : tr('Base', '基线')} · {version.revision.slice(0, 8)}</span>
          </div>
          <div className="vx-author-row">
            {Object.keys(version.products).map(key => <button key={key} className="vx-btn"
              data-active={key === rep} disabled={busy} onClick={() => {
                setRep(key);
                setCompare(false);
                setEvidence(undefined);
                show(preview(version, key, workspace.path));
              }}>{key} · {version.source.representations[key].kind === 'surface' ? '3D' : '2D'}</button>)}
          </div>
          <small>{product.resolution} · {version.source.license || tr('License unspecified', '未指定许可')}</small>
          {!showing && <button className="vx-btn vx-btn-primary" disabled={busy} onClick={() => {
            setCompare(false);
            show(preview(version, rep, workspace.path));
          }}>{tr('Show on stage', '回到编辑预览')}</button>}
          <div className="vx-author-row">
            <span className={!checks.length || passed !== checks.length ? 'draft' : 'pass'}>
              {checks.length ? tr(`${passed}/${checks.length} checks passed`, `检查通过 ${passed}/${checks.length}`) : tr('No policy checks', '未配置检查')}
            </span>
            <button className="vx-btn" disabled={busy} onClick={() => void query({ op: 'checks' })}>{tr('Details', '详情')}</button>
          </div>
          {visual && draft && <small className="draft">{tr('External visual review required. Save or export the draft for review.', '需要外部视觉审核。可保存或导出草稿送审。')}</small>}
          {draft && <>
            <small>{trial?.stop} · {tr('Joint changes', '关节影响')} {Object.keys(trial?.joint_impacts ?? {}).length}</small>
            <div className="vx-author-row">
              <button disabled={busy} className="vx-btn" onClick={() => {
                show(preview(compare ? version : workspace.base, rep, workspace.path));
                setCompare(!compare);
              }}>{compare ? tr('See draft', '看草稿') : tr('Compare base', '对比基线')}</button>
              <button className="vx-btn" disabled={busy} onClick={() => resolveDraft(false)}>{tr('Discard', '丢弃')}</button>
              <button className="vx-btn vx-btn-primary" disabled={busy || !trial?.eligible || !!visual || compare}
                onClick={() => resolveDraft(true)}>{tr('Accept', '接受')}</button>
            </div>
            {showing && !compare && trial?.tracks.filter(t => t.rep === rep && t.samples?.some(s => s.beat == null))
              .map(track => <details key={track.action}>
                <summary>{track.action} · {tr('Keys & checks between beats', '节拍间关键帧与检查点')}</summary>
                <div className="vx-author-row">
                  {track.samples?.filter(sample => sample.beat == null).map(sample =>
                    <button className="vx-btn" key={sample.time_ms} disabled={busy}
                      title={sample.source_keys.join(', ')} onClick={() => onSeek(track.action, sample.time_ms)}>
                      {sample.source_keys.length > 0 && '◆ '}{sample.time_ms} ms
                    </button>)}
                </div>
              </details>)}
            <details><summary>{tr('Trial evidence', '试改证据')}</summary>
              <pre>{trialText}</pre>
              <button className="vx-btn" onClick={() => download(`${stem}.trial.json`, draft.report)}>{tr('Export report', '导出报告')}</button>
            </details>
          </>}
          <div className="vx-author-row">
            <button className="vx-btn" disabled={busy} onClick={() => void run(() => save(workspace))}>
              {tr('Save version', '保存版本')}
            </button>
            <button className="vx-btn" onClick={() => download(`${stem}.project.json`, projectFile(workspace, rep))}>{tr('Export project', '导出项目')}</button>
            {saved && <small role="status">{saved}</small>}
          </div>
        </section>
        {!draft && showing && <EditControls key={JSON.stringify([version.revision, rep])}
          source={version.source} rep={rep} revision={version.revision} capabilities={version.result.capabilities}
          locations={art.kind === 'pixels' ? version.files.get(product.asset.locations_path) : undefined}
          busy={busy} onQuery={query}
          onTrial={ops => stage({ op: 'trial', changes: [{ rep, ops }], base_revision: version.revision })}
          onTransfer={(changes, add_goals) => stage({ op: 'trial', changes, add_goals, base_revision: version.revision })}
          onPreview={onPreview} onSeek={onSeek} />}
        <Tools key={JSON.stringify(['tools', version.revision, rep])} version={version} rep={rep} busy={busy} draft={!!draft}
          run={run} query={query} stage={stage} show={present} inspect={setEvidence} />
        {evidence && <details open className="vx-card">
          <summary>{tr('Engine response', '引擎结果')}</summary>
          <pre>{evidenceText}</pre>
          <button className="vx-btn" onClick={() => download(`${stem}.result.json`, evidence)}>{tr('Export', '导出')}</button>
          <button className="vx-btn" onClick={() => setEvidence(undefined)}>{tr('Close', '关闭')}</button>
        </details>}
        <details className="vx-card">
          <summary>{tr('Files & playback', '文件与播放')}</summary>
          <div className="vx-stack">
            <button className="vx-btn" onClick={() => download(`${stem}.json`, version.source)}>entity.json</button>
            <button className="vx-btn" onClick={() => download('checks.json', version.policy)}>checks.json</button>
            <button className="vx-btn" onClick={() => download(`${stem}.checks.json`, version.result.checks)}>{tr('Evidence', '检查报告')}</button>
            {Object.entries({ 'scene.vxc': product.vxc_path, 'asset.vxpack': product.asset.pack_path, 'locations.json': product.asset.locations_path })
              .map(([name, path]) => <button className="vx-btn" key={path}
                onClick={() => download(`${stem}.${name}`, version.files.get(path))}>{name}</button>)}
            {!draft && <button className="vx-btn" onClick={() => add(preview(version, rep, workspace.path), true)}>
              {tr('Add snapshot to library', '将当前版本加入素材库')}
            </button>}
          </div>
        </details>
      </>}
      {!draft && <NewSource busy={busy} run={run} open={open} add={next => add(next, canPresent())} />}
    </>}
    <MediaTools busy={busy} run={run} />
  </div>;
}
