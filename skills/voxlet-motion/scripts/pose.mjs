// Rigid poses for blocking a single instant. XYZ vectors, XYZW quaternions, degrees.
export const I = Object.freeze([0, 0, 0, 1]);
export const id = Object.freeze({ p: Object.freeze([0, 0, 0]), q: I });

export const add = (a, b) => a.map((x, i) => x + b[i]);
export const sub = (a, b) => a.map((x, i) => x - b[i]);
export const mul = (v, k) => v.map(x => x * k);
export const dot = (a, b) => a.reduce((sum, x, i) => sum + x * b[i], 0);
export const cross = ([x, y, z], [a, b, c]) => [y*c - z*b, z*a - x*c, x*b - y*a];
export const norm = v => Math.hypot(...v);
export const distance = (a, b) => norm(sub(a, b));

function vector(v, n = 3) {
  if (!Array.isArray(v) || v.length !== n || !v.every(Number.isFinite))
    throw Error('Expected ' + n + ' finite components');
  return v;
}

export function unit(v) {
  const length = norm(v);
  if (!Number.isFinite(length) || length === 0) throw Error('Invalid direction or rotation');
  return mul(v, 1 / length);
}

export function axis(v, degrees) {
  if (!Number.isFinite(degrees)) throw Error('Expected a finite angle in degrees');
  const half = degrees * (Math.PI / 360);
  return [...mul(unit(vector(v)), Math.sin(half)), Math.cos(half)];
}

export function inv(q) {
  const [x, y, z, w] = vector(q, 4);
  return unit([-x, -y, -z, w]);
}

export function product(parent, child) {
  const [x, y, z, w] = vector(parent, 4);
  const [a, b, c, d] = vector(child, 4);
  return unit([w*a + x*d + y*c - z*b, w*b - x*c + y*d + z*a,
    w*c + x*b - y*a + z*d, w*d - x*a - y*b - z*c]);
}

export function rot(q, v) {
  const [x, y, z, w] = unit(vector(q, 4));
  const u = [x, y, z], t = mul(cross(u, vector(v)), 2);
  return add(add(v, mul(t, w)), cross(u, t));
}

export const point = (pose, v) => add(vector(pose.p), rot(pose.q, v));
export const local = (pose, v) => rot(inv(pose.q), sub(vector(v), vector(pose.p)));
export const compose = (parent, child) => ({ p: point(parent, child.p), q: product(parent.q, child.q) });

export function chain(doc, part) {
  const path = new Set();
  do {
    if (!Object.hasOwn(doc.parts, part) || path.has(part)) throw Error('Unknown or cyclic part: ' + part);
    path.add(part);
    part = doc.parts[part].parent;
  } while (part != null);
  return [...path].reverse();
}

// Supply one exact local key per moving joint. Omitted joints use their rest
// offsets. The default base gives model coordinates, even for a placed actor.
export function world(doc, rep, part, keys = {}, base = id) {
  const nodes = doc.representations[rep]?.nodes;
  if (!nodes) throw Error('Expected a surface representation: ' + rep);
  if (base.scale != null && base.scale !== 1) throw Error('Expected a unit-scale base');
  return chain(doc, part).reduce((pose, name) => {
    const node = nodes[name], k = keys[name] ?? {};
    if (!node) throw Error('Missing node: ' + name);
    if (k.keys || Array.isArray(k) || typeof k !== 'object' || (k.deg != null && k.rotation_quat != null))
      throw Error('Supply one local key for ' + name);
    if (k.scale != null && vector(k.scale).some(s => s !== 1)) throw Error('Nonrigid scale: ' + name);
    const limits = doc.parts[name].limits_deg;
    if (k.deg != null && limits && (k.deg < limits[0] || k.deg > limits[1]))
      throw Error('Angle out of range: ' + name);
    const p = add(vector(node.offset ?? id.p), vector(k.translation ?? id.p));
    const q = k.deg == null ? k.rotation_quat ?? I : axis(node.axis, k.deg);
    return compose(pose, { p, q });
  }, base);
}

export function anchor(doc, rep, part, name, keys = {}, base = id) {
  const pose = world(doc, rep, part, keys, base);
  const anchors = doc.representations[rep].nodes[part].anchors;
  if (!anchors || !Object.hasOwn(anchors, name)) throw Error('Missing anchor: ' + part + '/' + name);
  return point(pose, anchors[name]);
}
