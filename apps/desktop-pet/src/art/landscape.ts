import type { Place, Weather } from '../world/schema.ts';
import { random } from '../world/change.ts';
import { box, glow, light, mix, oval, rect, shade, type Brush } from './pixels.ts';

const lightByWeather = {
  clear: ['#61b9d2', '#f9edbf', '#fff9d4'],
  rain: ['#597996', '#adc2c3', '#d4dfdb'],
  night: ['#202048', '#656397', '#fff4c2'],
  sunset: ['#9b82b6', '#ffb980', '#fff1a2'],
  snow: ['#9ab5c8', '#ffeada', '#fffbe7'],
};
function pine(c: Brush, x: number, y: number, s: number, color: string, snow: boolean) {
  rect(c, x - 1, y - s, 3, s + 1, '#554044');
  for (let j = 0; j < 3; j++) {
    const h = Math.round(s * (0.52 - j * 0.08));
    for (let k = 0; k < h; k++) {
      const r = Math.round(k * 0.62),
        v = y - Math.round(s * (0.65 + j * 0.2)) + k;
      rect(c, x - r, v, 2 * r + 1, 1, shade(color, j === 0 ? 0.4 : 0.18));
      rect(c, x - r, v, r + 1, 1, snow && k % 4 < 2 ? '#e6eaf5' : light(color, j * 0.12));
    }
  }
}
function cloud(c: Brush, x: number, y: number, color: string) {
  rect(c, x - 11, y, 36, 2, color);
  rect(c, x - 5, y - 3, 26, 4, color);
  rect(c, x + 2, y - 6, 10, 3, color);
  rect(c, x - 15, y + 4, 11, 1, color);
}

export function view(c: Brush, place: Pick<Place, 'biome' | 'accent' | 'seed'>, weather: Weather, ms: number) {
  const { biome, seed, accent } = place;
  const rng = random(seed);
  const [sky, horizon, sun] = lightByWeather[weather];
  const water = biome === 'sea' || biome === 'lake',
    snowy = biome === 'snow' || weather === 'snow';
  const night = weather === 'night';
  const terrain = mix(biome === 'garden' ? '#98b560' : biome === 'sea' ? '#ebbd7c' : '#569177', accent, 0.12);
  const ground = snowy ? '#dce2ed' : mix(terrain, sky, night ? 0.6 : 0.1);
  for (let i = 0; i < 28; i++) rect(c, 0, i * 3, 256, 3, mix(sky, horizon, i / 28));
  const sx = 64 + Math.floor(rng() * 119);
  glow(c, sx, 36, 42, sun + 'a0');
  oval(c, sx, 36, 12, 12, sun);
  if (night) {
    oval(c, sx + 5, 33, 10, 10, mix(sky, horizon, 0.4));
    for (let j = 0; j < 60; j++) rect(c, rng() * 256, rng() * 58, 1, 1, sun);
  } else {
    for (let j = 0; j < 7; j++)
      cloud(c, ((rng() * 300 + ms * 0.001 * (1 + (j % 3))) % 300) - 24, 8 + rng() * 38, sun + '99');
    for (let j = 0; j < 3; j++) {
      const x = (((seed % 256) + j * 9 + ms * 0.006) % 280) - 14,
        y = 34 + 5 * Math.sin(j * 3 + ms * 0.001);
      rect(c, x, y, 2, 1, '#585066');
      rect(c, x - 2, y - 1, 2, 1, '#585066');
      rect(c, x + 2, y - 1, 2, 1, '#585066');
    }
  }
  // Paired distant ridges, followed by a distinct shoreline or meadow.
  for (let layer = 0; layer < 2; layer++) {
    const phase = rng() * 7;
    const mountain = biome === 'snow' || biome === 'mountain';
    const color = mix(ground, sky, layer ? 0.37 : 0.62);
    for (let x = 0; x < 256; x++) {
      const wave = Math.sin(x * 0.035 + phase) + 0.6 * Math.sin(x * 0.083 + phase) + 0.17 * Math.cos(x * 0.24);
      const y = Math.round((mountain ? 41 : 54) + layer * 13 + wave * (mountain ? 15 : 7));
      if (biome === 'sea' && x > 42 && x < 207) continue;
      rect(c, x, y, 1, 96 - y, color);
      if (mountain && y < 36) rect(c, x, y, 1, Math.round((37 - y) * 0.48), light(horizon));
    }
  }
  if (water) {
    const sea = mix('#358da6', sky, 0.43);
    rect(c, 0, 68, 256, 39, sea);
    for (let j = 0; j < 140; j++) {
      const x = rng() * 256,
        y = 68 + rng() * 39;
      rect(
        c,
        x + 3 * Math.sin(ms * 0.002 + j),
        y,
        1 + rng() * 10,
        1,
        Math.abs(x - sx) < 12 ? sun : mix(sea, horizon, rng() * 0.65)
      );
    }
    const boat = Math.round((seed % 157) + 36 + 3 * Math.cos(ms * 0.001));
    rect(c, boat, 72, 13, 2, '#60444c');
    for (let i = 0; i < 8; i++)
      rect(c, boat + 6 - Math.floor(i / 2), 63 + i, 1 + Math.floor(i / 2), 1, '#fff1d4');
  } else {
    rect(c, 0, 80, 256, 26, ground);
    for (let i = 0; i < 30; i++)
      pine(c, rng() * 256, 81 + rng() * 15, 9 + rng() * 23, mix(ground, sky, 0.28), snowy);
  }
  for (let x = 0; x < 256; x++) {
    const y = Math.round((water ? 99 : 89) + Math.sin(x * 0.048 + (seed % 16)) * 4);
    rect(c, x, y, 1, 160 - y, ground);
    if (water) rect(c, x, y - 2, 1, 2, light(ground, 0.68));
  }
  for (let j = 0; j < 480; j++) {
    const x = rng() * 256,
      y = 106 + rng() * 54;
    rect(c, x, y, 1 + rng() * 3, 1, j % 3 ? shade(ground, 0.13) : light(ground, 0.33));
    if (!water && j % 7 === 0) {
      rect(c, x, y - 3, 1, 3, shade(ground));
      rect(c, x - 1, y - 4, 3, 2, [light(accent), sun, '#ef917a'][j % 3]);
    }
  }
  for (let y = 93; y < 164; y++) {
    const reach = y - 93,
      x = 222 - reach * 1.72 + Math.sin(reach * 0.098) * 10;
    const w = Math.round(5 + reach * 0.44);
    rect(c, x - w, y, w * 2, 1, shade(ground, 0.22));
    rect(c, x - w + 2, y, w * 2 - 4, 1, mix(ground, '#efc08d', 0.57));
    rect(c, x + rng() * w - w / 2, y, 3, 1, light(ground, 0.27));
  }
  if (!water || biome === 'lake') {
    for (const x of [0, 12, 246, 256]) pine(c, x, 106, 38 + rng() * 42, shade(ground, 0.2), snowy);
    if (biome === 'garden')
      for (let n = 0; n < 9; n++) {
        const x = 6 + rng() * 155,
          y = 62 + rng() * 25;
        rect(c, x - 1, y, 3, 94 - y, '#664340');
        oval(c, x, y, 12, 10, mix(accent, '#fe93b7', 0.72));
        oval(c, x - 3, y - 5, 9, 5, '#ffccc7');
      }
  }
}

