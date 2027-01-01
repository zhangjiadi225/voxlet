import { restraint } from './ornaments.mjs';
import { relax } from './conformal.mjs';

// A uniformly scaled head and a fixed stance, coupled by a weighted
// triangular membrane. All pins are in the original padded canvas.
const clamp = (v, l, h) => Math.max(l, Math.min(h, v));

export function extension(m, g) {
  // The ordinary form solver remains the default. A larger head reduction
  // needs observed detail below the jaw, a fixed stance and a legible face.
  if (
    !g.clipped ||
    g.achieved - g.requested <= 0.01 * g.H ||
    m.layers?.length !== 1 ||
    m.detail?.grid?.cells?.length !== 2 ||
    g.foot < 0.05 * g.H ||
    m.evidence.foreground !== 'alpha'
  )
    return null;
  const toe = Math.min(0.065 * g.H, g.foot);
  const free = g.base - toe - g.jaw;
  const limit = Math.min(0.32 * g.h, 0.65 * free);
  const achieved = Math.max(g.requested, g.h - limit);
  if (free < 36 || g.achieved - achieved <= 0.01 * g.H || (m.eye_gap * achieved) / g.h < 24) return null;
  return {
    goal: { ...g, achieved, limit, foot: toe, clipped: achieved > g.requested, step_heads: g.H / achieved },
    p: { elastic: true, height: achieved, stiffness: 8, shear: 8 },
  };
}

// Two eye locations and one confirmed support midpoint share a scale
// pivot. Keep the same grid, face target and foot checks on the new draft.
export function stanceRetry(m, g, trials) {
  const feet = m.evidence?.feet;
  if (
    m.reasons?.length ||
    feet?.source !== 'lower_axis' ||
    feet.centers?.length !== 2 ||
    !trials.length ||
    !trials.every(({ score }) => score?.reasons?.length === 1 && score.reasons[0] === 'unverified_feet')
  )
    return null;
  const { p } = trials.find((a) => a.p.ornaments) ?? trials[0];
  const stance = (feet.centers[0][0] + feet.centers[1][0]) / 2 + 0.5;
  const pivot = g.center + (stance - g.center) / 3;
  const shift = (pivot - g.center) * (1 - p.height / g.h);
  if (!Number.isFinite(shift) || !shift || Math.abs(shift) > 0.012 * g.H) return null;
  return { ...p, pivot };
}

export function elasticTask(m, g, p) {
  const { top, jaw, base, H, h, center } = g;
  const { height, stiffness, shear, pivot = center } = p;
  const [w, canvasHeight] = m.canvas;
  const ratio = height / h;
  const bottom = base - g.foot,
    n = 12;
  const step = (bottom - jaw) / n;
  const side = Math.floor((0.41 * H) / step);
  const [ink, detail] = m.detail.grid.cells;
  const [x0, y0, wid, hei] = m.detail.grid.bounds;
  const strength = detail.flat().sort((a, b) => b - a);
  const reference = strength[Math.floor(strength.length * 0.05)] || strength[0] || 1;
  const ix = (x) => clamp(Math.floor(((x - x0) / wid) * ink[0].length), 0, ink[0].length - 1);
  const iy = (y) => clamp(Math.floor(((y - y0) / hei) * ink.length), 0, ink.length - 1);
  const positions = [],
    triangles = [],
    handles = [],
    pressure = [];
  const xs = [
    0,
    ...Array.from({ length: 2 * side + 1 }, (_, i) => center + (i - side) * step).filter(
      (x) => x > step * 0.5 && x < w - step * 0.5,
    ),
    w,
  ];
  const ys = [0, ...Array.from({ length: n + 1 }, (_, i) => jaw + i * step), canvasHeight];
  const cols = xs.length;
  for (const [j, y] of ys.entries()) {
    const t = clamp((y - jaw) / (bottom - jaw), 0, 1);
    for (const [i, x] of xs.entries()) {
      const k = positions.length;
      positions.push([x, y]);
      if (j < 2 || j > n || !i || i === cols - 1) {
        const scale = 1 + (ratio - 1) * (1 - t);
        const u = clamp(pivot + (x - pivot) * scale, 0, w);
        const v = y < jaw ? top + (y - top) * ratio : y + (height - h) * (1 - t);
        handles.push({ vertex: k, target: [u, v] });
      }
      if (!j || !i) continue;
      const a = k - cols - 1,
        b = k - cols,
        c = k - 1;
      if ((i + j) % 2) triangles.push([a, b, k], [a, k, c]);
      else triangles.push([a, b, c], [b, k, c]);
      const xMid = 0.5 * (x + xs[i - 1]),
        yMid = 0.5 * (y + ys[j - 1]);
      const u = ix(xMid),
        v = iy(yMid);
      const coverage = j > 1 && j <= n + 1 ? ink[v][u] : 0;
      const edge = Math.min(2, Math.sqrt(detail[v][u] / reference));
      const priority = edge + coverage * 0.15;
      const field = p.ornaments && restraint(m.detail.ornaments, p.ornaments, xMid, yMid, step, jaw, ratio);
      const item = { priority, coverage, ...field };
      pressure.push(item, item);
    }
  }
  const fitted = relax(
    { positions, triangles, handles },
    pressure,
    stiffness,
    shear,
    p.ornaments && { ...p.ornaments, cols, center: pivot, jaw, ratio, offset: height - h, lines: m.detail.lines,
      ties: p.ornaments.tied ? m.detail.ties : undefined,
      carried: p.ornaments.aligned ? m.detail.carried : undefined },
  );
  if (
    !fitted ||
    fitted.some(({ target }) => target.some((v, i) => !Number.isFinite(v) || v < 0 || v > m.canvas[i]))
  )
    return null;
  return {
    kind: 'warp',
    input: {
      registered_canvas: m.canvas,
      positions,
      triangles,
      handles: fitted,
      require_linear_orientation: true,
      linear_contact: 'report',
    },
  };
}
