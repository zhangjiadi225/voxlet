import React, { useEffect, useRef, useState } from 'react';
import type { VoxletSocketMeta } from '@voxlet/web';
import { IconCheck, IconClose, IconDownload, IconGrid3, localizeEquipment, triggerDownload, useI18n } from '../../shared';
import type { Equipment } from '../../playback';
import { problemText } from '../../shared/problem';
import type { useStudioProjects } from './useStudioProjects';
import './lookbook.css';

export interface Gallery {
  choices: Equipment[];
  render: ReturnType<typeof useStudioProjects>['lookbook'];
}

export function Lookbook({ gallery, sockets, choose, close }: {
  gallery: Gallery;
  sockets: VoxletSocketMeta[];
  choose: (look: Equipment) => void;
  close: () => void;
}) {
  const { lang, tr } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  const [reverse, setReverse] = useState(false);
  const [count, setCount] = useState(0);
  const [error, setError] = useState<unknown>();
  const [focus, setFocus] = useState<number | null>(null);
  const [sheet, setSheet] = useState<(Awaited<ReturnType<Gallery['render']>> & { url: string })>();
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    const task = new AbortController();
    let url: string | undefined;
    gallery.render(gallery.choices, task.signal, setCount).then(result => {
      if (task.signal.aborted) return;
      url = URL.createObjectURL(result.png);
      setSheet({ ...result, url });
    }).catch(reason => { if (!task.signal.aborted) setError(reason); });
    return () => {
      node.close();
      task.abort();
      if (url) URL.revokeObjectURL(url);
    };
  }, [gallery]);

  const describe = (look: Equipment) => Object.entries(look).map(([id, part]) => {
    const slot = sockets.find(s => s.id === id)!;
    const name = slot.options.find(p => p.id === part)?.label;
    return name ? localizeEquipment(name, lang) : tr('No ', '无') + localizeEquipment(slot.label, lang);
  }).join(' · ');

  return <dialog className="vx-lookbook" aria-labelledby="lookbook-title" ref={dialog}
    onCancel={close} onKeyDown={e => e.stopPropagation()}>
    <header>
      <IconGrid3 size={17} />
      <strong id="lookbook-title">{tr('Outfits', '造型图鉴')} · {gallery.choices.length}</strong>
      <div className="vx-seg">
        {[false, true].map(back => <button key={String(back)} type="button" className="vx-seg-item" aria-pressed={reverse === back}
          data-accent={reverse === back ? 'true' : 'false'} onClick={() => setReverse(back)}>
          {back ? tr('Rotate 180°', '转到背面') : tr('Current view', '当前视角')}
        </button>)}
      </div>
      <button type="button" className="vx-btn" disabled={!sheet}
        onClick={() => sheet && triggerDownload(sheet.png, 'voxlet-outfits.png')}>
        <IconDownload size={13} />{tr('Both views', '下载双面图')} · PNG
      </button>
      <button type="button" className="vx-btn" aria-label={tr('Close outfits', '关闭造型图鉴')} onClick={close}>
        <IconClose size={13} />
      </button>
    </header>
    {sheet ? <>
      <div className="vx-outfit-grid" style={{ '--sheet': `url(${sheet.url})` } as React.CSSProperties}>
        {gallery.choices.map((look, i) => {
          const row = Math.floor(i / sheet.columns) + (reverse ? sheet.rows / 2 : 0);
          const active = Object.entries(look).every(([id, part]) => sockets.some(s => s.id === id && s.activePartId === part));
          return <button type="button" key={i} title={describe(look)} aria-pressed={active}
            aria-label={`${i + 1} · ${describe(look)}`} onClick={() => choose(look)}
            onMouseEnter={() => setFocus(i)} onFocus={() => setFocus(i)}
            style={{ backgroundSize: `${sheet.columns * 100}% ${sheet.rows * 100}%`,
              backgroundPosition: `${100 * (i % sheet.columns) / (sheet.columns - 1)}% ${100 * row / (sheet.rows - 1)}%` }}>
            <span className="vx-num">{String(i + 1).padStart(2, '0')}</span>
            {active && <IconCheck size={15} />}
          </button>;
        })}
      </div>
      <footer>
        <span>{focus === null ? tr('Choose one to apply. Undo in Motion.', '点选即试装，可在动作面板撤销。')
          : describe(gallery.choices[focus])}</span>
        <span className="vx-num">{sheet.columns} × {sheet.rows} · {sheet.tile} px</span>
      </footer>
    </> : <p role="status">{error ? problemText(error, lang)
      : `${tr('Rendering outfits', '正在绘制造型')} · ${count} / ${gallery.choices.length}`}</p>}
  </dialog>;
}