export function gate(c: Brush, accent: string, open: boolean) {
  box(c, 205, 58, 34, 40, '#926044');
  rect(c, 211, 64, 22, 34, '#44364a');
  if (!open) box(c, 214, 66, 16, 30, shade(accent));
  rect(c, 219, 73, 2, 10, '#ffdd94');
  rect(c, 215, 77, 10, 2, '#ffdd94');
  for (let i = 0; i < 15; i++) {
    rect(c, 199 + i, 60 - i, 46 - 2 * i, 1, i % 4 ? accent : shade(accent));
  }
  rect(c, 201, 61, 42, 2, '#533443');
  rect(c, 215, 96, 18, 2, '#ecbc82');
}

export function precipitation(c: Brush, weather: Weather, ms: number, seed: number) {
  const rng = random(seed);
  if (weather === 'rain' || weather === 'snow') {
    const snow = weather === 'snow';
    for (let i = 0; i < 92; i++) {
      const x = (rng() * 256 + ms * (snow ? 0.004 : 0.018)) % 256,
        y = (rng() * 160 + ms * (snow ? 0.018 : 0.13)) % 160;
      rect(c, x, y, 1, snow ? 2 : 5, snow ? '#fffef5' : '#d5f4ff84');
      if (!snow) rect(c, x + 1, y + 5, 1, 2, '#d5f4ff84');
    }
  } else
    for (let i = 0; i < 14; i++) {
      const x = rng() * 256 + 4 * Math.cos(ms * 0.001 + i),
        y = 75 + rng() * 75 + 4 * Math.sin(ms * 0.001 + i);
      glow(c, x, y, 4, '#ffdd8555');
      rect(c, x, y, 1, 1, '#fff4a0');
    }
}
