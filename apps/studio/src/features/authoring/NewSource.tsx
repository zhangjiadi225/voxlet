import { useState } from 'react';
import type { VoxletAuthorResult, VoxletRegionOptions, VoxletSplitInput } from '@voxlet/web';
import { previewAsset, type StudioAsset } from '../../registries';
import { useI18n } from '../../shared';
import { download } from './library';
import type { SourceProps } from './ProjectShelf';

type Mode = 'regions' | 'image' | 'mask' | 'layers';
const hex = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));

async function decode(file: File) {
  const image = await createImageBitmap(file);
  try {
    const canvas = document.createElement('canvas');
    canvas.width = image.width;
    canvas.height = image.height;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Image decoding unavailable');
    ctx.drawImage(image, 0, 0);
    const data = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
    const rows: string[] = [];
    for (let y = 0; y < canvas.height; y++) {
      const i = y * canvas.width * 4;
      rows.push(Array.from(data.subarray(i, i + canvas.width * 4), b => hex[b]).join(''));
    }
    return { size: [canvas.width, canvas.height] as [number, number], pixels: rows.join('') };
  } finally {
    image.close();
  }
}

const recipe = {
  id: 'spark', fps: 4, palette: { a: '#64d2ff', b: '#ffffff' },
  frames: [
    ['..a..', '..b..', 'abbba', '..b..', '..a..'],
    ['.....', '..a..', '.aba.', '..a..', '.....'],
  ],
};

