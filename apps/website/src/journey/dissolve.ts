import type { LightBrush } from '../engine/brush';
import { clamp, direction, ease, mix, type Frame } from '../story/shots';
import { random } from './random';

// One grid assigns a release time and the colour under every fragment.
// The mask gives way to black. The next scene waits until the last spark dies.
export function dissolve(reply: HTMLCanvasElement, f: Frame) {
  const { width, height } = f;
  const cell = Math.max(4, Math.sqrt(width * height / direction.cells));
  const grid = document.createElement('canvas');
  const cols = grid.width = Math.ceil(width / cell);
  const rows = grid.height = Math.ceil(height / cell);
  const ctx = grid.getContext('2d')!;
  const [tipX, tipY] = [width*.525,height*.465];
  const extent = Math.hypot(Math.max(width - tipX, tipX), Math.max(height - tipY, tipY));
  const w = width, h = height;
  const cx = width * .5, cy = height * .49;
  const unit = Math.min(width, height);
  ctx.drawImage(reply, 0, 0, w / cell, h / cell);
  const mask = ctx.getImageData(0, 0, cols, rows);
  const pixels = Array.from({ length: cols * rows }, (_, i) => {
    const x = (i % cols + .5) * cell;
    const y = (Math.floor(i / cols) + .5) * cell;
    const distance = Math.hypot(x - tipX, y - tipY) / extent;
    const seed = random(i);
    const wave = Math.sin(y * .037 + x * .01) * .014 + Math.sin(y * .011 - x * .022) * .018;
    const start = Math.max(.083, .09 + (1-distance) * .278 + random(i + 407) * .064 + wave);
    const end = .6 + .125 * distance + .082 * random(i + 57);
    const color = mask.data[4*i] * 65536 + mask.data[4*i+1] * 256 + mask.data[4*i+2];
    const arc = .5 + .32 * Math.sin(x * .018 + y * .012) + .65 * seed;
    return { dx: x - cx, dy: y - cy, color, start, end, seed, arc };
  });
  return {
    uncover(c: CanvasRenderingContext2D, t: number) {
      for (let i = 0; i < pixels.length; i++) {
        const { start } = pixels[i];
        mask.data[4*i+3] = 255 * (1 - ease(start - .02, start + .017, t));
      }
      ctx.putImageData(mask, 0, 0);
      c.clearRect(0, 0, width, height);
      c.drawImage(reply, 0, 0, w, h);
      c.save();
      c.globalCompositeOperation = 'destination-in';
      c.imageSmoothingEnabled = false;
      c.drawImage(grid, 0, 0, cols * cell, rows * cell);
      c.restore();
    },
    gather(batch: LightBrush, t: number) {
      const power = direction.light;
      for (const { dx, dy, color, start, end, seed, arc } of pixels) {
        if (t < start - .02 || t >= end) continue;
        const k = clamp((t - start) / (end - start));
        const lift = Math.sin(Math.PI * k);
        const roll = direction.drift * arc * k * k * 1.9;
        const r = 1 - ease(.07, 1, k);
        const cos = r * Math.cos(roll), sin = r * Math.sin(roll);
        const wind = cell * lift * (seed - .5) * 5;
        const x = cx + dx * cos - dy * sin + wind;
        const y = cy + dx * sin + dy * cos - lift * (wind + .063 * unit);
        const size = (cell + .5) * mix(1, .08 + .26 * seed ** 3, ease(0, .57, k)) * (1 - .77 * k * k);
        const alpha = 1 - ease(.77, 1, k);
        const rotation = roll + lift * seed;
        const heat = ease(.015, .54, k);
        const gold = seed < .1 ? 0xc1edff : seed > .66 ? 0xffefb3 : 0xffa44f;
        if (heat < 1) batch.rect(x, y, size, size, { color, alpha: 1 - heat, rotation });
        if (heat > 0) {
          batch.rect(x, y, size, size, { color: gold, alpha: heat * alpha * (.6 + .4 * power), rotation });
          if (seed > .94 && k > .26) {
            batch.ellipse(x, y, size * 4, size * 4, { color: 0xff902f, alpha: lift * alpha * .33 * power, falloff: 2 });
          }
        }
      }

      const focus = ease(.38, .77, t);
      const light = focus * (1 - ease(.86, 1, t));
      if (!light) return;
      const pulse = ease(.62, .765, t) * (1 - ease(.765, .88, t));
      const size = unit * (.012 + pulse * .009) * (1 - ease(.88, 1, t));
      const glow = light * power;
      batch.ellipse(cx, cy, size * 14, size * 14, { color: 0xff6027, alpha: glow * .58, falloff: 3 });
      batch.ellipse(cx, cy, size * 5, size * 5, { color: 0xffb23c, alpha: glow * .98, falloff: 2 });
      if (pulse > 0) {
        batch.ellipse(cx, cy, size * 13, size * .22, { color: 0xffdb83, alpha: pulse * glow, falloff: 2 });
        batch.ellipse(cx, cy, size * .17, size * 4, { color: 0xffffcf, alpha: pulse * glow, falloff: 2 });
      }
      batch.rect(cx, cy, size, size, { color: 0xfff8ce, alpha: light, rotation: (1 - focus) * 1.3 });
    },
  };
}
