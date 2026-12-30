import type { VoxletCompositor } from '@voxlet/web/runtime';
import { clamp, dark, direction, ease, release, type Frame } from '../story/shots';
import { frameSkipped } from '../story/assets';
import { random } from './random';

// Snapshot just the debris colours, once per transition or viewport change.
// All subsequent mask samples read a static threshold texture on the GPU.
function tiles(c: VoxletCompositor, harbor: HTMLCanvasElement, texture: number, { width: w, height: h }: Frame) {
  const edge = Math.max(4, Math.sqrt(w * h / direction.cells));
  const grid = document.createElement('canvas');
  const cols = grid.width = Math.ceil(w / edge);
  const rows = grid.height = Math.ceil(h / edge);
  if (!c.draw()) throw frameSkipped;
  const lookup = grid.getContext('2d')!;
  lookup.drawImage(harbor, 0, 0, cols, rows);
  const colors = lookup.getImageData(0, 0, cols, rows).data;
  const rgba = new Uint8Array(cols * rows * 4);
  const dx = w / cols, dy = h / rows;
  const span = dark - release - 570;
  const cells = Array.from({ length: cols * rows }, (_, i) => {
    const x = (i % cols + .5) / cols, y = (Math.floor(i / cols) + .5) / rows;
    const seed = random(i + 343);
    const distance = (1 - x) * .79 + (1 - y) * .21;
    const curl = .043 * Math.sin(y * 11 + x * 6) + .018 * Math.sin(y * 23 - x * 8);
    const when = clamp(distance + curl + .086 * (seed - .5), 0, 1);
    const start = Math.round(65535 * when);
    rgba[4 * i] = start >> 8;
    rgba[4 * i + 1] = start & 255;
    rgba[4 * i + 3] = 255;
    const at = release + when * span;
    const color = colors[4 * i] * 65536 + colors[4 * i + 1] * 256 + colors[4 * i + 2];
    return { x: x * w, y: y * h, at, color, life: 315 + 250 * random(i + 718),
      vx: edge * (2 + 14 * seed), vy: edge * (-9 + 14 * random(i + 21)), spin: seed * 4 - 2 };
  });
  c.upload(texture, { width: cols, height: rows, rgba });
  return (f: Frame) => {
    const now = f.ms;
    c.quad(0, 0, w, h, { texture, nearest: true, blend: 'in',
      mask: { time: (now - release) / span, duration: 112 / span, invert: true, precision: 16 } });
    // Debris lives behind the running rig in the same depth-tested batch.
    f.fragments = batch => {
      for (const p of cells) {
        const k = (now - p.at) / p.life;
        if (k <= 0 || k >= 1) continue;
        const t = k * k * direction.drift;
        const x = p.x + p.vx * t, y = p.y + p.vy * t + edge * 5 * t * k;
        const alpha = ease(0, .15, k) * (1 - ease(.42, 1, k));
        const d = 1 - .93 * k * k;
        batch.rect(x, y, dx * d, dy * d, { color: p.color, alpha, rotation: p.spin * t, depth: .995 });
        if (p.spin > 1.66) {
          const s = edge * (.14 + .22 * k);
          batch.rect(x + dx * .38, y - dy * .31, s, s, { color: p.color > 0x822000 ? 0xffd88c : 0x98bffe,
            alpha: alpha * .68, rotation: t * 4, depth: .994 });
        }
      }
    };
  };
}

export function dissolve(texture: number) {
  let draw: ReturnType<typeof tiles> | undefined;
  let width = 0, height = 0;
  return (c: VoxletCompositor, surface: HTMLCanvasElement, f: Frame) => {
    if (f.ms < release || f.ms >= dark) {
      if (draw) c.remove(texture);
      draw = undefined;
      return;
    }
    if (!draw || width !== f.width || height !== f.height) {
      // Keep the previous dimensions until capture succeeds so a skipped
      // resize cannot reuse the old palette with a new viewport.
      draw = tiles(c, surface, texture, f);
      width = f.width;
      height = f.height;
    }
    draw(f);
  };
}
