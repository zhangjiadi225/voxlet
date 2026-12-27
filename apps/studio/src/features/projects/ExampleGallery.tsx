import React, { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { VoxletInspectionMeta as Meta } from '@voxlet/web';
import { EFFECTS, STUDIO_EXAMPLES, type StudioExample } from '../../registries';
import { assetUrl, IconClose, IconGrid3, IconPlay, IconSparkles, useI18n } from '../../shared';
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
      <IconGrid3 size={13} />{tr('Examples', '案例库')}
    </button>
    {open && createPortal(<GalleryDialog {...props} close={() => setOpen(false)} />, document.body)}
  </>;
}

function GalleryDialog({ controls, meta, apply, appendAt, close }: Props & { close: () => void }) {
  const { tr, lang } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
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

  return <dialog ref={dialog} className="vx-examples" aria-labelledby="vx-example-title"
    onCancel={close} onKeyDown={e => e.stopPropagation()}>
    <header>
      <IconGrid3 size={16} /><strong id="vx-example-title">{tr('Example library', '案例库')}</strong>
      <span>{tr('Editable storyboards', '可编辑分镜')} · {STUDIO_EXAMPLES.length}</span>
      <button className="vx-btn" type="button" aria-label={tr('Close examples', '关闭案例库')} onClick={close}>
        <IconClose size={14} />
      </button>
    </header>
    <div className="vx-example-grid">
      {STUDIO_EXAMPLES.map(spec => {
        const fx = EFFECTS.find(item => item.id === spec.effect)!;
        const title = tr(spec.en, spec.zh);
        const selected = spec === selection;
        return <div className="vx-example" key={spec.effect}>
          <button type="button" onClick={() => void select(spec)} aria-pressed={selected}
            aria-label={tr('Preview ', '试播') + title} style={{ '--tint': spec.tint ?? fx.color } as React.CSSProperties}>
            <img src={assetUrl(`samples/works/${spec.effect}.png`)} alt="" />
            <span className="vx-example-play"><IconPlay size={12} /></span>
            <strong>{title}</strong>
            <span>{tr(fx.en, fx.zh)} <span className="vx-num">{(fx.duration / 1000).toFixed(1)} s</span></span>
          </button>
          {selected && preview.playing && <div className="vx-example-preview">{preview.overlay}</div>}
        </div>;
      })}
    </div>
    <footer>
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
    </footer>
  </dialog>;
}
