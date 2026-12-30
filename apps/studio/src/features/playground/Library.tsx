import { useEffect, useRef } from 'react';
import { Check, X } from 'lucide-react';
import { useI18n } from '../../shared/i18n';
import type { Exhibit } from '../../registries/featured';
import { IconButton } from './controls';

export function Library({ current, choose, close, works }: {
  works: Exhibit[]; current: Exhibit; choose: (work: Exhibit) => void; close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const { tr } = useI18n();
  useEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);
  return <dialog className="pg-library" ref={dialog} aria-labelledby="pg-library-title" onCancel={close}
    onClick={e => { if (e.target === e.currentTarget) close(); }}>
    <section>
      <header><h2 id="pg-library-title">{tr('Collection', '作品库')}</h2>
        <IconButton label={tr('Close', '关闭')} action={close}><X /></IconButton>
      </header>
      <div>{works.map(work => <button key={work.id} onClick={() => choose(work)}
        aria-current={work.id === current.id}>
        <img loading="lazy" alt="" src={work.image} />
        <span>{tr(...work.title)}{work.id === current.id && <Check size={16} />}</span>
        {work.asset.localOnly && <small>{tr('Non-commercial only', '仅限非商业演示')}</small>}
      </button>)}</div>
    </section>
  </dialog>;
}
