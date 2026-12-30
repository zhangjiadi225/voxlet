import type { VoxletPixelGridRecipe } from '@voxlet/web';
import type { Character } from '../world/schema.ts';
import { light, rect, shade, type Brush } from './pixels.ts';

export const poses = [
  'idle',
  'walk',
  'sit',
  'read',
  'sleep',
  'happy',
  'talk',
  'think',
  'drink',
  'water',
] as const;
export type Pose = (typeof poses)[number];
const size = 40,
  framesPerPose = 8;
export function residentRecipe(p: Character): VoxletPixelGridRecipe {
  const fur = p.coat,
    accent = p.scarf ?? '#5e9a94';
  const palette: Record<string, string> = {
    k: '#312638',
    b: shade(fur),
    f: fur,
    h: light(fur),
    w: '#fff3d8',
    e: '#211d31',
    s: shade(accent),
    a: accent,
    l: light(accent),
    r: '#ea9b91',
    p: '#d9827d',
    d: '#7b4e46',
    t: '#67beba',
    y: '#f6c554',
  };

  const inks = new Map<string, string>();
  for (const [, , , , hex] of [...(p.sprite ?? []), ...(p.accessory ?? [])]) {
    if (inks.has(hex)) continue;
    // Rust pixel_grid decodes Unicode scalars. The extra palette stays below
    // the 256 indexed colors even with both layers present.
    if (inks.size >= 224) throw Error('自定义角色最多使用 224 种绘制颜色。');
    const key = String.fromCharCode(0x100 + inks.size);
    inks.set(hex, key);
    palette[key] = hex;
  }
  function frame(pose: Pose, tick: number) {
    const rows = Array.from({ length: size }, () => Array<string>(size).fill('.'));
    const paint = (x: number, y: number, width: number, height: number, ink: string) => {
      for (let r = y; r < y + height; r++) {
        if (rows[r]) rows[r].fill(ink, Math.max(0, x), Math.min(size, x + width));
      }
    };
    const run = (x: number, y: number, pixels: string) =>
      [...pixels].forEach((pixel, i) => {
        if (pixel !== '.') paint(x + i, y, 1, 1, pixel);
      });
    const seated = ['sit', 'read', 'sleep', 'drink'].includes(pose);
    const walking = pose === 'walk',
      jumping = pose === 'happy';
    const hop = jumping ? [0, 0, 2, 4, 4, 2, 0, 0][tick] : 0;
    const breath = walking ? tick % 2 : tick >= 4 ? 1 : 0;
    const feet = 37 - hop,
      head = feet - 22 + (seated ? 3 : 0) + breath;
    const sway = [0, 1, 2, 2, 1, 0, -1, -1][(tick + p.seed) % 8];
    const stamp = (runs: Character['sprite'], top: number, drift: number) => {
      for (const [x, y, w, h, hex] of runs ?? []) {
        paint(x + 4 + drift, y + top, Math.min(w, 32 - x), Math.min(h, 32 - y), inks.get(hex)!);
      }
    };
    const panda = p.species === 'panda',
      rabbit = p.species === 'rabbit';
    const round = panda || p.species === 'bear';
    if (p.sprite) {
      const drift = walking ? Math.sign(sway) : 0;
      stamp(p.sprite, feet - 31 - breath, drift);
      if (p.scarf) paint(12 + drift, feet - 11 - breath, 16, 2, 'a');
    } else {
      // Tail lifts from its root. The tip trails the weight shift by one beat.
      if (round || rabbit) {
        paint(6, feet - 7, 6, 5, 'w');
        paint(7, feet - 8, 4, 7, 'w');
      } else {
        const broad = p.species === 'fox' ? 4 : 2;
        for (let j = 0; j < 8 + p.tail; j++) {
          const x = 12 - Math.min(8, j),
            y = feet - 3 - Math.max(0, j - 4) + Math.round((j * sway) / 11);
          paint(x, y - broad, broad, broad + 1, j >= 5 + p.tail ? 'w' : 'b');
          paint(x, y - broad, broad - 1, broad - 1, j >= 5 + p.tail ? 'w' : 'f');
        }
      }
      paint(13, head + 10, 14, feet - head - 11, panda ? 'e' : 'b');
      paint(15, head + 11, 10, feet - head - 12, 'f');
      paint(18, head + 14, 6, feet - head - 15, 'w');
      for (let side = 0; side < 2; side++) {
        const offset = walking ? [0, 1, 2, 1, 0, -1, -2, -1][(tick + 4 * side) % 8] : 0;
        const x = (side === 0 ? 13 : 23) + offset;
        paint(x, feet - 3, 5, offset > 0 ? 2 : 4, panda ? 'e' : 'b');
        paint(x + 1, feet - (offset > 0 ? 2 : 0), 3, 1, 'w');
      }
      if (p.scarf) {
        paint(11, head + 11, 18, 4, 's');
        paint(11, head + 11, 18, 2, 'a');
        paint(12, head + 12, 4, 6, 'a');
        paint(12, head + 16, 4, 1, 'l');
      }
      for (const sign of [-1, 1]) {
        const x = 20 + sign * 8,
          lift = sign === -1 && tick === 5 ? 1 : 0;
        const length = (rabbit ? 9 : 5) + p.ears + lift;
        if (round) {
          paint(x - 3, head - length + 4, 7, 7, panda ? 'e' : 'b');
          paint(x - 2, head - length + 3, 5, 8, panda ? 'e' : 'f');
          paint(x - 1, head - length + 5, 3, 4, 'p');
        } else if (p.species === 'dog') {
          paint(x - 3 + sign * 2, head - 1, 6, 7 + p.ears, 'b');
          paint(x - 2 + sign * 3, head + 4, 4, 3 + p.ears, 'd');
        } else {
          for (let j = 0; j < length; j++) {
            const radius = Math.min(rabbit ? 2 : 4, 1 + Math.floor(j / 2));
            const mid = x + (rabbit ? -sign * 2 : sign * Math.floor((length - j) / 4));
            paint(mid - radius, head + 2 - length + j, radius * 2 + 1, 1, j === 0 ? 'b' : 'f');
            if (j > 1) paint(mid - radius + 1, head + 2 - length + j, radius * 2 - 1, 1, 'r');
          }
        }
      }
      const cheek = p.species === 'fox' ? 2 : 0;
      paint(13, head - 1, 14, 1, 'h');
      paint(11, head, 18, 11, 'f');
      paint(10, head + 2, 20, 7, 'f');
      paint(13, head + 10, 14, 2, 'b');
      paint(12, head, 13, 1, 'h');
      if (p.pattern === 'spots') {
        paint(11, head + 1, 6, 5, 'b');
        paint(12, head, 4, 7, 'b');
      } else if (p.pattern === 'stripe') {
        for (const x of [16, 19, 22]) paint(x, head, 2, x === 19 ? 4 : 2, 'b');
      }
      paint(10 - cheek, head + 7, 20 + 2 * cheek, 2, 'w');
      paint(12, head + 9, 16, 2, 'w');
      paint(15, head + 11, 10, 1, 'w');
      const blink = pose === 'sleep' || (tick === 7 && !walking) || (p.personality === 'shy' && tick === 6);
      for (const x of [14, 24]) {
        if (panda) paint(x - 1, head + 3, 5, 5, 'k');
        if (blink || jumping) {
          paint(x - 1, head + 6, 4, 1, 'e');
          if (jumping) paint(x, head + 5, 2, 1, 'e');
        } else {
          paint(x, head + 4, 2, 3, 'e');
          paint(x, head + 4, 1, 1, 'w');
        }
        paint(x + (x === 14 ? -2 : 2), head + 8, 2, 1, 'r');
      }
      run(18, head + 7, '.ee.');
      run(18, head + 9, pose === 'talk' && tick % 2 ? '.pp.' : 'd..d');
    }
    stamp(p.accessory, head - 12, 0);
    if (pose === 'read') {
      run(13, feet - 6, 'aaaaal..laaaaa');
      for (let i = 0; i < 4; i++) run(13, feet - 5 + i, 'awwwwwllwwwwwa');
      run(13, feet - 1, 'ssssssssssssss');
      if (tick === 5) paint(21, feet - 7, 3, 5, 'w');
    }
    if (pose === 'drink') {
      paint(18, feet - 7, 6, 4, 't');
      paint(18, feet - 7, 6, 1, 'w');
      paint(20, feet - 10 - breath, 1, 2, 'w');
    }
    if (pose === 'water') {
      paint(9, feet - 7, 7, 5, 't');
      paint(6, feet - 6, 4, 2, 't');
      paint(5, feet - 5 + (tick % 4), 1, 1, 't');
    }
    if (pose === 'think' || pose === 'sleep') {
      const y = head - 7 - (tick % 4);
      run(32, y, 'yyy');
      run(32, y + 1, '.y.');
      run(32, y + 2, pose === 'sleep' ? 'yyy' : '..y');
    }
    // Store the ink in the recipe too, so CPU and compiled playback share a silhouette.
    return rows.map((row, y) =>
      row
        .map((v, x) =>
          v === '.' && [row[x - 1], row[x + 1], rows[y - 1]?.[x], rows[y + 1]?.[x]].some((n) => n && n !== '.')
            ? 'k'
            : v
        )
        .join('')
    );
  }
  return {
    id: 'resident',
    padding: 0,
    palette,
    frames: poses.flatMap((pose) => Array.from({ length: framesPerPose }, (_, i) => frame(pose, i))),
    clips: poses.map((pose, i) => ({
      id: pose,
      start_frame: i * framesPerPose,
      end_frame_incl: (i + 1) * framesPerPose - 1,
      fps: pose === 'walk' || pose === 'happy' ? 10 : 4,
    })),
  };
}

export function drawResident(
  c: Brush,
  recipe: VoxletPixelGridRecipe,
  pose: Pose,
  ms: number,
  x: number,
  y: number,
  left = false,
  scale = 1
) {
  const clip = recipe.clips![poses.indexOf(pose)];
  const rows = recipe.frames[clip.start_frame + (Math.floor((ms * clip.fps!) / 1000) % framesPerPose)];
  const ox = Math.round(x);
  const oy = Math.round(y);
  for (let j = 0; j < rows.length; j++) {
    const row = rows[j];
    const py = oy + (j - 37) * scale;
    let i = 0;
    while (i < row.length) {
      const ink = row[i];
      if (ink === '.') {
        i++;
        continue;
      }
      let end = i + 1;
      while (end < row.length && row[end] === ink) end++;
      const px = left ? ox - (end - 20) * scale : ox + (i - 20) * scale;
      rect(c, px, py, (end - i) * scale, scale, recipe.palette[ink]);
      i = end;
    }
  }
}
