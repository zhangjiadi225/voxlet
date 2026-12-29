import React, { useEffect, useState } from 'react';
import type {
  VoxletInspectionMeta, VoxletLayerInfo, VoxletLayerOverride, VoxletPlaybackTelemetry, VoxletStageHandle,
} from '@voxlet/web';
import { isMaskSource, mergeLayerOverride } from '../../playback';
import { LAYER_PREVIEW_HEIGHTS } from '../../registries';
import { COLORS, SegmentedControl, Slider, cardTitleStyle, useI18n } from '../../shared';
import { ProjectProblem, problemText } from '../../shared/problem';
import type { LayerPartSelection } from './layerPick';

export interface LayerPreview {
  size: [number, number];
  density: number;
}

export function useLayerPreview(meta: VoxletInspectionMeta | null) {
  const [custom, setCustom] = useState<{ source: VoxletInspectionMeta; height: number; density: number }>();
  const canvas = meta?.actors?.find(actor => actor.id === meta.actorId)?.layerCanvas;
  if (!meta || !canvas) return null;

  // Match the renderer's 16px minimum and the WebGPU baseline texture limit.
  const ratio = canvas[0] / canvas[1];
  const maxHeight = Math.max(16, Math.floor(8192 / Math.max(1, ratio)));
  const choice = custom?.source === meta ? custom : undefined;
  const height = Math.max(16, Math.min(maxHeight, choice?.height ?? canvas[1]));
  const preview: LayerPreview = {
    size: [Math.max(16, Math.min(8192, Math.round(height * ratio))), height],
    density: choice?.density ?? 1,
  };
  return {
    canvas, preview, maxHeight,
    resize: (height: number, density: number) => setCustom({ source: meta, height, density }),
  };
}

interface LayerPanelProps {
  stage: React.RefObject<VoxletStageHandle | null>;
  meta: VoxletInspectionMeta;
  telemetry: VoxletPlaybackTelemetry | null;
  view: ReturnType<typeof useLayerPreview>;
  selectedPart?: LayerPartSelection;
  onSelectPart: (selection: LayerPartSelection) => void;
  onSelectActor: (id: string) => void;
  sync: () => void;
}

const row: React.CSSProperties = {
  display: 'grid', gridTemplateColumns: '58px minmax(0, 1fr)', alignItems: 'center', gap: 6,
};
const inline: React.CSSProperties = { display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 };

