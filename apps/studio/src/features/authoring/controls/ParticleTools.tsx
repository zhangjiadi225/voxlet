import { useMemo, useState } from 'react';
import type { VoxletAuthorEdit, VoxletParticleSurface, VoxletPointSelection, VoxletSurfacePatch } from '@voxlet/web';
import { SegmentedControl, useI18n } from '../../../shared';
import { Apply, Field, NumberField, validId, Vector, type ToolProps, type XY, type XYZ } from './fields';
import { Probe } from './Probe';

type ParticleProps = ToolProps & { surface: VoxletParticleSurface };
type Sculpt = Extract<VoxletAuthorEdit, { op: 'sculpt' }>['tool'];
type Brush = Extract<VoxletAuthorEdit, { op: 'draw' }>['stroke'];

export function ParticleTools(props: ParticleProps) {
  const { tr } = useI18n();
  const patches: Record<string, VoxletSurfacePatch> = props.surface.nodes[props.part].patches ?? {};
  const ids = Object.keys(patches);
  const [patch, setPatch] = useState(ids[0]);
  if (!patch) return <small>{tr('No patches on this part. Select a different part.', '此部件没有面片，请切换部件。')}</small>;
  return (
    <>
      <Field label={tr('Patch', '面片')}>
        <select className="vx-input" value={patch} onChange={e => setPatch(e.target.value)}>
          {ids.map(id => <option key={id} value={id}>{id}</option>)}
        </select>
      </Field>
      <PatchTools key={patch} {...props} patch={patch} data={patches[patch]} />
    </>
  );
}

