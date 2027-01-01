// Fit the width and depth fields of a shared form to competing head and
// body observations. A point belongs to one station interval and therefore
// contributes to two diagonal and one off-diagonal entries. Penalizing
// adjacent scale differences keeps the normal equations tridiagonal.
function fitAxis(rows, count, smoothness) {
  const diagonal = Array(count).fill(0), upper = Array(count).fill(0), rhs = Array(count).fill(0);
  let sum = 0;
  for (const { i, blend: b, weight: w, goal } of rows) {
    sum += w;
    const a = 1 - b;
    diagonal[i] += w * a * a;
    rhs[i] += w * a * goal;
    if (i + 1 < count) {
      upper[i] += w * a * b;
      diagonal[i + 1] += w * b * b;
      rhs[i + 1] += w * b * goal;
    }
  }
  if (!sum) return Array(count + 1).fill(0);
  const lambda = smoothness * sum / count;
  // Last (ankle) coefficient is fixed at zero and eliminated before solve.
  for (let i = 0; i < count; i++) {
    diagonal[i] += i ? 2 * lambda : lambda;
    upper[i] -= lambda;
    if (i) {
      const gain = upper[i - 1] / diagonal[i - 1];
      diagonal[i] -= gain * upper[i - 1];
      rhs[i] -= gain * rhs[i - 1];
    }
    if (!(diagonal[i] > 0)) throw Error('Singular section fit');
  }
  const x = Array(count + 1).fill(0);
  for (let i = count - 1; i >= 0; --i) x[i] = (rhs[i] - upper[i] * x[i + 1]) / diagonal[i];
  // Stay within the two measured scale extrema after regularized fitting.
  return x.map(v => Math.min(1, Math.max(0, v)));
}

export function fitStations(data, m, heads, params, head) {
  const { center_x, center_y, high, height } = m.extent;
  const h = m.head_end, foot = 1 - params.hold, ratio = 1 / (h * heads);
  const knots = [0, h * 0.2, h * 0.4, h * 0.6, h * 0.8, h,
    ...[0.2, 0.4, 0.6, 0.8, 1].map(t => h + t * (foot - h))];
  const rows = [[], []];
  for (const p of data.points) {
    const at = (high - p.pos[2]) / height;
    if (at >= foot) continue;
    let i = 0;
    while (i < knots.length - 2 && knots[i + 1] < at) ++i;
    const t = (at - knots[i]) / (knots[i + 1] - knots[i]);
    // Same blend as the engine's form axis, not piecewise-linear scaling.
    const blend = t * t * (3 - 2 * t);
    const goal = head.has(p.id) ? 1 : 0;
    const importance = goal ? params.head_weight : p.skin === 'arm' || data.parts[p.part].label === 'arm' ? 1.5 : 1;
    for (let k = 0; k < 2; k++) {
      const distance = (p.pos[k] - (k === 0 ? center_x : center_y)) / height;
      rows[k].push({ i, blend, weight: importance * distance * distance, goal });
    }
  }
  const [width, depth] = rows.map(row => fitAxis(row, knots.length - 1, params.smoothness));
  const stations = knots.map((at, i) => {
    const q = (at - h) / (foot - h);
    const id = i === 0 ? 'crown' : i === 5 ? 'chin' : i === knots.length - 1 ? 'foot' : 'section_' + i;
    const to = i < 5 ? at * ratio : i === 5 ? undefined : i === knots.length - 1 ? at :
      at + h * (ratio - 1) * (1 - q) * (1 + 4 * (params.trunk - 0.5) * q);
    return { id, at, to, width: [1, 1 + width[i] * (ratio - 1)], depth: [1, 1 + depth[i] * (ratio - 1)] };
  });
  return stations;
}
