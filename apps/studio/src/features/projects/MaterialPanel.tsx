import React, { useState, type RefObject } from 'react';
import type { VoxletInspectionMeta as Meta, VoxletStageHandle } from '@voxlet/web';
import { BOT_FINISHES } from '../../registries';
import { cardTitleStyle, COLORS, IconReset, useI18n } from '../../shared';
import { changePair, checkPalette, replacePalette, samePalette, type Palette } from '../../playback';
import { problemText } from '../../shared/problem';

const line: React.CSSProperties = { display: 'flex', alignItems: 'center', gap: 6 };

export function MaterialPanel({ stage, meta, refresh }: {
  stage: RefObject<VoxletStageHandle | null>; meta: Meta; refresh: () => unknown;
}) {
  const { lang, tr } = useI18n();
  const [index, setIndex] = useState<number>();
  const [undo, setUndo] = useState<{ before: Palette; after: Palette }>();
  const [issue, setIssue] = useState('');
  const palette = meta.materialPalette;
  if (!palette) return null;
  const { slots, defaults, overrides } = palette;
  const sources = slots.filter(s => s.used);
  if (!sources.length || slots.length < 2) return null;
  const pairs = overrides.length ? overrides : defaults;
  const from = sources.find(s => s.index === index)?.index ?? sources[0].index;
  const into = (id: number) => pairs.find(([source]) => source === id)?.[1] ?? id;
  const compatible = meta.actors?.find(a => a.id === meta.actorId)?.rigId === 'voxbot_3d_rig';
  const looks = compatible ? BOT_FINISHES.filter(look => {
    try { checkPalette(slots, look.remap); return true; }
    catch { return false; }
  }) : [];

  const apply = (next: Palette, reverting = false) => {
    if (!stage.current || samePalette(next, overrides)) return;
    try {
      const before = replacePalette(stage.current, meta, next);
      setUndo(reverting ? undefined : { before, after: next });
      stage.current.stepDeterministic(0);
      setIssue('');
    } catch (err) {
      setIssue(problemText(err, lang));
    }
    refresh();
  };
  const swatches = (source: boolean) => (
    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(20px, 1fr))', gap: 5,
      maxHeight: 120, overflowY: 'auto', padding: 2 }} role="group"
      aria-label={source ? tr('Source material', '原材质') : tr('Replace with', '替换为')}>
      {(source ? sources : slots).map(slot => {
        const id = slot.index;
        const chosen = id === (source ? from : into(from));
        const rgb = '#' + slot.rgba.slice(0, 3).map(n => n.toString(16).padStart(2, '0')).join('');
        const label = (source ? tr('Source', '原材质') : tr('Use', '替换为')) + ` #${id} · ${rgb}`;
        const capacity = pairs.length >= 4 && !pairs.some(([id]) => id === from);
        return <button key={id} type="button" aria-pressed={chosen} aria-label={label}
          disabled={!source && capacity && id !== from}
          title={`${label} · ${tr('Glow', '自发光')} ${slot.emissive}`}
          onClick={() => source ? setIndex(id) : apply(changePair(palette, from, id))}
          style={{ background: rgb, height: 20, cursor: 'pointer', borderRadius: 4,
            border: chosen ? `2px solid ${COLORS.bgApp}` : '1px solid #ffffff26',
            outline: chosen ? '1px solid white' : 'none',
            boxShadow: source && id !== into(id) ? `inset 0 -4px ${COLORS.accent}` : undefined }} />;
      })}
    </div>
  );
  return <section className="vx-card" style={{ fontSize: 11, gap: 8 }} aria-label={tr('Materials', '材质换色')}>
    <div style={line}>
      <span style={{ ...cardTitleStyle, flex: 1 }}>{tr('Materials', '材质换色')} · {pairs.length}/4</span>
      <button className="vx-btn" type="button" disabled={!undo || !samePalette(overrides, undo.after)}
        onClick={() => undo && apply(undo.before, true)}>{tr('Undo color', '撤销换色')}</button>
      <button className="vx-btn" type="button" disabled={!overrides.length} onClick={() => apply([])}
        aria-label={tr('Reset materials', '还原配色')} title={tr('Reset materials', '还原配色')}><IconReset size={12} /></button>
    </div>
    {looks.length > 0 && <div style={line}>
      {looks.map(look => <button className="vx-btn" key={look.id} type="button" style={{ flex: 1, fontSize: 11 }}
        aria-pressed={samePalette(pairs, look.remap)} onClick={() => apply(look.remap)}>
        <span style={{ width: 10, height: 10, borderRadius: '50%',
          background: `rgb(${slots.find(s => s.index === look.remap[1][1])!.rgba.slice(0, 3).join(',')})` }} />
        {tr(look.en, look.zh)}
      </button>)}
    </div>}
    <details>
      <summary style={{ cursor: 'pointer', color: COLORS.textSecondary }}>
        {tr('Custom palette', '自定义配色')} · #{from} → #{into(from)}
      </summary>
      <div style={{ display: 'grid', gap: 6, marginTop: 8 }}>
        <span>{tr('Source material', '原材质')} · #{from}</span>
        {swatches(true)}
        <span>{tr('Replace with', '替换为')} · #{into(from)}</span>
        {swatches(false)}
        <span style={{ color: COLORS.textSecondary, lineHeight: 1.4 }}>
          {pairs.length >= 4 && !pairs.some(([id]) => id === from)
            ? tr('Four pairs in use. Select a marked material to replace, or reset.', '已用满四组。请改动已标记的原材质，或还原配色。')
            : tr('Affects this actor and accessories sharing that material, including glow.',
              '修改当前角色和配件上共用该材质的部分，包含自发光。')}
        </span>
      </div>
    </details>
    {issue && <span role="alert" style={{ color: COLORS.amber }}>{issue}</span>}
  </section>;
}
