import React, { useEffect, useState } from 'react';
import type {
  VoxletInspectionMeta, VoxletLayerInfo, VoxletLayerOverride, VoxletPlaybackTelemetry, VoxletStageHandle,
} from '@voxlet/web';
import { LAYER_PREVIEW_HEIGHTS } from '../../registries';
import { COLORS, SegmentedControl, Slider, cardTitleStyle, useI18n } from '../../shared';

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
  onSelectActor: (id: string) => void;
  sync: () => void;
}

const row: React.CSSProperties = {
  display: 'grid', gridTemplateColumns: '58px minmax(0, 1fr)', alignItems: 'center', gap: 6,
};
const inline: React.CSSProperties = { display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 };

export function LayerPanel({ stage, meta, telemetry, view, onSelectActor, sync }: LayerPanelProps) {
  const { tr } = useI18n();
  const [layers, setLayers] = useState<VoxletLayerInfo[]>([]);
  const [part, setPart] = useState('');
  const [error, setError] = useState('');
  const { actorId } = meta;
  const layer = layers.find(l => l.part === part) ?? layers[0];

  useEffect(() => {
    setLayers(stage.current?.getLiveLayers(actorId) ?? []);
  }, [stage, actorId, telemetry?.sampledTimeMs, telemetry?.resolvedClipId]);

  const edit = (patch: VoxletLayerOverride | null, id = layer.part) => {
    const engine = stage.current;
    if (!engine) return;
    try {
      const { dx, dy, angle, scale, frameOverride, hiddenOverride } = layer;
      engine.setLayerOverride(actorId, id, patch && {
        dx, dy, angle, scale,
        // Leave animated channels unpinned when editing a different property.
        frame: frameOverride ?? undefined, hidden: hiddenOverride ?? undefined,
        ...patch,
      });
      engine.stepDeterministic(0);
      setLayers(engine.getLiveLayers(actorId));
      sync();
      setError('');
    } catch (reason) {
      setError(String(reason));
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
          <select className="vx-input" value={layer.part} onChange={e => setPart(e.target.value)}>
            {layers.map((l, i) => <option key={l.part} value={l.part}>{i + 1} · {l.part}</option>)}
          </select>
        </label>
        <div style={{ ...inline, overflowWrap: 'anywhere' }}>
          <span>{tr('Parent', '父级')} {layer.parent ?? '—'}</span>
          <span>{tr('Pivot', '支点')} {layer.pivot.join(', ')}</span>
        </div>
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
