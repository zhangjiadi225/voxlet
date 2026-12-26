import { useEffect, useMemo, useRef, useState } from 'react';
import type { VoxletPixelLayers } from '@voxlet/web';
import { useI18n } from '../../../shared';
import { Apply, Field, NumberField, Vector, type ToolProps, type XY } from './fields';

interface Region {
  source_frame: number;
  transform: [number, number, number, number, number, number];
  runs: [number, number, number][];
}

interface FrameMap {
  action: string;
  beat: number;
  parts: Record<string, Region>;
}

export function pixelFrames(bytes?: Uint8Array): FrameMap[] {
  if (!bytes) return [];
  const map = JSON.parse(new TextDecoder().decode(bytes));
  return map.kind === 'pixels' ? map.frames : [];
}

function hexColor(value: string) {
  const hex = value.trim().replace(/^#+/, '').toLowerCase();
  const expanded = hex.length < 5 ? Array.from(hex, digit => digit + digit).join('') : hex;
  return '#' + (expanded.length === 8 && expanded.endsWith('ff') ? expanded.slice(0, 6) : expanded);
}

// Reuse an exact swatch, or allocate an unused fixed-width printable ASCII key.
// The compiler reserves dot and space runs for transparent pixels.
function swatch(palette: Record<string, string>, color: string, width: number) {
  const existing = Object.keys(palette).find(g => hexColor(palette[g]) === color);
  if (existing) return { glyph: existing };
  for (let ordinal = 0; ; ordinal++) {
    let code = ordinal;
    let glyph = '';
    do {
      glyph = String.fromCharCode(33 + code % 94) + glyph;
      code = Math.floor(code / 94);
    } while (code);
    if (glyph.length > width) return;
    glyph = glyph.padStart(width, '!');
    if (glyph !== '.'.repeat(width) && !Object.hasOwn(palette, glyph)) return { glyph, color };
  }
}

type Contributor = { part: string; source_frame: number; source_pixel: XY };

export function PixelTools({ pixels, frames, source, part, rep, action, beat, revision, onTrial, onQuery, busy }:
  ToolProps & { pixels: VoxletPixelLayers; frames: FrameMap[] }) {
  const { tr } = useI18n();
  const [w, h] = pixels.canvas;
  const layer = pixels.layers.find(l => l.part === part)!;
  const region = frames.find(f => f.action === action && f.beat === beat)?.parts[part];
  const [row = 0, col = 0] = region?.runs[0] ?? [];
  const [canvas, setCanvas] = useState<XY>([col, row]);
  const [from, setFrom] = useState<string>();
  const [color, setColor] = useState('#ffb340');
  const [shift, setShift] = useState<XY>([1, 0]);
  const [x, y] = canvas;
  const map = useRef<HTMLCanvasElement>(null);
  const width = useMemo(() => Object.keys(pixels.palette)[0]?.length ?? 1, [pixels]);
  const previousColor = from ? hexColor(pixels.palette[from]) : '';
  const paintColor = color + previousColor.slice(7);
  const target = useMemo(() => swatch(pixels.palette, paintColor, width), [pixels, paintColor, width]);
  const locked = source.parts[part].locked ?? [];
  const validXY = Number.isInteger(x) && Number.isInteger(y) && x >= 0 && x < w && y >= 0 && y < h;
  const slice = { part, action, beat };

  // Draw only confirmed visible runs. The compiler resolves the exact source
  // swatch on pick, including rotated samples and translucent overlaps.
  useEffect(() => {
    const ctx = map.current?.getContext('2d');
    if (!ctx || !region) return;
    ctx.clearRect(0, 0, w, h);
    const rows = layer.frames[region.source_frame];
    const { a, b, c, d, e, f } = new DOMMatrix(region.transform).inverse();
    for (const [py, left, right] of region.runs) {
      for (let px = left; px < right; px++) {
        const u = Math.floor(a * (px + 0.5) + c * (py + 0.5) + e) * width;
        const v = Math.floor(b * (px + 0.5) + d * (py + 0.5) + f);
        const hex = pixels.palette[rows[v]?.slice(u, u + width)];
        if (!hex) continue;
        ctx.fillStyle = hexColor(hex);
        ctx.fillRect(px, py, 1, 1);
      }
    }
    if (validXY) {
      ctx.strokeStyle = '#5ac8fa';
      ctx.lineWidth = Math.max(0.25, w / 140);
      ctx.strokeRect(x, y, 1, 1);
    }
  }, [region, layer, pixels, w, h, width, x, y, validXY]);

  async function inspect(at: XY) {
    setCanvas(at);
    setFrom(undefined);
    const result = await onQuery({ op: 'pixel', rep, action, beat, canvas: at });
    if (result?.revision !== revision) return;
    const contributors = result.evidence?.contributors as Contributor[];
    const owner = contributors.find(c => c.part === part);
    if (!owner) return setFrom('');
    const [u, v] = owner.source_pixel;
    setFrom(layer.frames[owner.source_frame][v].slice(u * width, (u + 1) * width));
  }

  const change = (at: XY) => { setCanvas(at); setFrom(undefined); };
  const blocked = !from || !target || from === target.glyph || locked.includes('color');
  return (
    <>
      {region && (
        <>
          <small>{tr('Pick a visible pixel on this layer', '点选当前图层的可见像素')} · {w} × {h}</small>
          <canvas ref={map} className="vx-edit-map" width={w} height={h}
            aria-label={tr('Visible pixels', '可见像素')} style={{ width: 'min(100%, ' + (212 * w / h) + 'px)' }}
            onClick={e => {
              if (busy) return;
              const r = e.currentTarget.getBoundingClientRect();
              void inspect([Math.floor((e.clientX - r.left) * w / r.width), Math.floor((e.clientY - r.top) * h / r.height)]);
            }} />
        </>
      )}
      <div className="vx-edit-row">
        <NumberField label="X" value={x} set={n => change([n, y])} min={0} max={w - 1} step={1} />
        <NumberField label="Y" value={y} set={n => change([x, n])} min={0} max={h - 1} step={1} />
        <button type="button" className="vx-btn" disabled={!validXY} onClick={() => inspect(canvas)}>{tr('Pick', '取样')}</button>
      </div>
      {from === '' && <small role="alert">{tr('No visible pixel from this part here.', '此处没有当前部件的可见像素。')}</small>}
      {!locked.includes('color') && (
        <>
          <Field label={tr('Paint color', '绘制颜色') + ' · ' + (from ? previousColor + ' → ' : '') + paintColor}>
            <input className="vx-input" type="color" value={color} onChange={e => setColor(e.target.value)} />
          </Field>
          {!target && <small role="alert">{tr('Palette full. Pick an existing color.', '色板已满，请使用已有颜色。')}</small>}
          <div className="vx-edit-row">
            <Apply disabled={blocked} run={() => target && onTrial([{ op: 'paint_pixel', ...slice, canvas, ...target }])}>
              {tr('Paint pixel', '重绘像素')}
            </Apply>
            <Apply disabled={blocked} run={() => target && from && onTrial([{ op: 'recolor_visible', ...slice, from, ...target }])}>
              {tr('Replace visible color', '替换可见同色像素')}
            </Apply>
          </div>
        </>
      )}
      {!locked.includes('motion') && action !== '__rest' && (
        <>
          <Vector labels={['ΔX · px', 'ΔY · px']} value={shift} set={setShift} />
          <Apply disabled={!shift.every(Number.isFinite) || !shift.some(Boolean)}
            run={() => onTrial([{ op: 'shift_layer', ...slice, delta_px: shift }])}>
            {tr('Shift layer at beat', '偏移当前帧图层')}
          </Apply>
        </>
      )}
      {action === '__rest' && <small>{tr('Rest edits keep existing actions unchanged. Select an action to shift a layer.', '静止姿态的修改不影响已有动作。选择动作后可偏移图层。')}</small>}
    </>
  );
}
