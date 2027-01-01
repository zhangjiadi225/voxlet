// Keep dense motifs close to a similarity. The source is one layer, so a
// given scan line has one horizontal scale and one vertical displacement.
// No inference here claims to isolate a hand, a button, or an extra actor.

export function bodyBands(m, g) {
  const rows = m.detail?.rows ?? [];
  if (!rows.length) return [];
  const mean = rows.reduce((s, r) => s + r.corners, 0) / rows.length;
  return rows
    .map(({ y, radius, corners }) => ({
      y,
      radius,
      detail: mean > 0 ? Math.min(6, corners / mean) : 0,
    }))
    .filter((r) => r.radius > 0 && r.y >= g.jaw && r.y <= g.base);
}

export function risks(m) {
  const area = m.detail?.outer_area;
  const reasons = [];
  if (m.evidence?.eye_source === 'closed_ink') reasons.push('inspect_closed_face');
  if (area && Math.max(...area) > 0.01 && Math.max(...area) > 3 * Math.min(...area))
    reasons.push('asymmetric_outer_ink');
  if (
    ['ankle_flare', 'twin_tips', 'lower_axis', 'staggered', 'raised_platform', 'touching_toes'].includes(
      m.evidence?.feet?.source,
    )
  )
    reasons.push('inspect_foot_support');
  return reasons;
}

// With equally tall strips, minimize sum(w_i * (strain_i - ideal_i)^2)
// at fixed length. A saturated strip is removed before redistributing the
// residual. The ideal is the local width change in detailed regions.
export function distribute(weights, ideal, mean) {
  const cap = 0.45;
  if (
    !weights.length ||
    !weights.every((w) => w > 0 && Number.isFinite(w)) ||
    ideal.length !== weights.length ||
    !ideal.every((v) => Math.abs(v) < cap) ||
    !Number.isFinite(mean) ||
    Math.abs(mean) > cap
  )
    throw Error('Infeasible body strain');
  const free = new Set(weights.keys());
  const result = [];
  let left = mean * weights.length;
  while (free.size) {
    const total = [...free].reduce((s, i) => s + 1 / weights[i], 0);
    const lambda = (left - [...free].reduce((s, i) => s + ideal[i], 0)) / total;
    let clipped = false;
    for (const i of free) {
      result[i] = ideal[i] + lambda / weights[i];
      if (Math.abs(result[i]) > cap) {
        result[i] = cap * Math.sign(result[i]);
        left -= result[i];
        free.delete(i);
        clipped = true;
      }
    }
    if (!clipped) break;
  }
  return result;
}

export function bodyPins(rows, start, first, stop, scale, p) {
  const count = 8;
  const step = (stop - start) / count;
  const weights = Array.from({ length: count }, (_, i) => {
    const strip = rows.filter(({ y }) => y >= start + i * step && y < start + (i + 1) * step);
    const pressure = strip.reduce((sum, r) => sum + r.detail, 0) / Math.max(1, strip.length);
    return 1 + p.stiffness * pressure;
  });
  const stretch = (t) => (scale - 1) * (1 - p.neck) * (1 - t) ** p.fade;
  const ideal = weights.map((w, i) => stretch((i + 0.5) / count) * (1 - 1 / w));
  const strains = distribute(weights, ideal, (start - first) / (stop - start));
  let to = first;
  return strains.slice(0, -1).map((strain, i) => {
    to += step * (1 + strain);
    const t = (i + 1) / count;
    return { id: 'band' + i, at: start + (i + 1) * step, to, width: [1, 1 + stretch(t)] };
  });
}

// Probe the engine's actual map, including its interpolation, at the
// observed outer radius. For J = [[a,b],[0,c]], ((a-c)^2+b^2)/(a*c)
// measures departure from a similarity. Shear b also bends vertical edges.
export function probeBands(rows, g, marks) {
  const dy = (g.base - g.jaw) / 48;
  for (const { y, radius } of rows) {
    const x = radius * g.H;
    for (const point of [
      [x, y],
      [x, y - dy],
      [x, y + dy],
    ])
      marks.push({ point });
  }
  return (moved) => {
    let area = 0,
      distortion = 0,
      shear = 0;
    for (const [i, row] of rows.entries()) {
      const [[x], [x0, y0], [x1, y1]] = moved.slice(3 * i, 3 * i + 3);
      const a = x / (row.radius * g.H),
        b = (x1 - x0) / (2 * dy),
        c = (y1 - y0) / (2 * dy);
      if (!(a > 0 && c > 0)) throw Error('Unordered body markers');
      const weight = 0.3 + row.detail;
      area += weight;
      distortion += (weight * Math.hypot(a - c, b)) / Math.sqrt(a * c);
      shear += weight * Math.abs(b);
    }
    return area ? { distortion: distortion / area, shear: shear / area } : { distortion: 0, shear: 0 };
  };
}

