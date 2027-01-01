// Input: the original data.islands (edge-welded rest triangles), Z up.
// All measurements keep source IDs. No mesh, material or bone names.
const sub = (a, b) => a.map((x, k) => x - b[k]);
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

function shaft(points, { low, height }) {
  if (points.length < 16 || Math.min(...points.map((p) => p.pos[2])) > low + 0.025 * height) return;
  const center = [0, 1, 2].map((k) => points.reduce((s, p) => s + p.pos[k], 0) / points.length);
  const v = points.map((p) => sub(p.pos, center));
  // Principal axis by power iteration on the centered point cloud.
  let axis = v.reduce((a, b) => (dot(a, a) > dot(b, b) ? a : b));
  for (let i = 0; i < 6; i++) {
    const q = [0, 0, 0];
    for (const p of v) {
      const u = dot(p, axis);
      for (let k = 0; k < 3; k++) q[k] += p[k] * u;
    }
    const norm = Math.hypot(...q);
    if (!norm) return;
    axis = q.map((x) => x / norm);
  }
  if (axis[2] < 0) axis = axis.map((x) => -x);
  if (axis[2] < 0.75) return;
  const t = v.map((p) => dot(p, axis)),
    a = Math.min(...t),
    b = Math.max(...t),
    span = b - a;
  if (span < 0.32 * height) return;
  const r = v.map((p, i) => Math.sqrt(Math.max(0, dot(p, p) - t[i] * t[i]))).sort((x, y) => x - y);
  const radius = r[Math.floor(0.95 * r.length)];
  const bins = Array(8).fill(0);
  for (const x of t) bins[Math.min(7, Math.floor((8 * (x - a)) / span))]++;
  if (
    radius > 0.075 * span ||
    bins.some((n) => n < 2) ||
    points.filter((p) => Math.abs(dot(p.normal, axis)) < 0.3).length < 0.75 * points.length
  )
    return;
  return { axis, center, radius, a, b, span };
}

export function rods(islands, box) {
  const result = [];
  for (const { points } of islands ?? []) {
    const joint = points[0]?.joint;
    if (joint == null || points.some((p) => p.joint !== joint)) continue;
    const line = shaft(points, box);
    if (!line) continue;
    const { axis, center, radius, a, b, span } = line;
    const t = (p) => dot(sub(p.pos, center), axis);
    const tips = [],
      supports = [];
    for (const { points: other } of islands) {
      if (other === points) continue;
      const hits = [];
      for (const q of other)
        if (q.joint === joint) {
          let nearest,
            distance = Infinity;
          for (const p of points) {
            const d = Math.hypot(...sub(p.pos, q.pos));
            if (d <= p.radius + q.radius && d < distance) {
              nearest = p;
              distance = d;
            }
          }
          if (nearest) hits.push([nearest, q]);
        }
      if (!hits.length) continue;
      if (
        other.every(
          (p) =>
            p.joint === joint &&
            t(p) > b - 0.05 * span &&
            t(p) < b + 0.4 * span &&
            dot(sub(p.pos, center), sub(p.pos, center)) - t(p) ** 2 < (0.12 * span) ** 2,
        )
      ) {
        tips.push(other);
      } else {
        const mid = hits.filter(([p]) => t(p) > a + 0.12 * span && t(p) < b - 0.12 * span);
        if (mid.length >= 3) supports.push(mid);
      }
    }
    if (supports.length)
      result.push({
        shaft: points,
        tips,
        supports,
        radius,
        direction: [axis[0] / axis[2], -axis[1] / axis[2]],
        points: points.concat(...tips),
      });
  }
  return result;
}

// Remove the effect of changing height on an already tilted shaft.
// Lateral coordinates use the form's right and front axes.
function sample(rod, out, box, p, q = p) {
  const z = out.byId.get(p.id).pos[2],
    dz = z - p.pos[2];
  const [x, y] = sub(out.byId.get(q.id).pos, q.pos);
  return { t: (z - box.low) / box.height, d: [x, -y].map((v, k) => (v - rod.direction[k] * dz) / box.height) };
}

// Equal influence for the planted base, the supporting hand and the tip.
// Keep any lateral slip inside the original shaft's radial footprint.
export function rodPlan(rod, out, box) {
  const tips = rod.tips.length ? rod.tips : [rod.shaft];
  const rows = [];
  for (const g of rod.supports)
    for (const [p, q] of g)
      rows.push({ ...sample(rod, out, box, p, q), w: 1 / g.length / rod.supports.length });
  for (const g of tips)
    for (const p of g) rows.push({ ...sample(rod, out, box, p), w: 1 / g.length / tips.length });
  // The third observation is the origin (t=0, displacement=0).
  const avg = (f) => rows.reduce((s, r) => s + r.w * f(r), 0) / 3;
  const t = avg((r) => r.t),
    v = avg((r) => r.t * r.t),
    den = v - t * t;
  if (!(den > 1e-10)) return;
  const cov = [0, 1].map((k) => avg((r) => r.d[k] * r.t));
  const free = cov.map((c, k) => (v * avg((r) => r.d[k]) - t * c) / den);
  const slide = Math.hypot(...free) * box.height;
  const offset = free.map((x) => (slide > rod.radius ? (x * rod.radius) / slide : x));
  return { direction: rod.direction, offset, slope: cov.map((x, k) => (x - t * offset[k]) / v) };
}

// Pass proportions(parent).task.input.stations. Keep all longitudinal
// knots. Retest actual interpolation on the resulting engine draft.
export function rodStations(base, { direction, offset, slope }) {
  return base.map(({ id, at, to = at }) => ({
    id,
    at,
    to,
    width: [1, 1],
    depth: [1, 1],
    shift: offset.map((x, k) => x + slope[k] * (1 - to) + direction[k] * (at - to)),
  }));
}

export function rodError(rod, out, box) {
  const rows = rod.shaft.map((p) => sample(rod, out, box, p));
  const avg = (f) => rows.reduce((s, r) => s + f(r), 0) / rows.length;
  const t = avg((r) => r.t),
    v = avg((r) => (r.t - t) ** 2);
  if (!(v > 1e-10)) throw Error('Collapsed shaft');
  const c = [0, 1].map((k) => avg((r) => r.d[k]));
  const slope = c.map((x, k) => avg((r) => (r.t - t) * (r.d[k] - x)) / v);
  const e = rows.map((r) => Math.hypot(...r.d.map((x, k) => x - c[k] - slope[k] * (r.t - t))));
  const support = rod.supports.map((pairs) => ({
    total: pairs.length,
    opened: pairs.filter(([p, q]) => {
      const a = out.byId.get(p.id),
        b = out.byId.get(q.id);
      return Math.hypot(...sub(a.pos, b.pos)) > a.radius + b.radius + 1e-5;
    }).length,
  }));
  const foot = rod.shaft.reduce((p, q) => (p.pos[2] < q.pos[2] ? p : q));
  const [dx, dy, dz] = sub(out.byId.get(foot.id).pos, foot.pos);
  return {
    support,
    slide: Math.hypot(dx, dy) / box.height,
    lift: Math.abs(dz) / box.height,
    rms: Math.sqrt(e.reduce((s, x) => s + x * x, 0) / e.length),
    peak: Math.max(...e),
  };
}