export function NewSource({ busy, open, run, add }: SourceProps & { busy: boolean; add: (asset: StudioAsset) => void }) {
  const { tr } = useI18n();
  const [mode, setMode] = useState<Mode>('regions');
  const [files, setFiles] = useState<File[]>([]);
  const [name, setName] = useState('drawing');
  const [group, setGroup] = useState<'alpha' | 'rgba'>('alpha');
  const [analysis, setAnalysis] = useState<VoxletAuthorResult>();
  const [assignments, setAssignments] = useState('');
  const [pair, setPair] = useState<[number, number]>([1, 1]);
  const [tolerance, setTolerance] = useState(0);
  const [channel, setChannel] = useState<'luma' | 'alpha'>('luma');
  const [text, setText] = useState(JSON.stringify(recipe, null, 2));
  const [pixel, setPixel] = useState<Uint8Array>();

  function create() {
    void run(async send => {
      const planes = await Promise.all(files.map(decode));
      const { size, pixels } = planes[0];
      if (planes.some(p => p.size[0] !== size[0] || p.size[1] !== size[1])) {
        throw new Error(tr('All images must have the same dimensions', '所有图像尺寸必须一致'));
      }
      let result: VoxletAuthorResult;
      if (mode === 'regions') {
        const options: VoxletRegionOptions = { grid: pair, group };
        if (analysis?.source_id) {
          options.confirm = {
            ...JSON.parse(assignments), source_id: analysis.source_id, entity_id: name, rep: 'front',
          };
        }
        ({ result } = await send({ kind: 'run', request: { op: 'regions', size, rgba_hex: pixels, options } }));
        if (!options.confirm) {
          const regions = result.frames!.map(frame => frame.regions.map(r => r.id));
          setAnalysis(result);
          setAssignments(JSON.stringify({
            parts: [{ part: 'body', role: 'body', regions }],
            clip: { action: 'idle', edges_ms: Array.from({ length: regions.length + 1 }, (_, i) => i * 125), looped: true },
          }, null, 2));
          return;
        }
      } else {
        const input: VoxletSplitInput = mode === 'layers' ? { kind: 'layers', layers: planes.map(p => p.pixels) }
          : mode === 'mask' ? { kind: 'mask', image: pixels, mask: planes[1].pixels, channel }
          : { kind: 'image', image: pixels, seed: pair, tolerance };
        ({ result } = await send({ kind: 'run', request: { op: 'split', entity_id: name, size, input } }));
      }
      if (!result.candidate) throw new Error('Missing source');
      await open(send, { source: result.candidate, policy: {} });
      setAnalysis(undefined);
    });
  }

  return <>
    <details className="vx-card">
      <summary>{tr('Image to editable parts', '从图片创建可编辑部件')}</summary>
      <fieldset className="vx-edit" disabled={busy}>
        <select className="vx-input" aria-label={tr('Source type', '素材类型')} value={mode} onChange={e => {
          const selected = e.target.value as Mode;
          setMode(selected);
          setPair(selected === 'regions' ? [1, 1] : [0, 0]);
          setAnalysis(undefined);
          setFiles([]);
        }}>
          <option value="regions">{tr('2D · Region assignment', '2D · 像素区域归属')}</option>
          <option value="image">{tr('3D · Seed split', '3D · 种子点拆分')}</option>
          <option value="mask">{tr('3D · Image + mask', '3D · 原图与遮罩')}</option>
          <option value="layers">{tr('3D · Aligned layers', '3D · 对齐图层')}</option>
        </select>
        <label>{tr('Entity ID', '实体标识')}<input className="vx-input" value={name} onChange={e => setName(e.target.value)} /></label>
        <label>{mode === 'layers' ? tr('Layers from back to front', '从后到前的图层') : tr('Image', '原图')}
          <input key={mode} className="vx-input" type="file" accept="image/png,image/jpeg,image/webp" multiple={mode === 'layers'}
            onChange={e => { setFiles(Array.from(e.target.files ?? [])); setAnalysis(undefined); }} />
        </label>
        {mode === 'mask' && <>
          <label>{tr('Mask', '遮罩')}
            <input className="vx-input" type="file" accept="image/png,image/webp" disabled={!files[0]}
              key={files[0]?.name} onChange={e => setFiles([files[0], ...Array.from(e.target.files ?? [])])} />
          </label>
          <select aria-label={tr('Channel', '通道')} value={channel} className="vx-input"
            onChange={e => setChannel(e.target.value as 'luma' | 'alpha')}>
            <option value="luma">{tr('Luminance', '亮度')}</option><option value="alpha">{tr('Alpha', '透明度')}</option>
          </select>
        </>}
        {mode === 'layers' && files.map((file, i) => <div key={i} className="vx-author-row">
          <button className="vx-btn" disabled={!i} onClick={() => {
            const next = [...files];
            [next[i - 1], next[i]] = [next[i], next[i - 1]];
            setFiles(next);
          }}>↑</button>{file.name}
        </div>)}
        {(mode === 'regions' || mode === 'image') && <div className="vx-edit-row">
          {pair.map((n, i) => <label key={i} className="vx-edit-field">
            {mode === 'regions' ? [tr('Columns', '列数'), tr('Rows', '行数')][i] : ['X · px', 'Y · px'][i]}
            <input className="vx-input" type="number" min={mode === 'regions' ? 1 : 0} step={1} value={n}
              onChange={e => { const next: typeof pair = [...pair]; next[i] = Number(e.target.value); setPair(next); setAnalysis(undefined); }} />
          </label>)}
          {mode === 'image' && <label className="vx-edit-field">{tr('Tolerance', '容差')}
            <input className="vx-input" type="number" min={0} value={tolerance} onChange={e => setTolerance(Number(e.target.value))} />
          </label>}
        </div>}
        {mode === 'regions' && <select className="vx-input" aria-label={tr('Grouping', '分组方式')} value={group}
          onChange={e => { setGroup(e.target.value as 'alpha' | 'rgba'); setAnalysis(undefined); }}>
          <option value="alpha">{tr('Connected pixels', '连通像素')}</option>
          <option value="rgba">{tr('Exact color', '按精确颜色')}</option>
        </select>}
        {analysis && <>
          <small>{tr('Assign each region once per frame. Review the proposed single layer and timing.', '请确认单层分配和帧时长。每帧的每个区域只能分配一次。')}</small>
          <details><summary>{tr('Region map', '区域编号与范围')}</summary>
            <pre>{JSON.stringify(analysis.frames?.map(f => f.regions.map(r => [r.id, r.bounds])), null, 1)}</pre>
          </details>
          <textarea aria-label={tr('Region assignments', '区域分配')} rows={9} value={assignments} onChange={e => setAssignments(e.target.value)} />
        </>}
        <button className="vx-btn vx-btn-primary" disabled={!name.trim() || !files.length || (mode === 'mask' && files.length !== 2)}
          onClick={create}>{mode === 'regions' && !analysis ? tr('Find regions', '识别区域') : tr('Confirm & open', '确认并打开')}</button>
      </fieldset>
    </details>
    <details className="vx-card">
      <summary>{tr('Craft a pixel sprite', '点阵精灵工坊')}</summary>
      <textarea disabled={busy} aria-label="Pixel grid" rows={10} value={text} onChange={e => { setText(e.target.value); setPixel(undefined); }} />
      <div className="vx-author-row">
        <button disabled={busy} className="vx-btn" onClick={() => void run(async send => {
          const input = JSON.parse(text);
          const result = await send({ kind: 'pixel', recipe: text });
          const bytes = result.files.get('scene.vxc')!;
          setPixel(bytes);
          add(previewAsset(input.id || 'Pixel sprite', bytes, false, 'Pixel grid', '*'));
        })}>{tr('Create sprite', '生成精灵')}</button>
        {pixel && <button className="vx-btn" onClick={() => download('sprite.vxc', pixel)}>↓ .vxc</button>}
        <button className="vx-btn" disabled={busy} onClick={() => void run(async () => download('recipe.json', JSON.parse(text)))}>↓ JSON</button>
      </div>
    </details>
  </>;
}