export function LayerPanel({
  stage, meta, telemetry, view, selectedPart, onSelectPart, onSelectActor, sync,
}: LayerPanelProps) {
  const { lang, tr } = useI18n();
  const [layers, setLayers] = useState<VoxletLayerInfo[]>([]);
  const [error, setError] = useState('');
  const { actorId } = meta;
  const part = selectedPart?.source === meta ? selectedPart.part : undefined;
  const layer = layers.find(l => l.part === part) ?? layers[0];
  const canBend = stage.current?.getRuntimeCapabilities?.().layerBend === true;
  const maskSource = Boolean(layer && isMaskSource(layers, layer.part));
  const bend = layer?.bend;
  const bendX = bend?.[0] ?? 0;
  const bendY = bend?.[1] ?? 0;
  const bendMaxX = view ? Math.max(1, Math.ceil(view.canvas[0] / 4), Math.ceil(Math.abs(bendX))) : 1;
  const bendMaxY = view ? Math.max(1, Math.ceil(view.canvas[1] / 4), Math.ceil(Math.abs(bendY))) : 1;

  useEffect(() => {
    setLayers(stage.current?.getLiveLayers(actorId) ?? []);
  }, [stage, actorId, telemetry?.sampledTimeMs, telemetry?.resolvedClipId]);

  useEffect(() => {
    setError('');
  }, [actorId, layer?.part]);

  const edit = (patch: VoxletLayerOverride | null, id = layer?.part) => {
    const engine = stage.current;
    if (!engine || !layer || !id) return;
    try {
      const next = patch ? mergeLayerOverride(layer, patch, layers) : null;
      engine.setLayerOverride(actorId, id, next);
      engine.stepDeterministic(0);
      setLayers(engine.getLiveLayers(actorId));
      sync();
      setError('');
    } catch (reason) {
      if (reason instanceof ProjectProblem) {
        setError(problemText(reason, lang));
      } else {
        const text = problemText(reason, lang);
        setError(/invalid bend|mask source/i.test(text)
          ? tr(`Bend rejected — offset folds the tile mesh or targets a mask source (${text}).`,
            `局部弯曲被拒绝：偏移会折叠图块网格或目标为遮罩源（${text}）。`)
          : text);
      }
    }
  };

  const control = (label: string, key: 'dx' | 'dy' | 'angle' | 'scale', max: number, unit: string) => (
    <div style={{ ...row, gridTemplateColumns: '58px minmax(0, 1fr) 52px' }}>
      <span>{label}</span>
      <Slider ariaLabel={label} min={key === 'scale' ? 0.1 : -max} max={max}
        step={key === 'scale' ? 0.01 : 1} value={layer[key]} onChange={v => edit({ [key]: v })} />
      <span className="vx-num" style={{ textAlign: 'right' }}>{Number(layer[key].toFixed(2))}{unit}</span>
    </div>
  );

  const bendControl = (label: string, axis: 0 | 1, max: number) => {
    const value = axis === 0 ? bendX : bendY;
    return (
      <div style={{ ...row, gridTemplateColumns: '58px minmax(0, 1fr) 52px' }}>
        <span>{label}</span>
        <Slider ariaLabel={label} min={-max} max={max} step={0.5} value={value}
          onChange={v => edit({ bend: axis === 0 ? [v, bendY] : [bendX, v] })} />
        <span className="vx-num" style={{ textAlign: 'right' }}>{Number(value.toFixed(2))} px</span>
      </div>
    );
  };

  const follow = tr('Auto', '跟随动作');
  return (
    <section className="vx-card" style={{ fontSize: 11, color: COLORS.textSecondary, gap: 8 }}>
      <div style={inline}>
        <span style={cardTitleStyle}>{tr('2D layers', '二维分层')}</span>
        {layer && <button type="button" className="vx-btn" onClick={() => edit(null, '*')}>
          {tr('Reset actor', '还原角色')}
        </button>}
      </div>
      <label style={row}>
        {tr('Actor', '角色')}
        <select className="vx-input" value={actorId} onChange={e => onSelectActor(e.target.value)}>
          {meta.actors?.map(actor => <option key={actor.id} value={actor.id}>{actor.id}</option>)}
        </select>
      </label>
      {!view && <span>{tr('Select a layered actor to edit.', '请选择带分层的角色。')}</span>}
      {layer && view && <>
        <label style={row}>
          {tr('Part', '部件')}
          <select className="vx-input" value={layer.part}
            onChange={e => onSelectPart({ source: meta, part: e.target.value })}>
            {layers.map((l, i) => {
              const tags = [
                l.maskOnly && tr('mask only', '仅遮罩'),
                !l.maskOnly && isMaskSource(layers, l.part) && tr('mask source', '遮罩源'),
                l.mask && tr('masked', '已遮罩'),
              ].filter(Boolean);
              return <option key={l.part} value={l.part}>
                {i + 1} · {l.part}{tags.length ? ` · ${tags.join(' / ')}` : ''}
              </option>;
            })}
          </select>
        </label>
        <div style={{ ...inline, overflowWrap: 'anywhere' }}>
          <span>{tr('Parent', '父级')} {layer.parent ?? '—'}</span>
          <span>{tr('Pivot', '支点')} {layer.pivot.join(', ')}</span>
        </div>
        {(layer.mask || layer.maskOnly || maskSource) && (
          <div style={{ ...inline, flexWrap: 'wrap', overflowWrap: 'anywhere' }}>
            {layer.mask && <span>{tr('Mask', '遮罩')} {layer.mask}</span>}
            {maskSource && <span>{tr('Mask source', '遮罩源')}</span>}
            {layer.maskOnly && <span>{tr('Mask only', '仅作遮罩')}</span>}
          </div>
        )}
        {control(tr('Offset X', '水平位移'), 'dx', Math.ceil(view.canvas[0] / 4), ' px')}
        {control(tr('Offset Y', '垂直位移'), 'dy', Math.ceil(view.canvas[1] / 4), ' px')}
        {control(tr('Rotation', '旋转'), 'angle', 180, '°')}
        {control(tr('Scale', '缩放'), 'scale', 3, '×')}
        {layer.frames > 1 && <div>
          <div style={inline}>
            <span>{tr('Drawing', '局部画')}</span>
            <span className="vx-num">{layer.frameOverride == null && follow} {layer.frame + 1} / {layer.frames}</span>
          </div>
          <Slider ariaLabel={tr('Drawing index', '局部画序号')} min={-1} max={layer.frames - 1} step={1}
            value={layer.frameOverride ?? -1} onChange={v => edit({ frame: v < 0 ? undefined : v })} />
        </div>}
        <div style={inline}>
          <select className="vx-input" aria-label={tr('Visibility', '显隐')}
            value={layer.hiddenOverride == null ? '' : String(layer.hiddenOverride)}
            onChange={e => edit({ hidden: e.target.value === '' ? undefined : e.target.value === 'true' })}>
            <option value="">{follow}{layer.hiddenOverride == null &&
              (layer.hidden ? tr(' · Hidden', ' · 隐藏') : tr(' · Visible', ' · 显示'))}</option>
            <option value="false">{tr('Visible', '显示')}</option>
            <option value="true">{tr('Hidden', '隐藏')}</option>
          </select>
          <button type="button" className="vx-btn" onClick={() => edit(null)}>
            {tr('Reset part', '还原部件')}
          </button>
        </div>
        {canBend && (
          <details>
            <summary style={{ cursor: 'pointer', color: COLORS.textSecondary }}>
              {tr('Local bend', '局部弯曲')} · {maskSource
                ? tr('Mask source', '遮罩源')
                : bend
                  ? `${Number(bendX.toFixed(2))}, ${Number(bendY.toFixed(2))} px`
                  : tr('Off', '未启用')}
            </summary>
            <div style={{ display: 'grid', gap: 6, marginTop: 8 }}>
              {maskSource ? (
                <span>{tr(
                  'This part masks another layer and cannot be bent.',
                  '此部件被其他图层用作遮罩源，不能进行局部弯曲。',
                )}</span>
              ) : <>
                {bendControl(tr('Bend X', '水平弯曲'), 0, bendMaxX)}
                {bendControl(tr('Bend Y', '垂直弯曲'), 1, bendMaxY)}
                <div style={inline}>
                  <span>{tr('Center offset (+right, +down)', '图块中心偏移（正右正下）')}</span>
                  <button type="button" className="vx-btn" disabled={!bend}
                    onClick={() => edit({ bend: undefined })}>
                    {tr('Clear bend', '清除弯曲')}
                  </button>
                </div>
              </>}
            </div>
          </details>
        )}
        <LayerSize view={view} />
        <span>{tr('Save a copy in Create to keep part edits. Canvas height is preview only.', '在「创作」中另存副本保留部件调整。画布高度仅影响预览。')}</span>
      </>}
      {error && <div role="alert" style={{ color: COLORS.amber }}>{error}</div>}
    </section>
  );
}

