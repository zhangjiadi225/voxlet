// Coordinates in the drawing's units. +Y is up, +Z faces the viewer.
// Bind contacts (overlap in drawing pixels, 560 px/metre):
// hips inside both trouser tops (45), ankle in boot (64), knee in cuff (48).
// jacket overlaps belt (35), scarf and shoulders (45), neck goes into chin (22).
// sleeves overlap at elbow (32), hand into cuff (18), handle through fist (22).
// crown into bangs, fin ears, horns and braids (12), tail root in coat (35).
// wing shoulders into upper back (20), spars share the membrane vertices.
export const rad = Math.PI / 180;
export const tau = Math.PI * 2;
export const add = (a, b) => a.map((n, i) => n + b[i]);
export const sub = (a, b) => a.map((n, i) => n - b[i]);
export const mul = (a, s) => a.map((n) => n * s);
export const dot = (a, b) => a.reduce((s, x, i) => s + x * b[i], 0);
export const unit = (a) => mul(a, 1 / (Math.hypot(...a) || 1));
export const cross = ([x, y, z], [a, b, c]) => [y * c - z * b, z * a - x * c, x * b - y * a];
export const mix = (a, b, t) => a + (b - a) * t;
export const lerp = (a, b, t) => a.map((x, i) => mix(x, b[i], t));
export const clamp = (t, a = 0, b = 1) => Math.max(a, Math.min(b, t));
export function smooth(t, a = 0, b = 1) {
  const x = clamp((t - a) / (b - a));
  return x * x * (3 - 2 * x);
}
export function sample(rows, t) {
  let i = 1;
  while (i < rows.length - 1 && rows[i][0] < t) i++;
  const a = rows[i - 1],
    b = rows[i];
  return lerp(a, b, clamp((t - a[0]) / (b[0] - a[0])));
}
export function qmul([x, y, z, w], [a, b, c, d]) {
  return [
    w * a + x * d + y * c - z * b,
    w * b - x * c + y * d + z * a,
    w * c + x * b - y * a + z * d,
    w * d - x * a - y * b - z * c,
  ];
}
export const inverse = ([x, y, z, w]) => [-x, -y, -z, w];
export function turn(pitch = 0, yaw = 0, roll = 0) {
  const q = (i, t) => {
    const v = [0, 0, 0, Math.cos((t * rad) / 2)];
    v[i] = Math.sin((t * rad) / 2);
    return v;
  };
  return qmul(q(1, yaw), qmul(q(0, pitch), q(2, roll)));
}
export const rotate = (q, p) => qmul(qmul(q, [...p, 0]), inverse(q)).slice(0, 3);
export const sides = [-1, 1];
export const side = (s) => (s < 0 ? 'R' : 'L');
export const bones = new Map();
export const skins = new Map();
export const groups = [];
export function joint(name, parent, pivot) {
  if (bones.has(name) || (parent && !bones.has(parent))) throw Error(name);
  bones.set(name, {
    id: bones.size,
    name,
    parent,
    pivot,
    offset: parent ? sub(pivot, bones.get(parent).pivot) : pivot,
  });
}
export function family(prefix, parent, centers) {
  centers.forEach((p, i) => joint(prefix + i, i ? prefix + (i - 1) : parent, p));
  return (u) => {
    const t = clamp(u, 0, centers.length - 1),
      a = Math.floor(t);
    return a === centers.length - 1 ? prefix + a : { [prefix + a]: 1 - t + a, [prefix + (a + 1)]: t - a };
  };
}
function vertex(bucket, [p, uv, weights]) {
  const slots = typeof weights === 'string' ? [[weights, 1]] : Object.entries(weights);
  const joints = [0, 0, 0, 0],
    influence = [0, 0, 0, 0];
  for (const [i, [bone, w]] of slots.entries()) {
    joints[i] = bones.get(bone).id;
    influence[i] = w;
  }
  const n = bucket.p.length / 3;
  bucket.p.push(...p);
  bucket.uv.push(...uv);
  bucket.j.push(...joints);
  bucket.w.push(...influence);
  return n;
}
// Rows ordered along a surface, columns across. Normals from the final wound triangles.
export function grid(mat, cols, rows, at, reverse = false) {
  if (!skins.has(mat)) skins.set(mat, { p: [], uv: [], j: [], w: [], faces: [] });
  const bucket = skins.get(mat),
    stride = cols + 1;
  const start = bucket.p.length / 3;
  for (let r = 0; r <= rows; r++)
    for (let c = 0; c <= cols; c++) {
      const a = vertex(bucket, at(c / cols, r / rows, c, r));
      if (c && r) {
        const b = a - 1,
          d = a - stride,
          e = d - 1;
        bucket.faces.push(...(reverse ? [e, b, d, b, a, d] : [e, d, b, b, d, a]));
      }
    }
  groups.push([mat, start, bucket.p.length / 3]);
}
export function normals({ p, faces }) {
  const out = new Float32Array(p.length);
  const v = (i) => p.slice(i * 3, i * 3 + 3);
  for (let i = 0; i < faces.length; i += 3) {
    const ids = faces.slice(i, i + 3),
      [a, b, c] = ids.map(v),
      n = cross(sub(b, a), sub(c, a));
    for (const id of ids) for (let k = 0; k < 3; k++) out[id * 3 + k] += n[k];
  }
  for (let i = 0; i < out.length; i += 3) {
    const n = unit(out.slice(i, i + 3));
    out.set(Math.hypot(...n) > 0.1 ? n : [0, 1, 0], i);
  }
  return out;
}
// Loft from measured horizontal sections top to bottom. The front and back
// share a seam, but use distinct UV charts. Sections can shift off axis.
export function loft(
  mat,
  bone,
  rows,
  uv,
  { x = 0, depth = 0, round = 1, segments = 20, transform = (p) => p, detail = () => 0 } = {}
) {
  for (const f of [1, -1])
    grid(
      mat,
      segments,
      rows.length - 1,
      (u, v, c, r) => {
        const row = rows[r],
          [y, rx, rz, cx = x, cz = depth] = row;
        const t = (u - 0.5) * Math.PI,
          k = Math.sin(t),
          l = Math.cos(t);
        const h = Math.sign(k) * Math.abs(k) ** round,
          z = f * Math.pow(Math.abs(l), round);
        const p = transform([cx + h * rx, y, cz + z * (rz + detail(h, f, row))], h, f, row);
        return [p, uv(h, f, row, u, z), typeof bone === 'function' ? bone(row) : bone];
      },
      f === 1
    );
}
// Parallel-transported frames keep a swept texture's seam on the hidden side.
export function cord(mat, path, weight, uv = () => [0, 0], axis = [1, 0, 0], segments = 12) {
  let last = axis;
  const frames = path.map((p, i) => {
    const tangent = unit(sub(path[Math.min(path.length - 1, i + 1)].slice(0, 3), path[Math.max(0, i - 1)]));
    if (Math.abs(dot(tangent, last)) > 0.99) last = Math.abs(tangent[2]) < 0.95 ? [0, 0, 1] : [0, 1, 0];
    const b = unit(cross(tangent, last)),
      a = unit(cross(b, tangent));
    last = a;
    return [a, b];
  });
  grid(mat, segments, path.length - 1, (u, v, c, r) => {
    const [x, y, z, radius, thick = radius] = path[r],
      theta = tau * u;
    const [a, b] = frames[r],
      i = Math.cos(theta),
      j = Math.sin(theta);
    return [
      add([x, y, z], add(mul(a, radius * i), mul(b, thick * j))),
      uv(i, j, r, v, u),
      typeof weight === 'function' ? weight(r, v) : weight,
    ];
  });
}
export const paint = (u, v) => () => [u, v];
export const line = (mat, bone, points, r, uv) =>
  cord(
    mat,
    points.map((p) => [...p.slice(0, 3), p[3] ?? r]),
    bone,
    uv,
    undefined,
    8
  );
