import React, { useEffect, useRef, useState } from 'react';
import { SOURCE_PATHS, sourceLabel, type StudioAsset } from '../../registries';
import { useI18n } from '../../shared';
import { deleteVersion, historyKeys, importFiles, loadCatalog, loadVersion } from './library';
import type { ManifestProject, Project } from './session';
import type { Run, Send } from './useCompiler';

export interface SourceProps {
  run: Run;
  open: (send: Send, input: Project) => Promise<void>;
}

export function ProjectShelf({ asset, run, open, generation, locked }: SourceProps & {
  asset: StudioAsset; generation: number; locked: boolean;
}) {
  const { tr, lang } = useI18n();
  const path = asset.sourcePath && SOURCE_PATHS.includes(asset.sourcePath) ? asset.sourcePath : 'voxbot';
  const [choice, setChoice] = useState(path);
  const files = useRef<HTMLInputElement>(null);
  const [manifest, setManifest] = useState<ManifestProject>();
  const missing = manifest && Array.from(manifest.required).find(id => !manifest.blocks.has(id));
  const [history, setHistory] = useState<Awaited<ReturnType<typeof historyKeys>>>([]);
  const [key, setKey] = useState(0);
  const [storageError, setStorageError] = useState(false);
  useEffect(() => setChoice(path), [path]);
  useEffect(() => {
    let live = true;
    historyKeys().then(items => {
      if (live) { setHistory(items); setKey(0); }
    }, () => { if (live) setStorageError(true); });
    return () => { live = false; };
  }, [generation]);

  return <fieldset className="vx-card vx-source" disabled={locked}>
    <div className="vx-author-row">
      <strong>{tr('Editable sources', '可编辑源文件')}</strong>
      <input hidden multiple ref={files} type="file" accept=".json" onChange={e => {
        const picked = Array.from(e.currentTarget.files ?? []);
        e.currentTarget.value = '';
        if (picked.length) void run(async send => {
          const project = await importFiles(picked, manifest);
          if ('source' in project) await open(send, project);
          else setManifest(project);
        });
      }} />
      <button className="vx-btn" onClick={() => files.current?.click()} title={manifest
        ? tr('Add or replace block files or checks.json', '补选或替换分块文件或 checks.json')
        : tr('Project JSON, entity.json or a source manifest, with optional checks.json', '项目 JSON、实体文件或源清单，可同时选择 checks.json')
      }>{manifest ? tr('Add blocks', '选择分块') : tr('Open JSON', '导入 JSON')}</button>
    </div>
    {manifest ? <>
      <small role="status">
        {manifest.revision.slice(0, 8)} · {manifest.blocks.size}/{manifest.required.size} {tr('blocks', '个分块')} · {' '}
        {manifest.policy ? tr('Checks loaded', '已加载检查') : tr('Optional checks.json', '可补选 checks.json')}
      </small>
      {missing && <small>{tr('Select files in sources/blocks, including', '请在 sources/blocks 里选择分块文件，包含')} {missing}.json</small>}
      <div className="vx-author-row">
        <button className="vx-btn vx-btn-primary" disabled={!!missing} onClick={() => void run(async send => {
          await open(send, manifest);
          setManifest(undefined);
        })}>{tr('Import source', '导入源文件')}</button>
        <button className="vx-btn" onClick={() => setManifest(undefined)}>{tr('Cancel', '取消')}</button>
      </div>
    </> : <>
      <div className="vx-author-row">
        <select className="vx-input" aria-label={tr('Source', '源文件')} value={choice} onChange={e => setChoice(e.target.value)}>
          {SOURCE_PATHS.map(item => <option key={item} value={item}>{sourceLabel(item, lang)}</option>)}
        </select>
        <button className="vx-btn vx-btn-primary" onClick={() => void run(async send => open(send, await loadCatalog(choice)))}>
          {tr('Open', '打开')}
        </button>
      </div>
      {history.length > 0 && <details>
        <summary>{tr('Saved locally', '本地版本')} · {history.length}</summary>
        <select className="vx-input" aria-label={tr('Versions', '历史版本')} value={key} onChange={e => setKey(Number(e.target.value))}>
          {history.map(([time, id, rev, state], index) =>
            <option key={time} value={index}>{state === 'draft' ? '✎ ' : ''}{id} · {rev.slice(0, 7)} · {new Date(time).toLocaleString()}</option>)}
        </select>
        <div className="vx-author-row">
          <button className="vx-btn" onClick={() => void run(async send => open(send, await loadVersion(history[key])))}>
            {tr('Restore', '恢复此版本')}
          </button>
          <button className="vx-btn" onClick={() => {
            if (!window.confirm(tr('Delete this saved version?', '删除这个本地版本？'))) return;
            void run(async () => {
              await deleteVersion(history[key]);
              setHistory(await historyKeys());
              setKey(0);
            });
          }}>{tr('Delete', '删除')}</button>
        </div>
      </details>}
      {storageError && <small>{tr('Local storage unavailable. Export a project file.', '本地存储不可用，请导出项目文件。')}</small>}
    </>}
  </fieldset>;
}
