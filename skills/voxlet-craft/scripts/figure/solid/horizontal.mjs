// Horizontal coordinates in a local orthographic frame, Z up. All thresholds below normalized by the character height.
// Return evidence only in cases with a bilateral thin, continuous horizontal shelf.
import { audit, interfaces } from '../contacts.mjs';
import { separation } from './contacts.mjs';

const q = (ps, k, f) => ps.map((p) => p[k]).sort((a, b) => a - b)[Math.round(f * (ps.length - 1))];
const spread = (v) => Math.max(...v) - Math.min(...v);
function lobes(ps) {
  const spans = [];
  for (const p of ps.sort((a, b) => a.t - b.t)) {
    if (!spans.length || spans.at(-1).at(-1).t < p.t - 0.045) spans.push([]);
    spans.at(-1).push(p);
  }
  return spans
    .filter((s) => s.length >= 4)
    .map((s) => {
      const lo = q(s, 't', 0.025),
        hi = q(s, 't', 0.975);
      const a = q(s, 'y', 0.025),
        b = q(s, 'y', 0.975);
      return { x: q(s, 'x', 0.5), lo, hi, h: hi - lo, d: b - a, z: (lo + hi) / 2, y: (a + b) / 2 };
    });
}
export function horizontalArms(points, box) {
  const { height: H, high } = box;
  // An upright GLB can have either cardinal front axis. Determine the
  // lateral axis from the longer horizontal extent, and still require the
  // same six bilateral sections, yaw bound and independent foot axis.
  const lateral = box.depth > box.width ? 1 : 0;
  const ps = points.map(({ pos }) => ({
    x: pos[lateral] / H,
    y: pos[1 - lateral] / H,
    t: (high - pos[2]) / H,
  }));
  const feet = ps.filter((p) => p.t > 0.86);
  if (feet.length < 8) return;
  const axis = (q(feet, 'x', 0.02) + q(feet, 'x', 0.98)) / 2;
  for (const p of ps) p.x -= axis;
  const r = Math.min(-q(ps, 'x', 0.002), q(ps, 'x', 0.998));
  if (r < 0.24) return;
  const bins = [-1, 1].flatMap((sign) =>
    [0.58, 0.72, 0.86].map((u) => lobes(ps.filter((p) => sign * p.x >= u * r && sign * p.x < (u + 0.14) * r))),
  );
  if (bins.some((b) => !b.length)) return;
  const choices = [];
  for (const tip of bins.at(-1)) {
    const cost = (b) => Math.hypot(b.z - tip.z, 0.4 * (b.y - tip.y));
    const lines = bins.map((b) => b.reduce((a, c) => (cost(a) < cost(c) ? a : c)));
    const z = q(lines, 'z', 0.5),
      y = q(lines, 'y', 0.5);
    const h = q(lines, 'h', 0.5),
      d = q(lines, 'd', 0.5);
    const slope =
      lines.reduce((s, l) => s + l.x * l.y, 0) -
      (lines.reduce((s, l) => s + l.x, 0) * lines.reduce((s, l) => s + l.y, 0)) / lines.length;
    const yaw =
      slope /
      (lines.reduce((s, l) => s + l.x * l.x, 0) - lines.reduce((s, l) => s + l.x, 0) ** 2 / lines.length);
    const dz = spread(lines.map((l) => l.z)),
      dy = spread(lines.map((l) => l.y - yaw * l.x));
    const hd = Math.max(...lines.map((l) => Math.max(l.d, l.h)));
    const thick = h > 0.012 && d > 0.012 && d / h < 3 && Math.max(h, d) < r * 0.42 && hd < 0.205;
    const flat = dz < 0.04 && dy < 0.06 && Math.abs(yaw) < 0.45;
    const under = ps.filter((p) => p.t >= z + 0.12 && p.t < z + 0.2);
    if (!under.length) continue;
    const shoulder = Math.min(-q(under, 'x', 0.02), q(under, 'x', 0.98));
    const reach = r - shoulder;
    const ok = thick && flat && reach > 0.15 && z > 0.18 && z < 0.79;
    const top = q(lines, 'lo', 0.25),
      end = q(lines, 'hi', 0.75);
    if (ok) choices.push({ lateral, r, z, y, yaw, h, d, dz, dy, reach, top, end, axis, shoulder });
  }
  return choices.length === 1 ? choices[0] : undefined;
}

