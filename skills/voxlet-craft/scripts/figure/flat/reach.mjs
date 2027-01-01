// A large head reduction leaves the most room for stretch in plain cloth
// and straight legs. Use it only with visible feet and two separate lateral
// spans next to the chin. Silhouettes do not establish anatomical identity.
import { isDeepStrictEqual } from 'node:util';
import { proportions } from '../../figure.mjs';
import { bodyBands, risks } from './strain.mjs';

const clamp = (x) => Math.max(0, Math.min(1, x));
const reachFraction = 0.42;

export function pairedSpans(rows, { center, jaw, H }) {
  const sides = [[], []];
  for (const { y, spans_at_min: spans } of rows) {
    const ink = spans.filter(([a, b]) => b - a >= 0.012 * H);
    const i = ink.findIndex(([a, b]) => a <= center && center < b);
    if (i < 0) continue;
    for (const [k, side] of sides.entries()) {
      const sign = k ? 1 : -1,
        next = ink[i + sign];
      if (!next) continue;
      const r = sign * (next[k] - center),
        c = sign * (ink[i][k] - center);
      const inner = sign * (next[1 - k] - center);
      if (inner - c < 0.006 * H || inner <= 0.07 * H || r <= 0.13 * H || r >= 0.35 * H) continue;
      if (side.length && side.at(-1).y !== y - 1) side.length = 0;
      side.push({ y, r, c });
    }
  }
  if (sides.some((s) => s.length < 0.02 * H || s[0].y >= jaw || s.at(-1).y < jaw - 0.025 * H)) return null;
  const pair = sides.map((s) => ({
    first: s[0].y,
    last: s.at(-1).y + 1,
    radius: Math.max(...s.map((o) => o.r)),
    upper: s[0].c + 0.0125 * H,
    lower: s.at(-1).c + 0.0125 * H,
  }));
  if (
    Math.min(...pair.map((o) => o.last)) - Math.max(...pair.map((o) => o.first)) < 0.015 * H ||
    Math.abs(pair[0].radius - pair[1].radius) > 0.06 * H
  )
    return null;
  // Keep each observed central span inside the unsheared face corridor.
  for (const [i, s] of pair.entries()) {
    const slope = (s.lower - s.upper) / (s.last - s.first);
    if (sides[i].some((r) => r.c > s.upper + slope * (r.y - s.first))) return null;
  }
  return pair;
}

export function reach(io, m, g) {
  if (
    !g.clipped ||
    g.achieved - g.requested < 0.04 * g.H ||
    g.foot < 0.05 * g.H ||
    m.evidence.feet.source !== 'outer' ||
    risks(m).length ||
    m.layers?.length !== 1
  )
    return null;
  const rows = bodyBands(m, g);
  const stop = g.base - g.foot,
    margin = (stop - g.jaw) * 0.2,
    start = g.jaw + margin;
  const step = (stop - start) / 12;
  if (step < 3 || rows.length < 18) return null;
  const capacity = Array.from({ length: 12 }, (_, i) => {
    const band = rows.filter((r) => r.y >= start + i * step && r.y < start + (i + 1) * step);
    // Bound extension by the strongest measured corner density. Missing
    // observations get no extra length. A plain band can reach 3.1x.
    return band.length ? step * Math.min(2.1, 0.6 / Math.max(...band.map((r) => r.detail))) : 0;
  });
  const budget = capacity.reduce((a, b) => a + b, 0);
  const limit = Math.min(0.38 * g.h, (budget * g.h) / (g.h + margin));
  const achieved = Math.max(g.requested, g.h - limit);
  if (g.achieved - achieved < 0.04 * g.H || (m.eye_gap * achieved) / g.h < 24) return null;
  const from = Math.floor(g.jaw - 0.1 * g.h),
    to = Math.ceil(g.jaw + 0.06 * g.h);
  const source = io.profile(io.base, 'art', [0, from, 0, to]);
  if (source.mask || source.mask_only || source.mask_consumers.length) return null;
  const sides = pairedSpans(source.source.rows, g);
  if (!sides) return null;
  return {
    goal: { ...g, achieved, limit, clipped: achieved > g.requested, step_heads: g.H / achieved },
    p: { height: achieved, sides, capacity, margin },
  };
}

