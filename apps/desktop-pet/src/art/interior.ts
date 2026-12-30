import { random } from '../world/change.ts';
import type { House, Item, Weather } from '../world/schema.ts';
import { sites } from '../world/space.ts';
import {
  box,
  glow,
  light,
  mix,
  oval,
  rect,
  shade,
  withClip,
  withCutout,
  withOffset,
  type Brush,
} from './pixels.ts';
import { precipitation, view } from './landscape.ts';

const palette = {
  cedar: ['#aa6048', '#e7a260', '#704048'],
  moss: ['#758558', '#c6a064', '#3d5650'],
  ocean: ['#729da0', '#dfb574', '#385b6a'],
  rose: ['#ce8d88', '#d99a72', '#894d5e'],
  midnight: ['#57567e', '#b07968', '#393356'],
};
export function interior(c: Brush, h: House, weather: Weather, ms: number, open: boolean) {
  const rng = random(h.seed),
    [wall, floor, trim] = palette[h.style];
  const accent = h.accent;
  const w = h.window === 'wide' ? 124 : h.window === 'arch' ? 84 : 110;
  const left = 104 - w / 2,
    top = 20,
    paneHeight = 58;
  const arch = h.window === 'arch' ? 28 : undefined;
  // Draw exterior sky and sun glow first so the cutout wall masks it outside the pane.
  withClip(c, left, top, w, paneHeight, () => {
    withOffset(c, -20, 5, () => {
      view(
        c,
        { seed: h.seed, accent, biome: h.style === 'ocean' ? 'sea' : h.style === 'rose' ? 'garden' : 'forest' },
        weather,
        ms
      );
      precipitation(c, weather, ms, h.seed);
    });
  });
  withCutout(c, left, top, w, paneHeight, () => {
    rect(c, 0, 0, 256, 160, wall);
    for (let j = 0; j < 9; j++) {
      const y = j * 11;
      if (h.wall !== 'plaster') rect(c, 0, y, 256, 1, shade(wall, 0.25));
      const len = h.wall === 'brick' ? 20 : 52;
      for (let x = (-(j % 2) * len) / 2; x < 256; x += len) {
        if (h.wall !== 'plaster') rect(c, x, y, 1, 11, shade(wall, 0.21));
        rect(c, x + 2, y + 2, len - 4, 1, light(wall, rng() * 0.24));
        rect(c, x + rng() * len, y + 6, 3, 1, shade(wall, 0.12));
      }
    }
    if (h.wallpaper) {
      for (let tx = 0; tx < 256; tx += 32)
        for (let ty = 0; ty < 90; ty += 32) {
          for (const [x, y, w, hgt, color] of h.wallpaper) {
            rect(c, x + tx, y + ty, Math.min(w, 32 - x), Math.min(hgt, 32 - y), color);
          }
        }
    }
    for (const x of [0, 14, 184, 244]) box(c, x, 6, 9, 90, trim);
    for (const y of [4, 88]) box(c, 0, y, 256, 8, trim);
    box(c, left - 5, top - 5, w + 10, paneHeight + 11, trim);
  });
  withClip(
    c,
    left,
    top,
    w,
    paneHeight,
    () => {
      rect(c, left, top + 20, w, 2, trim);
      for (const ratio of h.window === 'wide' ? [0.25, 0.5, 0.75] : [0.5])
        box(c, left + w * ratio - 1, top, h.window === 'pair' ? 6 : 2, paneHeight, trim);
      for (let j = 0; j < 31; j++) rect(c, left + 9 + j, top + 38 - j, 3, 1, '#fff5d84e');
    },
    arch
  );
  if (arch !== undefined) {
    for (let dy = 0; dy < arch; dy++) {
      const cy = arch - (dy + 0.5);
      const dx = Math.round(Math.sqrt(Math.max(0, arch * arch - cy * cy)));
      const inset = arch - dx;
      if (inset > 0) {
        rect(c, left, top + dy, inset, 1, trim);
        rect(c, left + w - inset, top + dy, inset, 1, trim);
      }
    }
  }
  box(c, left - 8, top + paneHeight, w + 16, 5, floor);
  for (let j = 0; j < 2; j++) {
    for (let y = 14; y < 76; y++) {
      const len = 10 + Math.round(Math.abs(y - 57) * 0.25);
      const x = j ? left + w - len + 6 : left - 6;
      rect(c, x, y, len, 1, accent);
      rect(c, x + 4, y, 3, 1, shade(accent));
      rect(c, x + len - 3, y, 2, 1, light(accent));
    }
    rect(c, j ? left + w - 5 : left - 6, 55, 12, 3, '#efb664');
  }
  // Front door and the raised threshold share the same approach point as travel.
  box(c, 198, 29, 43, 69, trim);
  rect(c, 202, 33, 35, 64, open ? '#ffeec3' : shade(wall));
  if (!open) {
    for (let j = 0; j < 5; j++) box(c, 203 + j * 7, 33, 6, 62, shade(floor, 0.27));
    box(c, 209, 40, 21, 22, trim);
    for (const x of [211, 221])
      for (const y of [42, 52]) rect(c, x, y, 8, 8, weather === 'night' ? '#8888ae' : '#ffe1a2');
    box(c, 229, 73, 4, 4, '#f9bd52');
  } else {
    box(c, 201, 32, 8, 64, shade(floor));
    glow(c, 220, 76, 46, '#ffdf8377');
  }
  for (let row = 0; row < 8; row++) {
    const y = 97 + row * 9;
    rect(c, 0, y, 256, 9, shade(floor, 0.24));
    for (let x = -(row % 2) * 23; x < 256; x += 46) {
      const plank = shade(floor, rng() * 0.15);
      rect(c, x, y, 45, 8, plank);
      rect(c, x, y, 45, 1, light(plank, 0.26));
      rect(c, x + 3 + rng() * 17, y + 3, 8, 1, shade(plank, 0.12));
      rect(c, x + 21 + rng() * 13, y + 6, 6, 1, shade(plank, 0.11));
    }
  }
  rect(c, 0, 96, 256, 6, '#55253835');
  const rug = mix(accent, trim, 0.33);
  for (let j = 0; j < 3; j++) oval(c, 116, 127, 72 - j * 4, 21 - j * 2, [rug, light(rug, 0.66), rug][j]);
  for (let j = 0; j < 19; j++) {
    const x = 54 + j * 7;
    rect(c, x, 126, 3, 1, light(rug));
    rect(c, x + 1, 125, 1, 3, light(rug));
  }
  for (let j = 0; j < 15; j++) {
    const x = 8 + j * 17,
      y = 8 + Math.round(4 * Math.sin(j * 0.8));
    rect(c, x, y, 1, 7, trim);
    rect(c, x - 1, y + 6, 3, 3, '#ffdf88');
    glow(c, x, y + 7, 12, '#ffce5daa');
  }
  glow(c, 97, 79, 92, weather === 'night' ? '#b0caff35' : '#ffdf914c');
  if (weather === 'night' || weather === 'rain') rect(c, 0, 0, 256, 160, '#3728593d');
}

