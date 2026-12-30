// Assemble the original layered art into one editable, engine-native drawing.
// The only atlas-specific information is the crop, rest pivot and alignment.
// Run with Node's --experimental-strip-types. See ../README.md.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync, copyFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { original } from '../../originals.mjs';
import { rig as r, rad, sides, sideName } from '../../../src/art/visitor/rig.ts';

const [work, output] = process.argv.slice(2).map((p) => resolve(p));
if (!output) throw Error('Expected <scratch-directory> <output.vxc>');
mkdirSync(work, { recursive: true });
const run = (bin, args, input) => execFileSync(bin, args, { input, maxBuffer: 64 * 1024 * 1024 });
const ffmpeg = (args, input) => run('ffmpeg', ['-loglevel', 'error', '-nostdin', ...args], input);
function load(file) {
  const data = ffmpeg(['-i', original('artwork/lamplighter/rig', file), '-pix_fmt', 'rgba', '-f', 'rawvideo', '-']);
  if (data.length !== 1254 ** 2 * 4) throw Error('Unexpected atlas dimensions');
  return data;
}
const clothes = load('parts.png'),
  face = load('portrait.png');
const parts = {},
  layers = [],
  tiles = {};
const cut = (source, rect, anchor, scale, angle = 0, sign = 1) => ({
  source,
  rect,
  anchor,
  scale,
  angle,
  sign,
});

// Place each joint cap at the exact pivot. Average covered samples in
// premultiplied space to preserve the fine dark contour on transparent edges.
function tile({ source, rect: [x, y, right, bottom], anchor: [ax, ay], scale, angle, sign }, [px, py]) {
  const c = Math.cos(angle * rad),
    s = Math.sin(angle * rad);
  const xs = [],
    ys = [];
  for (const u of [x - ax, right - ax])
    for (const v of [y - ay, bottom - ay]) {
      xs.push(px + scale * (c * u * sign - s * v));
      ys.push(py + scale * (s * u * sign + c * v));
    }
  const left = Math.max(0, Math.floor(Math.min(...xs))),
    top = Math.max(0, Math.floor(Math.min(...ys)));
  const w = Math.min(r.size, Math.ceil(Math.max(...xs))) - left,
    h = Math.min(r.size, Math.ceil(Math.max(...ys))) - top;
  const rgba = Buffer.alloc(w * h * 4);
  const n = Math.ceil(1 / scale);
  for (let j = 0; j < h; j++)
    for (let i = 0; i < w; i++) {
      let red = 0,
        green = 0,
        blue = 0,
        alpha = 0;
      for (let b = 0; b < n; b++)
        for (let a = 0; a < n; a++) {
          const dx = (left + i + (a + 0.5) / n - px) / scale,
            dy = (top + j + (b + 0.5) / n - py) / scale;
          const u = Math.floor(ax + (dx * c + dy * s) * sign),
            v = Math.floor(ay + dy * c - dx * s);
          if (u < x || u >= right || v < y || v >= bottom) continue;
          // Exclude isolated registration specks and the other drawing's edges.
          if (
            source === face &&
            ((v < 273 && u > 631 && u < 712) ||
              (v > 558 && v < 648 && u < 207) ||
              (v > 619 && v < 648 && u > 367 && u < 466))
          )
            continue;
          if (source === face && ay === 728 && v < 662 && u < 930) continue;
          const k = (v * 1254 + u) * 4,
            A = source[k + 3];
          alpha += A;
          red += source[k] * A;
          green += source[k + 1] * A;
          blue += source[k + 2] * A;
        }
      if (alpha < 10 * n * n) continue;
      const k = (j * w + i) * 4;
      rgba[k] = Math.round(red / alpha);
      rgba[k + 1] = Math.round(green / alpha);
      rgba[k + 2] = Math.round(blue / alpha);
      rgba[k + 3] = Math.round(alpha / n / n);
    }
  const png = ffmpeg(
    [
      '-f',
      'rawvideo',
      '-pix_fmt',
      'rgba',
      '-s',
      w + 'x' + h,
      '-i',
      '-',
      '-c:v',
      'png',
      '-f',
      'image2pipe',
      '-',
    ],
    rgba
  );
  return { png: png.toString('base64'), origin: [left, top] };
}
function add(part, parent, pivot, cuts, hidden = false) {
  parts[part] = { role: part, parent };
  const frames = cuts.map((source, i) => {
    const key = part + '_' + i;
    tiles[key] = tile(source, pivot);
    return key;
  });
  layers.push({
    part,
    pivot,
    frames,
    sampling: 'linear',
    keys: hidden ? { idle: [{ hidden: true }, { hidden: true }] } : undefined,
  });
}

