import { useMemo, useState } from 'react';
import type { VoxletMediaPacket, VoxletParticleFieldState } from '@voxlet/web';
import { useI18n } from '../../shared';
import { Apply, Field, NumberField, Vector, type XY } from './controls/fields';
import { download } from './library';
import type { Command } from './session';
import type { Run } from './useCompiler';

type LayerTransform = Extract<VoxletMediaPacket, { cmd: 'setLayerTransform' }>;
type Layer = Omit<LayerTransform, 'cmd'> & {
  visible: boolean;
  sample: { rect: { x: number; y: number; width: number; height: number } };
};
interface Plan {
  frame_id: number;
  pts: string;
  canvas: XY;
  layers: Layer[];
  fields: Array<{ state: VoxletParticleFieldState }>;
  reconstruction_mode: NonNullable<Extract<VoxletMediaPacket, { cmd: 'restoreReconstruction' }>['mode']>;
}

function LayerEditor({ layer, plan, apply }: { layer: Layer; plan: Plan; apply: (packet: VoxletMediaPacket) => void }) {
  const { tr } = useI18n();
  const { layer_id, transform_2d: [a, b, c, d, x, y] } = layer;
  const [axes, setAxes] = useState<[number, number, number, number]>([a, b, c, d]);
  const [offset, setOffset] = useState<XY>([x, y]);
  const [opacity, setOpacity] = useState(layer.opacity);
  const active = plan.fields.find(f => f.state.layer_id === layer_id)?.state;
  const [effect, setEffect] = useState<VoxletParticleFieldState['effect']>(active?.effect ?? 'burst');
  const [amount, setAmount] = useState(active?.amount ?? 1);
  const [origin, setOrigin] = useState<XY>(active?.origin_px ?? [plan.canvas[0] / 2, plan.canvas[1] / 2]);
  const [radius, setRadius] = useState(active?.radius_px ?? Math.min(...plan.canvas) / 2);
  const [distance, setDistance] = useState(active?.displacement_px ?? radius);
  const pts = Number(plan.pts);
  return <>
    <label><input type="checkbox" checked={layer.visible} onChange={e =>
      apply({ cmd: 'setLayerVisible', layer_id, visible: e.target.checked })} /> {tr('Visible', '显示图层')}</label>
    <Vector labels={['A', 'B', 'C', 'D']} value={axes} set={setAxes} />
    <Vector labels={['X · px', 'Y · px']} value={offset} set={setOffset} />
    <NumberField label={tr('Opacity', '不透明度')} value={opacity} set={setOpacity} min={0} max={1} step={0.05} />
    <Apply disabled={!axes.every(Number.isFinite) || !offset.every(Number.isFinite) || !(opacity >= 0 && opacity <= 1)}
      run={() => apply({ cmd: 'setLayerTransform', layer_id, transform_2d: [...axes, ...offset], opacity })}>
      {tr('Apply transform', '应用变换')}
    </Apply>
    <details>
      <summary>{tr('Particle field', '粒子场')}</summary>
      <div className="vx-stack">
        <select className="vx-input" aria-label={tr('Effect', '效果')} value={effect}
          onChange={e => setEffect(e.target.value as typeof effect)}>
          <option value="burst">{tr('Burst', '爆发')}</option><option value="disturb">{tr('Disturb', '扰动')}</option>
          <option value="vortex">{tr('Vortex', '旋涡')}</option><option value="reform">{tr('Reform', '重组')}</option>
        </select>
        <Vector labels={['X · px', 'Y · px']} value={origin} set={setOrigin} />
        <NumberField label={tr('Radius · px', '半径 · px')} value={radius} set={setRadius} min={0} />
        <NumberField label={tr('Displacement · px', '位移 · px')} value={distance} set={setDistance} />
        <NumberField label={tr('Amount', '强度')} value={amount} set={setAmount} min={0} max={1} step={0.05} />
        {!Number.isSafeInteger(pts) && <small>{tr('Timestamp exceeds safe numeric range.', '时间戳超过安全数值范围。')}</small>}
        <Apply disabled={!Number.isSafeInteger(pts) || !origin.every(Number.isFinite) || !Number.isFinite(distance) ||
          !(amount >= 0 && amount <= 1 && radius >= 0)}
          run={() => apply({ cmd: 'setParticleField', field: { layer_id, amount, effect, seed: active?.seed ?? 1,
            origin_px: origin, radius_px: radius, displacement_px: distance, start_pts: pts } })}>
          {tr('Start at this frame', '从本帧开始')}
        </Apply>
      </div>
    </details>
  </>;
}

