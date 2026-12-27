import React, { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { VoxletInspectionMeta as Meta } from '@voxlet/web';
import { ArrowUpRight, Search } from 'lucide-react';
import {
  AIRMAIL, GROUPS, filterItems, playgroundItems,
  type Group, type PlaygroundItem, type ShowcaseId, type StudioAsset, type StudioExample,
} from '../../registries';
import { assetUrl, localizeAssetLabel, IconClose, IconGrid3, IconPlay, IconSparkles, useI18n } from '../../shared';
import { loadStudioWasm } from '../../shared/studioWasm';
import { createPerformance } from './performance';
import { problemText } from '../../shared/problem';
import type { StudioProject } from './sources';
import { transparentPass } from './sequence';
import { supportsRoles } from './templates';
import { usePreview } from './usePreview';
import type { useStudioProjects } from './useStudioProjects';
import './examples.css';

type Props = {
  assets: StudioAsset[];
  collection: 'loading' | 'ready' | 'missing';
  onAsset: (asset: StudioAsset) => void;
  onDemo: (id: ShowcaseId) => void;
  onDrawing: (source?: string) => void;
  controls: ReturnType<typeof useStudioProjects>;
  meta: Meta | null;
  begin: () => void;
  appendAt?: number;
  apply: (work: StudioProject, at?: number) => void;
};

export function ExampleGallery(props: Props) {
  const [open, setOpen] = useState(false);
  const { tr } = useI18n();
  return <>
    <button type="button" className="vx-btn vx-examples-toggle" aria-haspopup="dialog"
      disabled={!!props.controls.busy} onClick={() => { props.begin(); setOpen(true); }}>
      <IconGrid3 size={13} />{tr('Playground', '演示库')}
    </button>
    {open && createPortal(<GalleryDialog {...props} close={() => setOpen(false)} />, document.body)}
  </>;
}

const groups = Object.keys(GROUPS) as Group[];

function GalleryDialog({ controls, meta, apply, appendAt, close, assets, collection,
  onDemo, onAsset, onDrawing }: Props & { close: () => void }) {
  const { tr, lang } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  const catalog = useMemo(() => playgroundItems(assets, assetUrl, a => localizeAssetLabel(a, 'zh'),
    AIRMAIL, collection === 'ready'), [assets, collection]);
  const [section, setSection] = useState<Group | 'all'>('all');
  const [query, setQuery] = useState('');
  const results = useMemo(() => filterItems(catalog, query), [catalog, query]);
  const sections = useMemo(() => groups.map(key => ({
    key, items: results.filter(item => item.group === key),
  })), [results]);
  const visible = sections.filter(s => s.items.length && (section === 'all' || s.key === section));
  const content = useRef<HTMLDivElement>(null);
  const current = useRef<AbortController | null>(null);
  const [selection, setSelection] = useState<StudioExample>();
  const [work, setWork] = useState<StudioProject>();
  const [error, setError] = useState('');
  const preview = usePreview(reason => setError(problemText(reason, lang)));
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => { current.current?.abort(); node.close(); };
  }, []);

  const select = async (spec: StudioExample) => {
    current.current?.abort();
    preview.stop();
    const controller = new AbortController();
    current.current = controller;
    const { signal } = controller;
    setError('');
    setSelection(spec);
    setWork(undefined);
    try {
      const project = await controls.example(spec, signal);
      signal.throwIfAborted();
      setWork(project);
      await preview.play(project.board, async (size, run) =>
        createPerformance(await loadStudioWasm(), transparentPass(project), size, run));
    } catch (reason) {
      if (!signal.aborted) setError(problemText(reason, lang));
    }
  };
  function browse(group: Group | 'all', text: string) {
    current.current?.abort();
    preview.stop();
    setSelection(undefined);
    setWork(undefined);
    setError('');
    setSection(group);
    setQuery(text);
    content.current?.scrollTo(0, 0);
  }

  function open(item: PlaygroundItem) {
    const action = item.action;
    if (action.type === 'example') return void select(action.example);
    current.current?.abort();
    preview.stop();
    close();
    if (action.type === 'asset') onAsset(action.asset);
    else if (action.type === 'drawing') onDrawing(action.source);
    else onDemo(action.id);
  }

  const incompatible = selection?.effect === 'roles' && meta && !supportsRoles(meta);
  const layered = selection?.effect === 'evolve' && meta?.actors?.some(actor => actor.layerCanvas);
  const canReuse = !!work && meta && !controls.calibration && !incompatible && !layered;
  const hint = incompatible
    ? tr('These outfits need VoxBot 3D. Open a copy to try them.', '三职业需要机器人的挂点与动作。打开副本即可试装。')
    : layered ? tr('Use a sprite or a 3D asset for morphs.', '请选择平面精灵或三维素材来变形。')
    : !selection ? tr('Select a scene to preview it.', '点选画面试播案例。')
    : !work ? tr('Loading example…', '正在载入案例…')
    : canReuse && appendAt == null ? tr('Use keeps your current subject and look.', '套用将保留当前角色和造型。')
    : canReuse ? tr('Use replaces cues. Append keeps them.', '套用会替换分镜，接在末尾会保留原分镜。')
    : tr('Open a copy to edit this scene.', '打开案例副本即可编辑。');

  function tile(item: PlaygroundItem) {
    const demo = item.action.type === 'example';
    const selected = item.action.type === 'example' && item.action.example === selection;
    const title = tr(...item.title);
    const caption = tr(...item.caption);
    const verb = demo ? tr('Preview ', '试播') : item.group === 'drawings' ? tr('Edit ', '编辑') : tr('Open ', '打开');
    const local = item.action.type === 'asset' && item.action.asset.localOnly;
    return <div className="vx-example" key={item.key}>
      <button type="button" onClick={() => open(item)} aria-pressed={demo ? selected : undefined}
        aria-label={verb + title}
        title={title + ' · ' + caption + (local ? tr(' · Non-commercial', ' · 仅限非商业演示') : '')}
        style={{ '--tint': item.tint ?? '#7ea7c4' } as React.CSSProperties}>
        <span className="vx-example-art">
          <img src={item.image} loading="lazy" alt="" />
          <span className="vx-example-play">{item.group === 'drawings' || item.group === 'parts'
            ? <ArrowUpRight size={14} /> : <IconPlay size={12} />}</span>
        </span>
        <span className="vx-example-info">
          <strong>{title}</strong>
          <span>{caption}</span>
        </span>
      </button>
      {selected && preview.playing && <div className="vx-example-preview">{preview.overlay}</div>}
    </div>;
  }

  return <dialog ref={dialog} className="vx-examples" aria-labelledby="vx-example-title"
    onCancel={close} onKeyDown={e => e.stopPropagation()}>
    <header>
      <IconGrid3 size={17} />
      <strong id="vx-example-title">{tr('Playground', '演示库')}</strong>
      <label className="vx-gallery-search">
        <Search size={15} />
        <input type="search" placeholder={tr('Search all demos', '搜索全部演示')} value={query}
          aria-label={tr('Search all demos', '搜索全部演示')} onChange={e => browse('all', e.target.value)} />
      </label>
      <button className="vx-btn" type="button" aria-label={tr('Close gallery', '关闭演示库')} onClick={close}>
        <IconClose size={14} />
      </button>
    </header>
    <div className="vx-gallery-body">
      <nav aria-label={tr('Categories', '分类')}>
        <button type="button" onClick={() => browse('all', query)} aria-pressed={section === 'all'}>
          {tr('All', '全部')}<span>{results.length}</span>
        </button>
        {sections.filter(s => s.items.length).map(({ key, items }) =>
          <button type="button" key={key} onClick={() => browse(key, query)} aria-pressed={section === key}>
            {tr(GROUPS[key][0], GROUPS[key][1])}<span>{items.length}</span>
          </button>)}
      </nav>
      <div ref={content} className="vx-gallery-content">
        {collection !== 'ready' && <p role="status">{collection === 'loading'
          ? tr('Loading scenes…', '正在载入场景…')
          : tr('For the full collection, run', '要载入长卷和全部习作，请运行') + ' pnpm --filter @voxlet/studio prepare:assets'}</p>}
        {visible.map(({ key, items }) =>
          <section key={key} aria-label={tr(GROUPS[key][0], GROUPS[key][1])}>
            <h3>{tr(GROUPS[key][0], GROUPS[key][1])}
              {key === 'storyboards' && <small>{tr('Preview and remix', '点击试播，可套用到当前素材')}</small>}
              {(key === 'scenes' || key === 'parts') && <small>{tr('Non-commercial', '仅限非商业演示')}</small>}
            </h3>
            <div className={'vx-example-grid vx-group-' + key}
              data-featured={key === 'scenes' && !query.trim() && items.length === 4}>
              {items.map(tile)}
            </div>
          </section>)}
        {!visible.length && <div className="vx-gallery-empty" role="status">
          {tr('No matching demos', '没有匹配的演示')}
          <button type="button" className="vx-btn" onClick={() => browse('all', '')}>
            {tr('Show all', '查看全部')}
          </button>
        </div>}
      </div>
    </div>
    {selection && <footer>
      <span role="status">{error || hint}</span>
      <button type="button" className="vx-btn" disabled={!canReuse} onClick={() => {
        if (work) { close(); apply(work); }
      }}><IconSparkles size={12} />{tr('Use on my asset', '套用到当前素材')}</button>
      {appendAt != null && <button type="button" className="vx-btn" disabled={!canReuse}
        onClick={() => { if (work) { close(); apply(work, appendAt); } }}>
        {tr('Append', '接在末尾')}
      </button>}
      <button type="button" className="vx-btn vx-btn-primary" disabled={!work} onClick={() => {
        if (work) { close(); controls.openCopy(work); }
      }}>{tr('Edit a copy', '打开案例副本')}</button>
    </footer>}
  </dialog>;
}