let x = r.x - 40,
  y = r.hip - 5;
for (const [i, angle] of r.tail.entries()) {
  const start = 1169 - i * 96,
    end = i === r.tail.length - 1 ? 6 : start - 123;
  add(
    'tail' + i,
    i ? 'tail' + (i - 1) : 'body',
    [Math.round(x), Math.round(y)],
    [cut(face, [end, 643, i ? start + 14 : 1240, 792], [start, 728], 0.36, angle)]
  );
  x -= 96 * 0.36 * Math.cos(angle * rad);
  y -= 96 * 0.36 * Math.sin(angle * rad);
}
add('hair', 'head', [371, 230], [cut(face, [712, 0, 1160, 643], [1054, 141], 0.66, -14)]);
for (const side of sides) {
  const id = sideName(side),
    hip = r.x + side * r.socket;
  add(
    id + 'Thigh',
    'body',
    [hip, r.hip],
    [cut(clothes, [80, 447, 369, 829], [235, 555], 0.47, 5.9 * side, -side)]
  );
  add(
    id + 'Shin',
    id + 'Thigh',
    [hip, r.hip + r.thigh],
    [cut(clothes, [478, 450, 733, 833], [611, 550], 0.405, 6.3 * side, -side)]
  );
  add(
    id + 'Boot',
    id + 'Shin',
    [hip, r.hip + r.thigh + r.shin],
    [cut(clothes, [870, 477, 1190, 809], [992, 575], 0.29, 0, side)]
  );
}
add('body', undefined, [r.x, r.hip], [cut(clothes, [76, 0, 398, 422], [235, 357], 0.593)]);
for (const side of sides) {
  const id = sideName(side),
    shoulder = r.x + side * r.shoulder;
  add(
    id + 'Arm',
    'body',
    [shoulder, r.shoulderY],
    [cut(clothes, [505, 32, 745, 412], [654, 121], 0.41, -9 * side, -side)]
  );
}
add('head', 'body', [r.x, r.headY], [cut(face, [105, 0, 705, 647], [409, 416], 0.74)]);
for (const side of sides) {
  const id = sideName(side),
    shoulder = r.x + side * r.shoulder;
  add(
    id + 'Sleeve',
    id + 'Arm',
    [shoulder + 35 * side, r.shoulderY + 75],
    [cut(clothes, [912, 45, 1142, 409], [1050, 156], 0.39, 6 * side, -side)]
  );
}

