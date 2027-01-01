// Measurements on named points in one registered rest frame. Use the
// closest center in each direction. The sum of radii is only a proximity
// screen, never an oriented-disc intersection or a visibility test.
const diff = (a, b) => a.map((v, i) => v - b[i]);
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const norm = a => Math.hypot(...a);

// Restrict the search to a slab containing every possible contact. All points
// closer than a qualifying center must also be in that slab. Keep input order
// on distance ties, including seams between coincident materials.
export function nearby(points) {
  const byHeight = Object.values(points).map((point, order) => ({ point, order, z: point.pos[2] }));
  byHeight.sort((a, b) => a.z - b.z);
  const radius = byHeight.reduce((r, v) => Math.max(r, v.point.radius), 0);
  return (p, tolerance = 0) => {
    const [x, y, z] = p.pos;
    const limit = p.radius + radius + tolerance + 1e-8;
    let lo = 0, hi = byHeight.length;
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      if (byHeight[mid].z < z - limit) lo = mid + 1;
      else hi = mid;
    }
    let best = Infinity, hit;
    for (let i = lo; i < byHeight.length && byHeight[i].z <= z + limit; ++i) {
      const v = byHeight[i], q = v.point.pos;
      const d = (q[0] - x) ** 2 + (q[1] - y) ** 2 + (q[2] - z) ** 2;
      if (d < best || (d === best && v.order < hit.order)) { best = d; hit = v; }
    }
    if (hit && Math.sqrt(best) <= p.radius + hit.point.radius + tolerance) return hit.point;
  };
}

function contacts(from, closest) {
  const pairs = [];
  for (const p of Object.values(from)) {
    const q = closest(p);
    if (q) pairs.push([p, q]);
  }
  return pairs;
}

// Preserve each direction separately. Some original discs have no nearby
// counterpart, and reversing a pair is not generally a nearest-neighbor match.
export function interfaces(parts) {
  const out = [];
  const targets = Object.entries(parts).map(([part, data]) => [part, nearby(data.points)]);
  for (const [a, x] of Object.entries(parts)) {
    for (const [b, closest] of targets) {
      if (a === b) continue;
      const edges = contacts(x.points, closest);
      if (edges.length) out.push({ a, b, edges });
    }
  }
  return out;
}

export function stats(values) {
  const n = values.length;
  if (!n || !values.every(Number.isFinite)) throw Error('Missing or invalid measurement');
  values.sort((x, y) => x - y);
  return { n, p95: values[Math.ceil(n * 0.95) - 1], max: values.at(-1) };
}

function spacing(a, b) {
  const d = diff(b.pos, a.pos);
  const r = a.radius + b.radius;
  return [norm(d) / r, dot(d, a.normal) / r];
}

export function audit(pairs, from, to) {
  const closest = nearby(to), shift = [], step = [], spacingError = [];
  let opened = 0;
  for (const [p, q] of pairs) {
    const a = from[p.id], b = to[q.id];
    if (!closest(a, 1e-5)) ++opened;
    // Track original IDs as well. A new close neighbor can hide sliding.
    shift.push(norm(diff(diff(a.pos, b.pos), diff(p.pos, q.pos))));
    const [dg, ds] = diff(spacing(a, b), spacing(p, q));
    spacingError.push(Math.abs(dg));
    step.push(Math.abs(ds));
  }
  return { opened, drift: stats(shift), spacing: stats(spacingError), normalStep: stats(step) };
}

export function rigidBand(pairs) {
  const dz = pairs.map(([p, q]) => q.pos[2] - p.pos[2]);
  const rise = dz.reduce((a, b) => a + b, 0) / dz.length;
  return {
    rise, residual: stats(pairs.map(([p, q]) => norm(diff(diff(q.pos, p.pos), [0, 0, rise])))),
    changedDiscs: pairs.filter(([p, q]) => p.radius !== q.radius || norm(diff(p.normal, q.normal)) > 0).length,
  };
}
