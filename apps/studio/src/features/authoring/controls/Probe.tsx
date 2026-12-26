import { useEffect, useRef, useState, type PointerEvent } from 'react';
import type { VoxletPointSelection, VoxletProbeGroup } from '@voxlet/web';
import { useI18n } from '../../../shared';
import { Vector, type ToolProps, type XY } from './fields';

type Rect = [number, number, number, number];
const size = 256;

export function Probe({ part, rep, patch, revision, action, timeMs, onQuery, busy, select }:
  ToolProps & { patch: string; select: (selection?: VoxletPointSelection) => void }) {
  const { tr } = useI18n();
  const canvas = useRef<HTMLCanvasElement>(null);
  const start = useRef<XY | null>(null);
  const [map, setMap] = useState<VoxletProbeGroup>();
  const [rect, setRect] = useState<Rect>([0, 0, size, size]);
  const [summary, setSummary] = useState('');
  const [x, y, w, h] = rect;
  const valid = rect.every(Number.isInteger) && x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= size && y + h <= size;

  function change(next: Rect) {
    setRect(next);
    select();
    setSummary('');
  }

  async function inspect(area: Rect) {
    change(area);
    const result = await onQuery({
      op: 'probe_region', rep, part, patch, action, revision,
      time_ms: timeMs,
      size: [size, size], detail: 'full', region: { kind: 'rect', rect: area },
    });
    if (result?.revision !== revision) return;
    const evidence = result.evidence;
    const hit = evidence?.groups?.find(g => g.revision === revision && g.rep === rep && g.part === part && g.patch === patch);
    if (area[2] === size && area[3] === size) setMap(hit);
    select(hit?.selection);
    setSummary((hit?.count ?? 0) + tr(' points', ' 个粒子') + ' · ' +
      (evidence?.ambiguous_pixels ?? 0) + tr(' ambiguous pixels', ' 个未确定像素'));
  }

  useEffect(() => {
    const ctx = canvas.current?.getContext('2d');
    if (!ctx || !map) return;
    ctx.clearRect(0, 0, size, size);
    ctx.fillStyle = '#729bbf';
    for (const [row, left, right] of map.runs) ctx.fillRect(left, row, right - left, 1);
    if (!valid) return;
    ctx.fillStyle = 'rgba(90,200,250,.25)';
    ctx.fillRect(x, y, w, h);
    ctx.strokeStyle = '#64d2ff';
    ctx.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);
  }, [map, x, y, w, h, valid]);

  const at = (event: PointerEvent<HTMLCanvasElement>): XY => {
    const r = event.currentTarget.getBoundingClientRect();
    const clamp = (v: number) => Math.min(size - 1, Math.max(0, Math.floor(v * size)));
    return [clamp((event.clientX - r.left) / r.width), clamp((event.clientY - r.top) / r.height)];
  };
  function drag(event: PointerEvent<HTMLCanvasElement>, finish: boolean) {
    if (!start.current || busy) return;
    const [a, b] = start.current;
    const [u, v] = at(event);
    const area: Rect = [Math.min(a, u), Math.min(b, v), Math.abs(a - u) + 1, Math.abs(b - v) + 1];
    if (!finish) return change(area);
    start.current = null;
    void inspect(area);
  }

  return (
    <>
      <small>{tr('Default camera · Only this patch · Drag to select', '默认镜头 · 仅当前面片 · 拖动框选')}</small>
      {map && (
        <canvas className="vx-edit-map" ref={canvas} width={size} height={size} style={{ width: 212 }}
          aria-label={tr('Particle map', '粒子投影图')}
          onPointerDown={e => {
            if (busy || !e.isPrimary || e.button !== 0) return;
            e.currentTarget.setPointerCapture(e.pointerId);
            start.current = at(e);
          }}
          onPointerMove={e => drag(e, false)} onPointerUp={e => drag(e, true)}
          onLostPointerCapture={() => { start.current = null; }} />
      )}
      <Vector labels={['X', 'Y', tr('Width', '宽'), tr('Height', '高')]} value={rect} set={change} min={0} max={size} step={1} />
      <div className="vx-edit-row">
        <button type="button" className="vx-btn" onClick={() => inspect([0, 0, size, size])}>
          {tr('Map patch', '投影整片')}
        </button>
        <button type="button" className="vx-btn" disabled={!valid} onClick={() => inspect(rect)}>
          {tr('Probe area', '探测选区')}
        </button>
      </div>
      {summary && <small role="status">{summary}</small>}
    </>
  );
}