export function MediaTools({ run, busy }: { run: Run; busy: boolean }) {
  const { tr } = useI18n();
  const [current, setCurrent] = useState<{ plan: Plan; bytes: Uint8Array; name: string; generation: number }>();
  const [frame, setFrame] = useState(0);
  const [choice, setChoice] = useState('');
  const plan = current?.plan;
  const details = useMemo(() => JSON.stringify(plan, null, 2), [plan]);
  const layer = plan?.layers.find(item => item.layer_id === choice) ?? plan?.layers[0];
  function request(message: Extract<Command, { kind: 'media' }>) {
    void run(async send => {
      const reply = await send(message);
      const bytes = reply.files.get('plan.json')!;
      const plan: Plan = JSON.parse(new TextDecoder().decode(bytes));
      const name = 'manifest' in message ? message.manifest.name : current!.name;
      if ('manifest' in message) setChoice('');
      setFrame(plan.frame_id);
      setCurrent({ plan, bytes, name, generation: (current?.generation ?? 0) + 1 });
    });
  }
  const apply = (packet: VoxletMediaPacket) => request({ kind: 'media', packet });
  return <details className="vx-card">
    <summary>{tr('Media frame plan', '媒体帧计划')}</summary>
    <fieldset className="vx-edit" disabled={busy}>
      <small>{tr('Open project.json or asset.json. Inspect layer bounds and timing without loading the original media.',
        '导入 project.json 或 asset.json，查看图层边界和时序。这里只读清单，不加载原视频。')}</small>
      <input type="file" className="vx-input" accept=".json" aria-label={tr('Media manifest', '媒体清单')}
        onChange={e => {
          const manifest = e.target.files?.[0];
          e.target.value = '';
          if (manifest) request({ kind: 'media', manifest });
        }} />
      {plan && current && <>
        <strong>{current.name} · {plan.canvas.join(' × ')}</strong>
        <div className="vx-edit-row">
          <NumberField label={tr('Frame', '帧序号')} value={frame} set={setFrame} min={0} step={1} />
          <Apply disabled={!Number.isSafeInteger(frame) || frame < 0}
            run={() => apply({ cmd: 'seekMediaFrame', frame_id: frame })}>{tr('Seek', '定位')}</Apply>
        </div>
        <small>#{plan.frame_id} · PTS {plan.pts} · {plan.reconstruction_mode}</small>
        {layer && <>
          <svg viewBox={`0 0 ${plan.canvas.join(' ')}`} role="img" aria-label={tr('Layer bounds', '图层边界')}
            style={{ width: '100%', maxHeight: 128, background: 'var(--bg-trough)' }}>
            {plan.layers.filter(item => item.visible).map(item => (
              <rect key={item.layer_id} {...item.sample.rect} transform={`matrix(${item.transform_2d.join(' ')})`}
                fill={item === layer ? 'var(--accent)' : 'var(--text-secondary)'} opacity={item.opacity}
                fillOpacity={0.25} stroke="currentColor" vectorEffect="non-scaling-stroke" />
            ))}
          </svg>
          <Field label={tr('Layer', '图层')}>
            <select className="vx-input" value={layer.layer_id} onChange={e => setChoice(e.target.value)}>
              {plan.layers.map(item => <option key={item.layer_id}>{item.layer_id}</option>)}
            </select>
          </Field>
          <LayerEditor key={current.generation + '/' + layer.layer_id}
            layer={layer} plan={plan} apply={apply} />
        </>}
        <small>{tr('Restore manifest edits and reset the reconstruction mode', '恢复清单中的编辑并重设重建模式')}</small>
        <div className="vx-author-row">
          {(['layers_linear', 'source_reference', 'dense_particle_field'] as const).map((mode, i) =>
            <button key={mode} className="vx-btn" onClick={() => apply({ cmd: 'restoreReconstruction', mode })}>
              {[tr('Layers', '图层'), tr('Source', '原片'), tr('Particles', '粒子')][i]}
            </button>)}
        </div>
        <details><summary>{tr('Frame plan', '当前帧计划')}</summary><pre>{details}</pre></details>
        <button className="vx-btn" onClick={() => download(`frame-${plan.frame_id}.json`, current.bytes)}>
          {tr('Export plan', '导出帧计划')}
        </button>
      </>}
    </fieldset>
  </details>;
}