// Infer a secondary field on otherwise unassigned surfaces. Do not assign
// a skeleton or a grip, or let it override the head boundary or known roles.
export function onShelf(p, { high, height }, bar) {
  const t = (high - p.pos[2]) / height;
  return (
    Math.abs(p.pos[bar.lateral ?? 0] / height - bar.axis) > bar.shoulder &&
    t >= bar.top - 0.02 &&
    t < bar.end + 0.045
  );
}
export function shoulders(data, body, extent, bar) {
  if (!bar) return;
  const { height } = extent;
  const arm = body.filter((p) => onShelf(p, extent, bar));
  const unassigned = (p) =>
    !p.skin && p.joint == null && !data.parts[p.part].attachment && !data.parts[p.part].label;
  if (
    !arm.every(unassigned) ||
    ![-1, 1].every((sign) =>
      arm.some((p) => sign * (p.pos[bar.lateral ?? 0] / height - bar.axis) > 0.85 * bar.r),
    )
  )
    return;
  const ids = new Set(arm.map((p) => p.id));
  const trunk = body.filter((p) => !ids.has(p.id));
  const seams = interfaces({ arm: { points: arm }, trunk: { points: trunk } });
  const contacts = seams.reduce((n, s) => n + s.edges.length, 0);
  if (!contacts) return;
  // Keep both the original mesh/skin contact test and this finer cut.
  return {
    bar,
    arm,
    ids,
    inspect(out) {
      const map = (points) => Object.fromEntries(points.map((p) => [p.id, out.byId.get(p.id)]));
      const parts = { arm: map(arm), trunk: map(trunk) };
      const opened = seams.reduce((n, { a, b, edges }) => n + audit(edges, parts[a], parts[b]).opened, 0);
      const support = separation(seams, out, height);
      return { contacts, opened, support };
    },
  };
}
// Extra evidence for a profile-based estimate only. Never override a mesh,
// skin, artist landmark or existing refusal. Coordinates normalized by height.
const range = (ps, k) => q(ps, k, 0.95) - q(ps, k, 0.05);
export function centralSupport(points, box, bar, prior) {
  const { high, height } = box;
  const ps = points
    .map((p) => ({
      id: p.id,
      x: p.pos[bar.lateral ?? 0] / height - bar.axis,
      y: p.pos[1 - (bar.lateral ?? 0)] / height,
      nz: p.normal?.[2],
      t: (high - p.pos[2]) / height,
    }))
    .filter((p) => Math.abs(p.x) < 0.2 && Math.abs(p.t - prior) < 0.095);
  const near = (a, b) => ps.filter((p) => p.t >= a && p.t < b);
  const close = near(prior - 0.02, prior + 0.02);
  if (close.length < 24) return;
  // Block face termination: sample support over a broad horizontal facet
  // near the existing estimate. Ignore arbitrary narrow strips and isolated
  // crossbars which do not cover both lateral and depth directions.
  const levels = new Map();
  for (const p of close) {
    const key = Math.round(p.t * 10000);
    if (!levels.has(key)) levels.set(key, []);
    levels.get(key).push(p);
  }
  const plane = [...levels.values()].sort((a, b) => b.length - a.length)[0];
  if (plane.length >= Math.max(20, 0.22 * close.length) && range(plane, 'x') > 0.1 && range(plane, 'y') > 0.07)
    return {
      kind: 'facet',
      ...plane.reduce((a, b) => (Math.abs(a.x) <= Math.abs(b.x) ? a : b)),
      n: plane.length,
    };
  // If the central part is a tube above a true body step, a smooth
  // profile sometimes fires near its top. Find where both dimensions
  // expand and the crossbar begins, in the same local neighborhood.
  const votes = [];
  for (let t = prior; t <= Math.min(prior + 0.055, bar.top + 0.025); t += 0.002) {
    const a = near(t - 0.043, t - 0.024),
      b = near(t - 0.021, t - 0.002),
      c = near(t + 0.002, t + 0.021);
    if (Math.min(a.length, b.length, c.length) < 12) continue;
    const w = range(b, 'x'),
      d = range(b, 'y'),
      dw = range(c, 'x') - w,
      dd = range(c, 'y') - d;
    const taper = Math.max(Math.abs(range(a, 'x') - w), Math.abs(range(a, 'y') - d));
    if (dw > 0.065 && dd > 0.026 && taper < 0.045 && c.length > 1.45 * b.length) votes.push(t);
  }
  if (votes.length < 3 || votes.some((v, i) => i && v - votes[i - 1] > 0.0041)) {
    // A rounded chin can have no flat facet. In a T pose, opposing
    // normals give two independent witnesses at the underside and the
    // shoulder. Use a *real* descending sample, never the tip of a sleeve.
    const under = ps.filter(
      (p) => Math.abs(p.x) < bar.shoulder && p.nz < -0.5 && Math.abs(p.t - prior) <= 0.035 && p.t <= bar.top,
    );
    const upper = ps.filter((p) => p.nz > 0.5 && Math.abs(p.t - bar.top) < 0.025);
    if (
      under.length < 20 ||
      upper.length < 20 ||
      range(under, 'x') < 0.08 ||
      range(under, 'y') < 0.06 ||
      ![-1, 1].every((s) => upper.filter((p) => s * p.x > bar.shoulder * 0.5).length >= 5)
    )
      return;
    const lip = q(under, 't', 0.95),
      step = q(upper, 't', 0.1);
    if (Math.abs(lip - step) > 0.012 || lip <= prior || lip - prior >= 0.035) return;
    const pin = under.reduce((a, b) => (Math.abs(a.t - lip) < Math.abs(b.t - lip) ? a : b));
    return { kind: 'opposed_surfaces', ...pin, n: under.length, shoulder: step };
  }
  const t = votes[Math.floor(votes.length / 2)];
  const pin = ps.reduce((p, q) => (Math.abs(p.t - t) < Math.abs(q.t - t) ? p : q));
  return { kind: 'shelf', ...pin, n: votes.length };
}
