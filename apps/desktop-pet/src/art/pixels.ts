import type { VoxletEffects } from '@voxlet/web/runtime';

type RectBounds = { x0: number; y0: number; x1: number; y1: number };
type ClipBounds = RectBounds & { arch?: number };

type LegacyCanvas2D = Pick<
  CanvasRenderingContext2D,
  | 'fillStyle'
  | 'fillRect'
  | 'createRadialGradient'
  | 'save'
  | 'restore'
  | 'translate'
  | 'beginPath'
  | 'rect'
  | 'clip'
>;

export type Brush = ParticleBrush | LegacyCanvas2D;

const clampByte = (value: number) => Math.max(0, Math.min(255, Math.round(value)));

export function parseColor(input: string): { color: number; alpha: number } {
  const s = input.trim();
  if (/^#[0-9a-f]+$/i.test(s)) {
    const hex = s.slice(1);
    if (hex.length === 3 || hex.length === 4) {
      const r = parseInt(hex[0] + hex[0], 16);
      const g = parseInt(hex[1] + hex[1], 16);
      const b = parseInt(hex[2] + hex[2], 16);
      const a = hex.length === 4 ? parseInt(hex[3] + hex[3], 16) : 255;
      return { color: (r << 16) | (g << 8) | b, alpha: a / 255 };
    }
    if (hex.length === 6 || hex.length === 8) {
      const r = parseInt(hex.slice(0, 2), 16);
      const g = parseInt(hex.slice(2, 4), 16);
      const b = parseInt(hex.slice(4, 6), 16);
      const a = hex.length === 8 ? parseInt(hex.slice(6, 8), 16) : 255;
      return { color: (r << 16) | (g << 8) | b, alpha: a / 255 };
    }
  }
  const rgbMatch = /^(rgba?)\(([^()]+)\)$/i.exec(s);
  if (rgbMatch) {
    const channels = rgbMatch[2].split(',').map((v) => v.trim());
    const expected = rgbMatch[1].toLowerCase() === 'rgba' ? 4 : 3;
    if (channels.length === expected &&
        channels.every((v) => /^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(v) && Number.isFinite(Number(v)))) {
      const [r, g, b, a = 1] = channels.map(Number);
      return { color: (clampByte(r) << 16) | (clampByte(g) << 8) | clampByte(b), alpha: Math.max(0, Math.min(1, a)) };
    }
  }
  throw new Error('Unsupported color: ' + input);
}

/** Records ordered pixel primitives into a VoxletEffects batch using viewport center semantics. */
export class ParticleBrush {
  readonly fx: VoxletEffects;
  private tx = 0;
  private ty = 0;
  private clip?: ClipBounds;
  private cutout?: RectBounds;

  constructor(fx: VoxletEffects) {
    this.fx = fx;
  }

  withOffset(dx: number, dy: number, fn: () => void) {
    const prevX = this.tx;
    const prevY = this.ty;
    this.tx += dx;
    this.ty += dy;
    try {
      fn();
    } finally {
      this.tx = prevX;
      this.ty = prevY;
    }
  }

  withClip(x: number, y: number, w: number, h: number, fn: () => void, arch?: number) {
    const prev = this.clip;
    const next: ClipBounds = {
      x0: x + this.tx,
      y0: y + this.ty,
      x1: x + this.tx + w,
      y1: y + this.ty + h,
      arch,
    };
    this.clip = prev
      ? {
          x0: Math.max(prev.x0, next.x0),
          y0: Math.max(prev.y0, next.y0),
          x1: Math.min(prev.x1, next.x1),
          y1: Math.min(prev.y1, next.y1),
          arch: arch ?? prev.arch,
        }
      : next;
    try {
      fn();
    } finally {
      this.clip = prev;
    }
  }