function LayerSize({ view }: { view: NonNullable<LayerPanelProps['view']> }) {
  const { tr } = useI18n();
  const { preview: { size: [width, height], density }, canvas, resize, maxHeight } = view;
  return <>
    <div style={inline}>
      <span style={cardTitleStyle}>{tr('Canvas height', '画布高度')}</span>
      <SegmentedControl size="xs" ariaLabel={tr('Pixel density', '像素密度')} value={density}
        options={[1, 2].map(v => ({ value: v, label: v + '×' }))}
        onChange={v => resize(Math.round(height / density * v), v)} />
    </div>
    <SegmentedControl<number> fullWidth size="xs" ariaLabel={tr('Preview height', '预览高度')}
      value={height === canvas[1] && density === 1 ? 0 : height / density}
      options={[{ value: 0, label: tr('Source', '原图') },
        ...LAYER_PREVIEW_HEIGHTS.map(value => ({ value, label: String(value) }))]}
      onChange={v => v ? resize(v * density, density) : resize(canvas[1], 1)} />
    <label style={inline}>
      {tr('Render pixels', '绘制像素')}
      <span className="vx-num">{width} × <input key={height} className="vx-input vx-num"
        type="number" aria-label={tr('Pixel height', '像素高度')} style={{ width: 74 }} min={16} max={maxHeight}
        defaultValue={height} onKeyDown={e => { if (e.key === 'Enter') e.currentTarget.blur(); }}
        onBlur={e => {
          const h = e.target.valueAsNumber;
          if (Number.isInteger(h) && e.target.validity.valid) resize(h, density);
          else e.target.value = String(height);
        }} /></span>
    </label>
  </>;
}
