// Closed contours are geometric evidence, never semantic part labels.
// A long piece crossing the jaw shares its upper section with the head.
// Let the remaining cloth absorb the deformation in that case.
const crosses = ({ center: [, y], size: [a, b], angle }, jaw) =>
  Math.abs(y - jaw) <= 0.5 * (Math.abs(Math.sin(angle)) * a + Math.abs(Math.cos(angle)) * b);

export function ornamentPlan(m, g) {
  const fields = m.detail?.ornaments ?? [];
  if (
    (!fields.length && !m.detail?.carried?.length) ||
    m.evidence?.foreground !== 'alpha' ||
    g.achieved >= g.h ||
    g.foot < 0.05 * g.H ||
    g.base - g.foot - g.jaw < 36 ||
    m.layers?.length !== 1 ||
    m.detail?.grid?.cells?.length !== 2 ||
    (m.eye_gap * g.achieved) / g.h < 24
  )
    return null;
  const through = fields.some((r) => r.long && crosses(r, g.jaw));
  return {
    elastic: true,
    height: g.achieved,
    stiffness: through ? 16 : 8,
    shear: through ? 4 : 8,
    ornaments: through
      ? { round: 0, long: 400, hold: 0.7, stroke: 100, stability: 0 }
      : { round: 160, long: 320, hold: 0.5, stroke: 80, stability: 0.5 },
  };
}

export function restraint(fields, cfg, x, y, step, jaw, ratio) {
  let lock = 0,
    scale = 1;
  for (const r of fields) {
    const {
      center: [cx, cy],
      size: [a, b],
      angle,
    } = r;
    const dx = x - cx,
      dy = y - cy,
      c = Math.cos(angle),
      s = Math.sin(angle);
    const u = Math.max(0, Math.abs(dx * c + dy * s) - a / 2);
    const v = Math.max(0, Math.abs(dy * c - dx * s) - b / 2);
    const strength = (r.long ? cfg.long : cfg.round) * Math.min(1, 1.25 - Math.hypot(u, v) / step);
    if (strength <= lock) continue;
    lock = strength;
    scale = crosses(r, jaw) ? ratio : 1;
  }
  return { lock, scale, hold: cfg.hold };
}

// Probe two independent diameters and the longitudinal midline on the
// exact form or warp. The normalized difference of singular values is
// zero for a rotated, uniformly scaled oval as well as for a circle.
export function probeOrnaments(fields, g, marks) {
  for (const {
    center: [cx, cy],
    size: [a, b],
    angle,
  } of fields) {
    const c = Math.cos(angle),
      s = Math.sin(angle);
    for (const [x, y] of [
      [-a, 0],
      [a, 0],
      [0, -b],
      [0, b],
      [0, 0],
      [0.75 * a, 0],
      [-0.75 * a, 0],
    ]) {
      marks.push({ point: [cx - g.center + 0.42 * (x * c - y * s), cy + 0.42 * (x * s + y * c)] });
    }
  }
  return (points) => {
    let sum = 0,
      peak = 0;
    for (const [
      i,
      {
        size: [a, b],
      },
    ] of fields.entries()) {
      const [[x, y], [u, v], [p, q], [r, s], ...mid] = points.slice(i * 7, i * 7 + 7);
      const A = (u - x) / (0.84 * a),
        B = (r - p) / (0.84 * b),
        C = (v - y) / (0.84 * a),
        D = (s - q) / (0.84 * b);
      const det = A * D - B * C;
      const error = det > 0 ? Math.hypot(A - D, C + B) / Math.sqrt(det) : 2;
      sum += Math.min(2, error) ** 2;
      for (const [l, t] of mid) {
        const d = Math.abs((l - x) * (v - y) - (t - y) * (u - x)) / Math.max(1e-6, Math.hypot(u - x, v - y));
        peak = Math.max(peak, d / g.H);
      }
    }
    return { ornament_rms: Math.sqrt(sum / Math.max(1, fields.length)), ornament_bow: peak };
  };
}

// Compare relative positions in original canvas units; no center or pivot assumption.
// Give the same vote to one band and to one matched pair.
export function probeTies(ties, g, marks) {
  for (const {points} of ties) {
    for (const [x,y] of points) marks.push({point:[x-g.center,y]});
  }
  return output => {
    let sum=0,i=0;
    for (const {kind,points} of ties) {
      const [[x,y],...rest]=points;
      const [a,b]=output[i++];
      let error=0;
      for (const [u,v] of rest) {
        const [c,d]=output[i++];
        error+=(d-b-(v-y))**2;
        if (kind==='pair') error+=(c-a-(u-x))**2;
      }
      sum+=error/rest.length;
    }
    return {tie_rms:Math.sqrt(sum/Math.max(1,ties.length))/g.H};
  };
}