// Pin each row to the form solver's longitudinal map. Transverse offsets
// are zero in the face, ramp across the sleeve and translate the tip. One
// connected mesh keeps shared seams coincident, with one raster operation.
export function reachTask(io, m, g, { height, sides, capacity, margin }) {
  const { H, h, top, jaw, base, center, foot } = g;
  const [w, canvasHeight] = m.canvas;
  const start = jaw + margin,
    step = (base - foot - start) / capacity.length;
  const fraction = ((1 - height / h) * (h + margin)) / capacity.reduce((a, b) => a + b, 0);
  let to = top + ((h + margin) * height) / h;
  const bands = capacity.slice(0, -1).map((room, i) => {
    to += step + fraction * room;
    const t = (i + 1) / capacity.length;
    return {
      id: 'band' + i,
      at: start + (i + 1) * step,
      to,
      width: [1, 1 + (height / h - 1) * (1 - t) ** 1.75],
    };
  });
  const { task } = proportions({
    kind: 'full_body',
    heads: H / height,
    match_head: { through: 'chin', margin },
    stations: [
      { id: 'crown', at: top },
      { id: 'chin', at: jaw },
      ...bands,
      { id: 'boots', at: base - foot, to: base - foot },
      { id: 'sole', at: base, rigid_from_previous: true },
    ],
  });
  const levels = [
    0,
    ...task.input.stations.map((s) => s.at).filter((y) => y > 0),
    canvasHeight,
    ...sides.flatMap((s) => [s.first - 2, s.first, s.last]),
    jaw + 0.05 * h,
    jaw + 0.1 * h,
  ];
  const ys = levels.sort((a, b) => a - b).filter((y, i) => !i || y - levels[i - 1] > 0.01);
  const landmarks = ys.map((y, i) => ({ id: 'slice' + i, point: [1, y] }));
  const mapped = io.evaluate({ kind: 'form', input: { ...task.input, landmarks } }).landmarks;
  const positions = [],
    triangles = [],
    handles = [];
  for (const [j, y] of ys.entries()) {
    const [scale, dest] = mapped[j].to;
    const row = [[center, center]];
    for (const [k, s] of sides.entries()) {
      const sign = k ? 1 : -1;
      const t = clamp((y - s.first) / (s.last - s.first)),
        f = clamp((y - s.last) / (0.05 * h));
      const core = (s.upper + (s.lower - s.upper) * t) * (1 - f) + 0.47 * s.radius * f;
      const hand = Math.max(core + 0.015 * H, 0.7 * s.radius);
      const shift =
        s.radius *
        reachFraction *
        (1 - height / h) *
        clamp((y - s.first + 2) / 2) *
        clamp((jaw + 0.1 * h - y) / (0.05 * h));
      const edge = k ? w - center : center;
      if (hand >= edge - 1 || scale * edge + shift > edge + 1e-6) return null;
      for (const [r, dx] of [
        [core, 0],
        [hand, shift],
        [edge, shift],
      ])
        row.push([center + sign * r, center + sign * (scale * r + dx)]);
    }
    row.sort((a, b) => a[0] - b[0]);
    for (const [i, [x, u]] of row.entries()) {
      const n = positions.length,
        count = row.length;
      positions.push([x, y]);
      handles.push({ vertex: n, target: [u, dest] });
      if (i && j) triangles.push([n - count - 1, n - count, n], [n - count - 1, n, n - 1]);
    }
  }
  return {
    kind: 'warp',
    input: {
      registered_canvas: m.canvas,
      positions,
      triangles,
      handles,
      require_linear_orientation: true,
      linear_contact: 'report',
    },
  };
}

export function checkReach(io, draft, g, result, large = true) {
  const { score, p, geometry } = result;
  if (!Number.isFinite(score.loss)) return;
  const { pins, height, face, gap } = score.terms;
  const rows = [0, Math.ceil(g.base - 0.05 * g.H), 0, Math.ceil(g.base)];
  const toe = (state) => io.profile(state, 'art', rows).source.rows.map((r) => r.spans_at_min);
  const scale = p.height / g.h;
  const top = Math.floor(g.top + 0.9 * p.height),
    end = Math.ceil(g.top + 1.06 * p.height);
  const pair =
    p.sides &&
    pairedSpans(io.profile(draft, 'art', [0, top, 0, end]).source.rows, {
      center: g.center,
      jaw: g.top + p.height,
      H: g.H * scale,
    });
  // Confirm that both side gaps survived, and that the lateral spans
  // actually moved outwards relative to the head. Reject lost soles.
  const ratio = scale + reachFraction * (1 - scale);
  const drift = large ? 0.012 : 0.02;
  if (
    score.tracking ||
    pins > 0.005 ||
    Math.max(height, face, gap) > drift ||
    geometry.terms.distortion > 0.6 ||
    geometry.terms.shear > 0.2 ||
    (large && geometry.terms.ornament_bow > drift) ||
    (p.bridge && geometry.terms.bow > 0.001) ||
    (p.sides && (!pair || pair.some((s, i) => Math.abs(s.radius / p.sides[i].radius - ratio) > 0.08))) ||
    !isDeepStrictEqual(toe(io.base), toe(draft))
  ) {
    score.reasons.push(large ? 'unverified_large_change' : 'unverified_detail');
    score.loss = null;
  }
}