export function furniture(c: Brush, i: Item) {
  const { x, y } = sites[i.slot];
  const rng = random(i.seed),
    wood = mix('#995737', i.color, 0.18),
    col = i.color;
  const h = 21 + Math.floor(rng() * 5),
    round = i.variant === 'round';
  withOffset(c, x, y, () => {
    oval(c, 0, 0, i.kind === 'bed' ? 19 : 14, 3, '#331e3544');
    function legs(w: number) {
      for (const x of [-w, w - 3]) box(c, x, -11, 3, 11, shade(wood));
    }
    switch (i.kind) {
      case 'chair':
      case 'bench': {
        const a = i.kind === 'chair' ? 13 : 18;
        legs(a);
        box(c, -a, -h, a * 2, h - 10, wood);
        box(c, -a + 2, -h + 2, a * 2 - 4, h - 12, col);
        if (round) oval(c, 0, -h + 2, a - 1, 5, col);
        if (i.variant === 'carved') for (let j = -7; j <= 7; j += 7) rect(c, j, -h + 4, 2, 4, light(col));
        box(c, -a - 1, -11, a * 2 + 2, 5, light(col));
        for (const x of [-a - 1, a - 2]) box(c, x, -15, 3, 8, wood);
        break;
      }
      case 'plant': {
        for (let j = 0; j < (i.active ? 17 : 10); j++) {
          const a = rng() * Math.PI,
            x = Math.round(11 * Math.cos(a)),
            y = -11 - Math.round((i.active ? 17 : 11) * Math.sin(a));
          rect(c, x, y, 1, -y - 7, '#548455');
          oval(c, x, y, 3, 4, ['#305d53', '#5c8a54', '#9bbc58'][j % 3]);
          rect(c, x - 1, y - 3, 1, 4, '#d3d66f');
          if (j % 3 === 0) {
            oval(c, x, y - 2, 2, 2, light(col));
            rect(c, x, y - 2, 1, 1, '#ffe16f');
          }
        }
        box(c, -6, -10, 12, 10, col);
        box(c, -8, -12, 16, 4, light(col));
        break;
      }
      case 'books':
        box(c, -15, -h - 9, 30, h + 9, wood);
        for (let y = -h - 6; y < -7; y += 12) {
          rect(c, -13, y, 26, 10, shade(wood, 0.63));
          for (let j = 0; j < 6; j++) {
            const height = Math.floor(5 + rng() * 6);
            rect(
              c,
              -12 + j * 4,
              y + 10 - height,
              3,
              height,
              [col, '#ede0a7', '#398482', '#bd5141'][Math.floor(rng() * 4)]
            );
            rect(c, -12 + j * 4, y + 6, 3, 1, '#f9d091');
          }
        }
        break;
      case 'lamp':
        box(c, -2, -h - 5, 4, h + 5, wood);
        box(c, -7, -3, 14, 3, wood);
        for (let j = 0; j < 12; j++) {
          const r = 6 + Math.floor(j * 0.5);
          rect(c, -r, -h - 10 + j, r * 2, 1, i.active ? light(col, 0.68) : col);
        }
        rect(c, -12, -h + 1, 24, 2, wood);
        if (i.active) glow(c, 0, -h + 2, 44, '#ffe488dd');
        break;
      case 'bed':
        legs(17);
        box(c, -18, -18, 5, 18, wood);
        box(c, -18, -9, 36, 7, wood);
        box(c, -15, -13, 12, 6, '#fff0c6');
        box(c, -5, -12, 23, 8, col);
        rect(c, -3, -11, 2, 7, light(col));
        break;
      case 'table':
        legs(12);
        box(c, -16, -14, 32, 6, wood);
        if (round) oval(c, 0, -14, 16, 4, light(wood));
        box(c, -4, -20, 8, 6, col);
        rect(c, -4, -20, 8, 1, '#ffeac7');
        rect(c, 4, -18, 2, 3, col);
        break;
      case 'pier':
        for (let j = 0; j < 6; j++) box(c, -14, -29 + j * 5, 28, 4, light(wood, rng() * 0.28));
        for (const x of [-15, 13]) for (const y of [-34, -10]) box(c, x, y, 4, 12, wood);
        break;
      case 'art':
        if (!i.motif) {
          box(c, -10, -4, 20, 4, wood);
          for (let j = 0; j < 16; j++) {
            const r = 1 + Math.floor(8 * Math.sin((Math.PI * j) / 16));
            rect(c, -r, j - 21, 2 * r, 1, mix(col, '#ffedbb', rng() * 0.5));
          }
        }
    }
    if (i.motif) {
      for (const [mx, my, mw, mh, color] of i.motif) {
        const x0 = Math.max(0, mx);
        const y0 = Math.max(0, my);
        const x1 = Math.min(32, mx + mw);
        const y1 = Math.min(32, my + mh);
        if (x1 > x0 && y1 > y0) rect(c, x0 - 16, y0 - 32, x1 - x0, y1 - y0, color);
      }
    }
  });
}
