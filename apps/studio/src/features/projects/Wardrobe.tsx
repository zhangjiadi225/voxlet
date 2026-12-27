import React, { useState } from 'react';
import type { VoxletSocketMeta } from '@voxlet/web';
import { COLORS, IconGrid3, IconReset, useI18n } from '../../shared';
import type { useWardrobe } from './useWardrobe';

import { Lookbook, type Gallery } from './Lookbook';
import { lookbookChoices } from './templates';

export function Wardrobe({ sockets, controls, render }: {
  render: Gallery['render'];
  sockets: VoxletSocketMeta[];
  controls: ReturnType<typeof useWardrobe>;
}) {
  const { tr } = useI18n();
  const [gallery, setGallery] = useState<Gallery>();
  if (!sockets.length) return null;
  const choices = lookbookChoices(controls.looks);
  return <div style={{ display: 'grid', gap: 8 }}>
    {choices.length > 0 && <button type="button" className="vx-btn"
      onClick={() => setGallery({ choices, render })}>
      <IconGrid3 size={13} />{tr('Browse outfits', '浏览造型图鉴')} · {choices.length}
    </button>}
    {gallery && <Lookbook gallery={gallery} sockets={sockets} close={() => setGallery(undefined)}
      choose={look => { controls.equip(look); setGallery(undefined); }} />}
    {controls.looks.length > 0 && <div className="vx-seg" style={{ display: 'flex' }}>
      {controls.looks.map(look => {
        const active = Object.entries(look.equipment).every(([id, part]) =>
          sockets.find(s => s.id === id)?.activePartId === part);
        return <button key={look.id} type="button" className="vx-seg-item" aria-pressed={active}
          data-accent={active ? 'true' : 'false'} style={{ flex: 1, fontSize: 11, padding: '5px 3px' }}
          onClick={() => controls.equip(look.equipment)}>{tr(look.en, look.zh)}</button>;
      })}
    </div>}
    <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 11 }}>
      <span style={{ color: COLORS.textSecondary, flex: 1 }}>
        {tr('Equipped', '已装配')} {sockets.filter(s => s.activePartId).length} / {sockets.length}
      </span>
      <button type="button" className="vx-btn" disabled={!controls.canUndo} onClick={controls.undo}>
        {tr('Undo', '撤销')}</button>
      <button type="button" className="vx-btn" disabled={!controls.canReset} onClick={controls.reset}>
        <IconReset size={11} />{tr('Defaults', '恢复默认')}</button>
    </div>
  </div>;
}