  withCutout(x: number, y: number, w: number, h: number, fn: () => void) {
    const prev = this.cutout;
    this.cutout = {
      x0: x + this.tx,
      y0: y + this.ty,
      x1: x + this.tx + w,
      y1: y + this.ty + h,
    };
    try {
      fn();
    } finally {
      this.cutout = prev;
    }
  }

  private emitRect(x0: number, y0: number, x1: number, y1: number, color: number, alpha: number) {
    if (x1 <= x0 || y1 <= y0) return;
    this.fx.rect((x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0, { color, alpha });
  }

  private emitClipped(x0: number, y0: number, x1: number, y1: number, color: number, alpha: number) {
    if (x1 <= x0 || y1 <= y0) return;
    const clip = this.clip;
    if (!clip?.arch) {
      this.emitRect(x0, y0, x1, y1, color, alpha);
      return;
    }
    const r = Math.min(clip.arch, (clip.x1 - clip.x0) / 2, clip.y1 - clip.y0);
    const archEnd = clip.y0 + r;
    if (y0 >= archEnd || (x0 >= clip.x0 + r && x1 <= clip.x1 - r)) {
      this.emitRect(x0, y0, x1, y1, color, alpha);
      return;
    }
    const rowEnd = Math.min(y1, Math.ceil(archEnd));
    for (let row = Math.floor(y0); row < rowEnd; row++) {
      const py0 = Math.max(y0, row);
      const py1 = Math.min(y1, row + 1);
      const dy = archEnd - (py0 + py1) / 2;
      if (dy <= 0) {
        this.emitRect(x0, py0, x1, py1, color, alpha);
        continue;
      }
      const dx = Math.sqrt(Math.max(0, r * r - dy * dy));
      const leftBound = clip.x0 + r - dx;
      const rightBound = clip.x1 - r + dx;
      this.emitRect(Math.max(x0, leftBound), py0, Math.min(x1, rightBound), py1, color, alpha);
    }
    if (y1 > rowEnd) this.emitRect(x0, rowEnd, x1, y1, color, alpha);
  }

  rect(x: number, y: number, width: number, height: number, color: string) {
    const { color: rgb, alpha } = parseColor(color);
    if (alpha <= 0) return;
    let rx = Math.round(x) + this.tx;
    let ry = Math.round(y) + this.ty;
    let rw = Math.round(width);
    let rh = Math.round(height);
    if (rw < 0) {
      rx += rw;
      rw = -rw;
    }
    if (rh < 0) {
      ry += rh;
      rh = -rh;
    }
    const minX = this.clip ? Math.max(0, this.clip.x0) : 0;
    const minY = this.clip ? Math.max(0, this.clip.y0) : 0;
    const maxX = this.clip ? Math.min(this.fx.width, this.clip.x1) : this.fx.width;
    const maxY = this.clip ? Math.min(this.fx.height, this.clip.y1) : this.fx.height;
    const x0 = Math.max(rx, minX);
    const y0 = Math.max(ry, minY);
    const x1 = Math.min(rx + rw, maxX);
    const y1 = Math.min(ry + rh, maxY);
    if (x1 <= x0 || y1 <= y0) return;

    const hole = this.cutout;
    if (!hole || x1 <= hole.x0 || x0 >= hole.x1 || y1 <= hole.y0 || y0 >= hole.y1) {
      this.emitClipped(x0, y0, x1, y1, rgb, alpha);
      return;
    }
    const iy0 = Math.max(y0, hole.y0);
    const iy1 = Math.min(y1, hole.y1);
    this.emitClipped(x0, y0, x1, iy0, rgb, alpha);
    this.emitClipped(x0, iy1, x1, y1, rgb, alpha);
    this.emitClipped(x0, iy0, Math.min(x1, hole.x0), iy1, rgb, alpha);
    this.emitClipped(Math.max(x0, hole.x1), iy0, x1, iy1, rgb, alpha);
  }

  glow(x: number, y: number, radius: number, color: string) {
    if (!(radius > 0)) return;
    const { color: rgb, alpha } = parseColor(color);
    if (alpha <= 0) return;
    const cx = x + this.tx;
    const cy = y + this.ty;
    const minX = this.clip ? Math.max(0, this.clip.x0) : 0;
    const minY = this.clip ? Math.max(0, this.clip.y0) : 0;
    const maxX = this.clip ? Math.min(this.fx.width, this.clip.x1) : this.fx.width;
    const maxY = this.clip ? Math.min(this.fx.height, this.clip.y1) : this.fx.height;
    if (cx + radius <= minX || cx - radius >= maxX || cy + radius <= minY || cy - radius >= maxY) return;
    this.fx.ellipse(cx, cy, radius, radius, { color: rgb, alpha, falloff: 1 });
  }
}

export function mix(a: string, b: string, portion: number) {
  const channel = (s: string, offset: number) => parseInt(s.slice(offset, offset + 2), 16);
  return (
    '#' +
    [1, 3, 5]
      .map((n) =>
        Math.round(channel(a, n) * (1 - portion) + channel(b, n) * portion)
          .toString(16)
          .padStart(2, '0')
      )
      .join('')
  );
}
export const shade = (s: string, p = 0.32) => mix(s, '#24182d', p);
export const light = (s: string, p = 0.32) => mix(s, '#ffefbf', p);

export function withOffset(c: Brush, dx: number, dy: number, fn: () => void) {
  if (c instanceof ParticleBrush) {
    c.withOffset(dx, dy, fn);
    return;
  }
  c.save();
  c.translate(dx, dy);
  try {
    fn();
  } finally {
    c.restore();
  }
}

export function withClip(c: Brush, x: number, y: number, w: number, h: number, fn: () => void, arch?: number) {
  if (c instanceof ParticleBrush) {
    c.withClip(x, y, w, h, fn, arch);
    return;
  }
  c.save();
  c.beginPath();
  c.rect(x, y, w, h);
  c.clip();
  try {
    fn();
  } finally {
    c.restore();
  }
}

export function withCutout(c: Brush, x: number, y: number, w: number, h: number, fn: () => void) {
  if (c instanceof ParticleBrush) {
    c.withCutout(x, y, w, h, fn);
    return;
  }
  c.save();
  c.beginPath();
  c.rect(0, 0, 256, 160);
  c.rect(x, y, w, h);
  c.clip('evenodd');
  try {
    fn();
  } finally {
    c.restore();
  }
}

export function rect(c: Brush, x: number, y: number, width: number, height: number, color: string) {
  if (c instanceof ParticleBrush) {
    c.rect(x, y, width, height, color);
    return;
  }
  c.fillStyle = color;
  c.fillRect(Math.round(x), Math.round(y), Math.round(width), Math.round(height));
}
export function oval(c: Brush, x: number, y: number, w: number, h: number, color: string) {
  for (let i = -h; i <= h; i++) {
    const side = Math.round(w * Math.sqrt(1 - (i / (h + 0.3)) ** 2));
    rect(c, x - side, y + i, side * 2 + 1, 1, color);
  }
}
export function box(c: Brush, x: number, y: number, w: number, h: number, color: string) {
  rect(c, x - 1, y - 1, w + 2, h + 2, shade(color, 0.68));
  rect(c, x, y, w, h, color);
  rect(c, x, y, w, 1, light(color, 0.53));
  rect(c, x + w - 2, y + 1, 2, h - 1, shade(color, 0.23));
  rect(c, x, y + h - 2, w, 2, shade(color, 0.38));
}
export function glow(c: Brush, x: number, y: number, radius: number, color: string) {
  if (c instanceof ParticleBrush) {
    c.glow(x, y, radius, color);
    return;
  }
  const gradient = c.createRadialGradient(x, y, 0, x, y, radius);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, color.slice(0, 7) + '00');
  c.fillStyle = gradient;
  c.fillRect(x - radius, y - radius, radius * 2, radius * 2);
}
