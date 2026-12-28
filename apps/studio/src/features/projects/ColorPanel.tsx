import { useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Palette } from 'lucide-react';
import type { VoxletInspectionMeta } from '@voxlet/web';
import { AIRMAIL, type StudioAsset } from '../../registries';
import { cardTitleStyle, COLORS, IconReset, IconUpload, useI18n } from '../../shared';
import { problemText } from '../../shared/problem';
import { hasPixelLayers } from '../../shared/drawing';
import type { useStudioProjects } from './useStudioProjects';
import { ColorDialog } from '../recolor';

type Controls = Pick<ReturnType<typeof useStudioProjects>,
  'busy' | 'colorBase' | 'applyColor' | 'report' | 'openDrawing'>;

interface Props {
  controls: Controls;
  asset: StudioAsset;
  assets: StudioAsset[];
  meta: VoxletInspectionMeta | null;
  select: (asset: StudioAsset) => void;
  inspectActor: (actor: string) => void;
}

export function ColorPanel({ controls, asset, assets, meta, select, inspectActor }: Props) {
  const { tr, lang } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const [base, setBase] = useState<ReturnType<Controls['colorBase']>>();
  const previous = assets.find(a => a.id === asset.previousColorId);
  const edit = () => {
    try { setBase(controls.colorBase()); }
    catch (error) { controls.report(problemText(error, lang)); }
  };
  const busy = !!controls.busy;
  return <section className="vx-card vx-color-panel">
    <div className="vx-color-row">
      <Palette size={14} color={COLORS.accent} />
      <span style={cardTitleStyle}>{tr('Local color', '局部改色')}</span>
      <input type="file" accept=".json" hidden multiple ref={input} onChange={event => {
        const files = Array.from(event.target.files ?? []);
        event.target.value = '';
        if (files.length) void controls.openDrawing(files);
      }} />
      <button type="button" className="vx-btn" style={{ marginLeft: 'auto' }} disabled={busy}
        title={tr('Select entity.json and checks.json together', '同时选择 entity.json 和 checks.json')}
        onClick={() => input.current?.click()}><IconUpload size={12} />{tr('Open source', '打开源稿')}</button>
    </div>
    {hasPixelLayers(asset.drawing) ? <>
      <div className="vx-color-row">
        <select className="vx-input" aria-label={tr('Actor to recolor', '改色角色')}
          value={meta?.actorId ?? ''} disabled={busy || !meta || (meta.actors?.length ?? 0) < 2}
          onChange={e => inspectActor(e.target.value)}>
          {meta?.actors?.map(a => <option key={a.id}>{a.id}</option>)}
        </select>
        <button type="button" className="vx-btn vx-btn-primary" onClick={edit} disabled={busy || !meta}>
          {tr('Edit colors', '编辑颜色')}</button>
      </div>
      {previous && <button type="button" className="vx-btn" onClick={() => select(previous)} disabled={busy}>
        <IconReset size={12} />{tr('Back to previous look', '回到上一版造型')}</button>}
    </> : <>
      <span>{tr('Choose entity.json and checks.json together, or try the two couriers.',
        '同时选择 entity.json 与 checks.json，或试试给其中一位邮差换围巾。')}</span>
      {asset.shanhaiDrawing && <button className="vx-btn" type="button" disabled={busy}
        title={tr('Opens a separate version with its own actions and checks.', '单独打开同角色的像素源稿，动作和检查规则独立。')}
        onClick={() => void controls.openDrawing(asset.shanhaiDrawing)}>
        {tr('Open character source · review required', '打开同角色源稿 · 需复核')}</button>}
      <button className="vx-btn" type="button" disabled={busy} onClick={() => void controls.openDrawing()}>
        {tr(AIRMAIL.en, AIRMAIL.zh)}</button>
    </>}
    {base && createPortal(<ColorDialog scene={base.view} drawing={base.drawing}
      cursorTime={base.cursorTime} original={base.src.bytes}
      apply={(drawing, bytes, color) => controls.applyColor(base, drawing, bytes, color)}
      close={() => setBase(undefined)} />, document.body)}
  </section>;
}
