// A neck separates a rounded head from the shoulders. The horizontal
// covariance ellipse is independent of facing direction. Opposing surface
// normals support a jaw even behind a beard or a wide hat brim.
const n = 64;
export function interfaceRows(points, { high, height, center_x, center_y }) {
  if (!(height > 0)) return;
  let count = 0, x0 = 0, y0 = 0, outward = 0, upSeen = false, downSeen = false;
  for (const { pos: [x, y, z], normal } of points) {
    if (normal?.length !== 3 || !normal.every(v => Number.isFinite(v) && Math.abs(v) <= 1.001)) return;
    upSeen ||= normal[2] > 0;
    downSeen ||= normal[2] < 0;
    outward += normal[0] * (x - center_x) + normal[1] * (y - center_y) + normal[2] * (z - high + height / 2);
    if (high - z < .4 * height) { x0 += x; y0 += y; count++; }
  }
  // Globally inverted or one-sided normals do not establish a jaw.
  if (!count || !upSeen || !downSeen || !(outward > 0)) return;
  x0 /= count;
  y0 /= count;
  const bands = Array.from({ length: n }, () => ({
    m: 0, x: 0, y: 0, xx: 0, yy: 0, xy: 0, up: 0, down: 0, core: 0, top: 0, base: 0,
  }));
  for (const { pos, normal } of points) {
    const k = Math.round(n * (high - pos[2]) / height);
    const x = (pos[0] - center_x) / height, y = (pos[1] - center_y) / height;
    const central = Math.hypot(pos[0] - x0, pos[1] - y0) < .15 * height;
    const up = Math.max(0, normal[2]), down = Math.max(0, -normal[2]);
    for (let i = Math.max(0, k - 1); i <= Math.min(n - 1, k + 1); ++i) {
      const b = bands[i];
      b.m++;
      b.x += x;
      b.y += y;
      b.xx += x * x;
      b.yy += y * y;
      b.xy += x * y;
      b.up += up;
      b.down += down;
      if (central) { b.core++; b.top += up; b.base += down; }
    }
  }
  return bands.map(b => {
    const m = Math.max(1, b.m);
    const xx = b.xx / m - (b.x / m) ** 2, yy = b.yy / m - (b.y / m) ** 2;
    const xy = b.xy / m - b.x * b.y / (m * m);
    // (major - minor)/(major + minor), from the covariance eigenvalues.
    const trace = xx + yy;
    const span = trace + 2 * Math.sqrt(Math.max(0, xx * yy - xy * xy));
    const aspect = span > 1e-10 ? Math.hypot(xx - yy, 2 * xy) / span : 0;
    // A few strands of hair entering the central column are weak support.
    const core = Math.max(b.core, .25 * m);
    return [aspect, b.up / m, b.down / m, b.top / core, b.base / core];
  });
}

export function interfaceChoices(rows) {
  if (rows.length !== n || !rows.every(r => r.length === 5 && r.every(Number.isFinite)))
    throw Error('Expected 64 five-dimensional interface sections');
  const choices = [];
  for (let i = 11; i <= 43; i++) {
    const avg = (k, a, b) => {
      let s = 0;
      for (let j = i + a; j <= i + b; j++) s += rows[j][k];
      return s / (b - a + 1);
    };
    const spread = avg(0, 3, 9) - avg(0, -9, -3);
    const shoulder = avg(1, 0, 3) - avg(1, -9, -3);
    const underside = avg(2, -3, 0) - avg(2, 3, 9);
    const contact = Math.sqrt(avg(3, 0, 2) * avg(4, -2, 0));
    choices.push({ t: i / n, x: [spread, shoulder, underside, contact] });
  }
  return choices;
}