function PatchTools(props: ParticleProps & { patch: string; data: VoxletSurfacePatch }) {
  const { part, patch, data, source, surface, rep, onTrial, onQuery } = props;
  const { tr } = useI18n();
  const { shape, material } = data;
  const locks = source.parts[part].locked ?? [];
  const [tool, setTool] = useState('paint');
  const [mode, setMode] = useState<'point' | 'map'>('point');
  const [selection, select] = useState<VoxletPointSelection>();
  const points = useMemo(() => shape.kind === 'points' ? Object.keys(shape.points) : [], [shape]);
  const [seed, setSeed] = useState(points[0] ?? '');
  const seedIndex = useMemo(() => points.indexOf(seed), [points, seed]);
  const [radius, setRadius] = useState(data.spacing ?? surface.spacing);
  const [strength, setStrength] = useState(0.5);
  const [spacing, setSpacing] = useState((data.spacing ?? surface.spacing) / 2);
  const [prefix, setPrefix] = useState('detail');
  const [delta, setDelta] = useState<XYZ>([0, 0, 1]);
  const [newPart, setNewPart] = useState('');
  const [color, setColor] = useState('#ffb340');
  const [section, setSection] = useState(0);
  const [u, setU] = useState<XY>([0, 1]);
  const [v, setV] = useState<XY>([0, 1]);
  const named = shape.kind === 'points';
  const maySplit = named && !locks.length && Object.keys(source.representations).length === 1
    && surface.nodes[part].binding?.kind !== 'blend';
  const sculpt: Sculpt | undefined = tool === 'pull' ? { kind: 'pull', distance: strength }
    : tool === 'smooth' ? { kind: 'smooth', strength }
    : tool === 'slide' ? { kind: 'slide', delta }
    : tool === 'refine' ? { kind: 'refine', spacing, prefix } : undefined;
  const validSpacing = Number.isFinite(spacing) && spacing > 0;
  const validDelta = delta.every(Number.isFinite) && delta.some(Boolean);
  const validSculpt = tool === 'slide' ? validDelta : tool === 'refine' ? validSpacing && validId(prefix)
    : Number.isFinite(strength) && strength !== 0 && (tool !== 'smooth' || (strength > 0 && strength <= 1));
  const byMap = mode === 'map' && !sculpt;
  const validSeed = seedIndex >= 0;
  const validRadius = Number.isFinite(radius) && radius > 0;
  const sections = shape.kind === 'box' ? 6 : shape.kind === 'cylinder' ? 3 : shape.kind === 'revolve' ? shape.profile.length - 1 : 1;
  const validBand = Number.isInteger(section) && section >= 0 && section < sections
    && [...u, ...v].every(n => n >= 0 && n <= 1) && v[0] <= v[1]
    && (u[0] <= u[1] || shape.kind === 'cylinder' || shape.kind === 'revolve');
  const target = { part, patch };
  const region: Brush['region'] | undefined = !named
    ? validBand ? { kind: 'band', section, u, v } : undefined
    : byMap ? selection && { kind: 'selection', selection } : validSeed ? { kind: 'point', id: seed } : undefined;

  function draw(kind: 'paint' | 'erase' | 'restore') {
    if (!region) return;
    const rgb = [1, 3, 5].map(i => parseInt(color.slice(i, i + 2), 16)) as XYZ;
    const stroke: Brush = {
      id: 'brush.' + crypto.randomUUID(), region,
      effect: kind === 'paint' ? { kind, material: { ...material, rgb } } : { kind },
    };
    onTrial([{ op: 'draw', ...target, stroke }]);
  }

  return (
    <>
      <Field label={tr('Tool', '工具')}>
        <select className="vx-input" value={tool} onChange={e => {
          const next = e.target.value;
          if (sculpt || tool === 'move' || !['split', 'paint', 'erase', 'restore'].includes(next)) select(undefined);
          setTool(next);
        }}>
          <option value="paint">{tr('Paint with patch material', '使用面片材质涂色')}</option>
          <option value="erase">{tr('Erase', '擦除')}</option>
          <option value="restore">{tr('Restore erased points', '恢复擦除的粒子')}</option>
          {!named && <option value="resample">{tr('Resample patch', '重新采样面片')}</option>}
          {named && <option value="split">{tr('Split into a part', '拆分为独立部件')}</option>}
          {named && <option value="pull">{tr('Sculpt · Pull / push', '塑形 · 拉伸或压入')}</option>}
          {named && <option value="smooth">{tr('Sculpt · Smooth', '塑形 · 平滑')}</option>}
          {named && <option value="slide">{tr('Sculpt · Slide', '塑形 · 平移')}</option>}
          {named && <option value="refine">{tr('Sculpt · Refine', '塑形 · 加密')}</option>}
          <option value="move">{tr('Move patch', '移动整个面片')}</option>
        </select>
      </Field>
      {tool === 'resample' ? (
        <>
          <NumberField label={tr('Spacing', '采样间距')} min={0} value={spacing} set={setSpacing} />
          <Apply disabled={locks.includes('shape') || !validSpacing}
            run={() => onTrial([{ op: 'resample', ...target, spacing }])}>{tr('Resample', '重新采样')}</Apply>
        </>
      ) : tool === 'move' ? (
        <>
          <Vector labels={['ΔX', 'ΔY', 'ΔZ']} value={delta} set={setDelta} />
          <Apply disabled={locks.includes('shape') || !validDelta}
            run={() => onTrial([{ op: 'move_patch', ...target, delta }])}>{tr('Move patch', '移动面片')}</Apply>
        </>
      ) : named ? (
        <>
          {!sculpt && <SegmentedControl<'point' | 'map'> fullWidth value={mode}
            onChange={next => { if (mode !== next) select(undefined); setMode(next); }}
            ariaLabel={tr('Select particles', '选取粒子')} options={[
              { value: 'point', label: tr('Named point', '命名粒子') },
              { value: 'map', label: tr('Probe region', '投影框选') },
            ]} />}
          {byMap ? <Probe {...props} select={picked => {
            select(picked);
            if (picked?.count === 1) setSeed(picked.ranges[0][0]);
          }} /> : (
            <>
              <div className="vx-edit-row">
                <Field label={tr('Point ID', '粒子 ID') + ' · ' + points.length}>
                  <input className="vx-input vx-num" value={seed} onChange={e => setSeed(e.target.value)} />
                </Field>
                <button type="button" className="vx-btn" aria-label={tr('Previous point', '上一个粒子')}
                  disabled={seedIndex <= 0} onClick={() => setSeed(points[seedIndex - 1])}>‹</button>
                <button type="button" className="vx-btn" aria-label={tr('Next point', '下一个粒子')}
                  disabled={seedIndex + 1 >= points.length} onClick={() => setSeed(points[seedIndex + 1])}>›</button>
                <button type="button" className="vx-btn" disabled={!validSeed}
                  onClick={() => onQuery({ op: 'source', rep, ...target, point_id: seed })}>{tr('Inspect', '取样')}</button>
              </div>
              {!validSeed && <small role="alert">{tr('Unknown source point.', '未找到该源粒子。')}</small>}
              {(sculpt || tool === 'split') && (
                <div className="vx-edit-row">
                  <NumberField label={tr('Radius', '邻域半径')} min={0} value={radius} set={setRadius} />
                  <button type="button" className="vx-btn" disabled={!validSeed || !validRadius}
                    onClick={() => onQuery({ op: 'neighborhood', rep, target, seed, radius })}>{tr('Neighbors', '查看邻域')}</button>
                </div>
              )}
            </>
          )}
        </>
      ) : (
        <>
          <NumberField label={tr('Section', '曲面分段')} value={section} set={setSection} min={0} max={sections - 1} step={1} />
          <Vector labels={['U₀', 'U₁']} value={u} set={setU} min={0} max={1} step={0.01} />
          <Vector labels={['V₀', 'V₁']} value={v} set={setV} min={0} max={1} step={0.01} />
          <button type="button" className="vx-btn" onClick={() => onQuery({ op: 'coverage', rep, target, detail: 'full' })}>
            {tr('Inspect coverage', '查看表面覆盖率')}
          </button>
        </>
      )}
      {tool === 'paint' && (
        <>
          <Field label={tr('Paint', '涂色') + ' · ' + color}>
            <input type="color" className="vx-input" value={color} onChange={e => setColor(e.target.value)} />
          </Field>
          <Apply disabled={!region || locks.includes('color')} run={() => draw('paint')}>{tr('Paint selection', '涂色选区')}</Apply>
        </>
      )}
      {(tool === 'erase' || tool === 'restore') && (
        <Apply disabled={!region || locks.includes('shape')} run={() => draw(tool)}>
          {tool === 'erase' ? tr('Erase selection', '擦除选区') : tr('Restore selection', '恢复选区')}
        </Apply>
      )}
      {tool === 'split' && (maySplit ? (
        <>
          <Field label={tr('New part ID', '新部件 ID')}>
            <input className="vx-input" value={newPart} onChange={e => setNewPart(e.target.value)} />
          </Field>
          <small>{byMap ? tr('Only the selected points move.', '仅拆分框选粒子。') :
            tr('Grow from seed within radius, across colors.', '从种子点沿邻域扩展，不限制颜色。')}</small>
          <Apply disabled={!region || (!byMap && !validRadius) || !validId(newPart) || Object.hasOwn(source.parts, newPart)}
            run={() => {
              const split = { op: 'split' as const, ...target, new_part: newPart };
              if (!byMap) onTrial([{ ...split, seed, radius }]);
              else if (selection) onTrial([{ ...split, selection }]);
            }}>{tr('Split selection', '拆分选区')}</Apply>
        </>
      ) : <small>{tr('Split requires one surface and an unlocked rigid part.', '拆分要求单一表面表示和未锁定的刚性部件。')}</small>)}
      {sculpt && (
        <>
          {tool === 'slide' ? <Vector labels={['ΔX', 'ΔY', 'ΔZ']} value={delta} set={setDelta} />
            : tool === 'refine' ? <>
              <Field label={tr('New point prefix', '新增粒子前缀')}>
                <input className="vx-input" value={prefix} onChange={e => setPrefix(e.target.value)} />
              </Field>
              <NumberField label={tr('Spacing', '采样间距')} min={0} value={spacing} set={setSpacing} />
            </> : <NumberField label={tool === 'pull' ? tr('Signed distance', '位移距离（可为负）') : tr('Strength · 0–1', '强度 · 0–1')}
              value={strength} set={setStrength} step={0.1} />}
          <Apply disabled={locks.includes('shape') || !validSeed || !validRadius || !validSculpt}
            run={() => onTrial([{ op: 'sculpt', ...target, seed, radius, tool: sculpt }])}>
            {tr('Sculpt neighborhood', '局部塑形')}
          </Apply>
        </>
      )}
    </>
  );
}