// The eyes and mouth have their own drawing keys. Use skin from the same
// painted face to cover the open expression, retaining cheeks and fringe.
function lids(closed, amount = 1) {
  const data = Buffer.from(face);
  for (const [l, t, w, h] of [
    [253, 391, 128, 89],
    [449, 391, 120, 89],
    [369, 510, 91, 53],
  ]) {
    const mouth = t > 500;
    for (let v = 0; v < h; v++)
      for (let u = 0; u < w; u++) {
        const k = ((t + v) * 1254 + l + u) * 4,
          sx = mouth ? l + u : Math.max(284, Math.min(538, l + u));
        // Sample the skin before the turquoise scales on the cheek.
        const sy = mouth ? 507 : 482;
        const sample = (sy * 1254 + (mouth ? sx : l < 300 ? 335 : 481)) * 4;
        const q = (u / w - 0.5) * 2,
          f = v / h;
        const edge = Math.min(
          f,
          1 - f,
          (1 - Math.abs(q)) * 0.5,
          mouth ? 1 : f + 0.38 - q * q * 0.55,
          mouth ? 1 : 1.23 - f - q * q * 0.32
        );
        if (edge < 0) continue;
        const mix = Math.min(1, edge * 14);
        const line = mouth
          ? 0.37 - 0.19 * q * q
          : (0.61 + (closed ? -0.13 : 0.14) * q * q) * amount + (0.147 + 0.54 * q * q) * (1 - amount);
        if (
          !mouth &&
          amount < 1 &&
          f > line + 0.041 &&
          f < 1 - (0.16 - 0.1 * q * q) * amount &&
          Math.abs(q) < 0.72
        )
          continue;
        const ink = mouth
          ? Math.abs(f - line) < 0.036 && Math.abs(q) < 0.51
          : (Math.abs(f - line) < 0.046 && Math.abs(q) < 0.71) ||
            (Math.abs(q) > 0.62 &&
              Math.abs(q) < 0.79 &&
              Math.abs(f - line + 0.39 * (Math.abs(q) - 0.62)) < 0.028);
        for (let ch = 0; ch < 3; ch++) {
          const tone = ink ? [80, 38, 23][ch] : data[sample + ch] - (mouth ? 0 : 11 * (1 - f));
          data[k + ch] = Math.round(data[k + ch] * (1 - mix) + tone * mix);
        }
      }
  }
  return data;
}
const asleep = lids(true),
  happy = lids(false);
function feature(name, rect, anchor) {
  const pivot = [r.x + (anchor[0] - 409) * 0.74, r.headY + (anchor[1] - 416) * 0.74];
  const keys =
    name === 'eyes'
      ? [face, asleep, happy, lids(true, 0.33), lids(true, 0.62), lids(true, 0.87)]
      : [face, asleep];
  add(
    name,
    'head',
    pivot,
    keys.map((source) => cut(source, rect, anchor, 0.74))
  );
}
feature('eyes', [252, 388, 570, 482], [409, 446]);
feature('mouth', [365, 507, 466, 566], [414, 535]);
add('book', 'body', [r.x, 630], [cut(face, [60, 870, 507, 1218], [282, 1030], 0.47)], true);
add('lamp', 'rSleeve', [r.x + 122, 698], [cut(face, [912, 793, 1185, 1254], [1047, 822], 0.36)], true);
for (const side of sides) {
  const id = sideName(side);
  add(
    id + 'Hand',
    id + 'Sleeve',
    [r.x + side * 115, 691],
    [
      cut(clothes, [92, 862, 312, 1215], [216, 935], 0.235, 10 * side, -side),
      cut(clothes, [497, 851, 719, 1214], [613, 910], 0.235, 0, -side),
      cut(clothes, [911, 856, 1155, 1171], [1030, 935], 0.235, 0, -side),
    ]
  );
}
const doc = {
  schema_version: 5,
  entity_id: 'lamplighter',
  license: 'MIT',
  parts,
  actions: { idle: { beats_ms: [0, 1000], looped: true } },
  representations: {
    rig: { kind: 'pixels', canvas: [r.size, r.size], world_height: 24, live: { tiles, layers } },
  },
};
const src = join(work, 'lamplighter.entity.json');
writeFileSync(src, JSON.stringify(doc));
run('voxlet', ['entity', 'build', src, '--out', work]);
const {
  representations: {
    rig: { vxc_path },
  },
} = JSON.parse(readFileSync(join(work, 'entity-build.json'), 'utf8'));
copyFileSync(join(work, vxc_path), output);
console.log(vxc_path, layers.length + ' layers');