// A free membrane can rotate locally, so its right edge alone is not a
// Jacobian. Use both principal stretches from the engine and the cosine of
// the angle between its transformed coordinate axes. Weight only visible
// area below the jaw. Pure rotation contributes zero to both terms.
export function meshStrain(input, result, grid, g) {
  const { positions, triangles } = input;
  const {
    bounds: [x0, y0, w, h],
    cells: [ink],
  } = grid;
  let area = 0,
    distortion = 0,
    shear = 0;
  for (const [i, t] of triangles.entries()) {
    const [[x, y], [u, v], [l, r]] = t.map((j) => positions[j]);
    const cy = (y + v + r) / 3,
      cx = (x + u + l) / 3;
    if (cy < g.jaw || cy > g.base - g.foot) continue;
    const row = Math.floor(((cy - y0) * ink.length) / h),
      col = Math.floor(((cx - x0) * ink[0].length) / w);
    const coverage = ink[row]?.[col];
    if (!coverage) continue;
    const [[X, Y], [U, V], [L, R]] = t.map((j) => result.positions[j]);
    const a = (U - X) * (r - y) - (L - X) * (v - y),
      b = (L - X) * (u - x) - (U - X) * (l - x);
    const c = (V - Y) * (r - y) - (R - Y) * (v - y),
      d = (R - Y) * (u - x) - (V - Y) * (l - x);
    const weight = coverage * Math.abs((u - x) * (r - y) - (v - y) * (l - x));
    const [lo, hi] = result.deformation[i].stretch;
    distortion += (weight * (hi - lo)) / Math.sqrt(lo * hi);
    shear += (weight * Math.abs(a * b + c * d)) / (Math.hypot(a, c) * Math.hypot(b, d));
    area += weight;
  }
  return area && Number.isFinite(distortion + shear)
    ? { distortion: distortion / area, shear: shear / area }
    : null;
}

// A straight segment remains collinear under any affine change, including
// foreshortening. Penalize bowing normal to its new chord, not length.
export function probeLines(body, g, marks, carried = []) {
  const lines = [...body, ...carried];
  const steps = 6;
  for (const [a, b] of lines) {
    for (let i = 0; i <= steps; ++i) {
      const t = i / steps;
      marks.push({ point: [(1 - t) * a[0] + t * b[0] - g.center, (1 - t) * a[1] + t * b[1]] });
    }
  }
  return (moved) => {
    const errors = [];
    let carried_bow = 0;
    for (let k = 0; k < lines.length; ++k) {
      const i = k * (steps + 1);
      const [x, y] = moved[i],
        [u, v] = moved[i + steps];
      const length = Math.hypot(u - x, v - y);
      if (length < 1e-6) throw Error('Collapsed drawing segment');
      let peak = 0;
      for (let j = 1; j < steps; ++j) {
        const [p, q] = moved[i + j];
        peak = Math.max(peak, Math.abs((p - x) * (v - y) - (q - y) * (u - x)) / length);
      }
      errors.push(peak / g.H);
      // A long edge that actually crosses the cut is also measured in
      // units of its own original length. A whole-body average dilutes a
      // sharp local kink among many short strokes of the same object.
      if (k >= body.length) {
        const [[a,b],[c,d]] = lines[k];
        carried_bow = Math.max(carried_bow,peak/Math.hypot(c-a,d-b));
      }
    }
    return {
      line_count: errors.length, carried_bow,
      bow: Math.max(0, ...errors),
      mean_bow: errors.reduce((s, v) => s + v, 0) / Math.max(1, errors.length),
    };
  };
}
