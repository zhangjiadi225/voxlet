// Generate a v2 source from named oriented samples. No faces, volume or
// parametric primitive survives into the file. Redirect stdout to source.json.
const { PI, sin, cos, exp, hypot, round } = Math;
const gold = { rgb: [219, 158, 74], metallic: 0.66, roughness: 0.31 };
const ink = { rgb: [15, 64, 79], roughness: 0.24 };
const glaze = { rgb: [30, 137, 139], roughness: 0.26 };
const clay = { rgb: [240, 217, 178], roughness: 0.4 };
const patch = material => ({ material, shape: { kind: 'points', points: {} } });
const walls = patch(clay), lip = patch(gold), handle = patch(ink), base = patch(clay);

function add(target, name, pos, normal, radius, material) {
  const length = hypot(...normal);
  const fixed = x => round(x * 100000) / 100000;
  target.shape.points[name] = {
    pos: pos.map(fixed), normal: normal.map(x => fixed(x / length)), radius,
    material: material === target.material ? undefined : material,
  };
}

function wall(angle, t, inset) {
  const pour = exp(-18 * (1 + cos(angle)));
  const flute = 0.42 * cos(20 * angle) * sin(PI * t) ** 2;
  const r = 12 + 1.8 * t + 3.5 * sin(PI * t) + 6.7 * pour * t ** 8 + flute - inset;
  return [r * cos(angle), r * sin(angle), 34 * t + 2.1 * pour * t ** 6];
}

function normalAt(a, t, inset) {
  const sub = (p, q) => p.map((v, k) => v - q[k]);
  const [x,y,z] = sub(wall(a + 0.001, t, inset), wall(a - 0.001, t, inset));
  const [u,v,w] = sub(wall(a, t + 0.001, inset), wall(a, t - 0.001, inset));
  const s = inset ? -1 : 1;
  return [(y*w-z*v)*s, (z*u-x*w)*s, (x*v-y*u)*s];
}

const sides = 200, rows = 80;
for (let i = 0; i < sides; ++i) {
  const angle = 2 * PI * i / sides;
  for (let j = 0; j <= rows; ++j) {
    const t = j / rows;
    const border = 55 + round(2.5 * cos(angle * 10));
    const material = j === 5 || j === border ? gold :
      j < 5 || j > 76 ? ink : j < border ? glaze : clay;
    const radius = 0.49 + 0.25 * t ** 7 * exp(-9 * (1 + cos(angle)));
    add(walls, 'outer.' + i + '.' + j, wall(angle, t, 0), normalAt(angle, t, 0), radius, material);
    if (j >= 4) add(walls, 'inner.' + i + '.' + j, wall(angle, t, 1.4), normalAt(angle, t, 1.4), radius, clay);
  }
  for (let j = 0; j <= 4; ++j) {
    add(lip, i + '.' + j, wall(angle, 1, 1.4 * j / 4), [0,0,1], 0.48, gold);
  }
}

for (const [face, height, sign] of [['floor', 1.7, 1], ['bottom', 0, -1]]) {
  for (let x = -30; x <= 30; ++x) {
    for (let y = -30; y <= 30; ++y) {
      if (hypot(x,y) * 0.4 <= (height ? 11.25 : 12))
        add(base, face + '.' + x + '.' + y, [x * 0.4,y * 0.4,height], [0,0,sign], 0.38, clay);
    }
  }
}

for (let i = 0; i <= 104; ++i) {
  const a = PI * (i / 104 - 0.5);
  for (let j = 0; j < 30; ++j) {
    const b = 2 * PI * j / 30;
    const n = [cos(a)*cos(b), sin(b), sin(a)*cos(b)];
    const radius = 1.75 + 0.62 * sin(a) ** 10;
    const center = [13.1 + 14 * cos(a), 0, 19 + 11.5 * sin(a)];
    add(handle, i + '.' + j, center.map((v,k) => v + n[k]*radius), n, 0.42,
      (i >= 10 && i <= 12) || (i >= 94 && i <= 96) ? gold : ink);
  }
}

const source = {
  schema_version: 2, entity_id: 'fluted-jug', display_name: 'Fluted jug', license: 'MIT',
  tags: ['hollow', 'ceramic'],
  parts: {
    cup: { role: 'vessel' },
    grip: { role: 'handle', parent: 'cup' },
  },
  representations: {
    solid: { kind: 'surface', spacing: 0.44, nodes: {
      cup: { anchors: { pour: wall(PI, 1, 0), foot: [0,0,0] }, patches: { walls, lip, base } },
      grip: { anchors: { center: [27.1,0,19] }, patches: { loop: handle } },
    } },
  },
};
process.stdout.write(JSON.stringify(source) + '\n');
