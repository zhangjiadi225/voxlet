// Minimize the conformal residual [(u_x - v_y)^2 + (v_x + u_y)^2]
// and a weak strain penalty over triangles, eliminating locked coordinates.
// A positive-definite system couples both displacement coordinates.
// Solve it with diagonally preconditioned conjugate gradients.
function quadratic(size) {
  const b = new Float64Array(size),
    rows = Array.from({ length: size }, () => new Map());
  function add(terms, value, weight) {
    for (const [i, a] of terms) {
      b[i] += weight * a * value;
      for (const [j, c] of terms) rows[i].set(j, (rows[i].get(j) ?? 0) + weight * a * c);
    }
  }
  function solve() {
    const x = new Float64Array(size);
    const matrix = rows.map((r) => [...r]);
    const p = new Float64Array(size),
      ap = new Float64Array(size);
    const diag = rows.map((r, i) => 1 / r.get(i));
    const dot = (a, c) => {
      let n = 0;
      for (let i = 0; i < size; i++) n += a[i] * c[i];
      return n;
    };
    const bound = dot(b, b) * 1e-14;
    let last = 0;
    for (let k = 0; k <= size; k++) {
      if (dot(b, b) <= bound) return x;
      const norm = b.reduce((v, n, i) => v + diag[i] * n * n, 0);
      const beta = last ? norm / last : 0;
      for (let i = 0; i < size; i++) p[i] = diag[i] * b[i] + beta * p[i];
      for (let i = 0; i < size; i++) {
        let sum = 0;
        for (const [j, a] of matrix[i]) sum += a * p[j];
        ap[i] = sum;
      }
      const alpha = norm / dot(p, ap);
      for (let i = 0; i < size; i++) {
        x[i] += alpha * p[i];
        b[i] -= alpha * ap[i];
      }
      last = norm;
    }
    return null;
  }
  return { add, solve };
}

export function relax({ positions, triangles, handles }, pressure, stiffness, shear, prior) {
  const fixed = new Set(handles.map((h) => h.vertex)),
    slot = new Map();
  const target = positions.map(([x, y], i) => {
    if (!fixed.has(i)) slot.set(i, slot.size * 2);
    return [x, y];
  });
  for (const h of handles) target[h.vertex] = h.target;
  const { add, solve } = quadratic(2 * slot.size);
  for (const [i, [p, q, r]] of triangles.entries()) {
    if (fixed.has(p) && fixed.has(q) && fixed.has(r)) continue;
    const [x, y] = positions[p],
      [u, v] = positions[q],
      [l, t] = positions[r];
    const det = (u - x) * (t - y) - (v - y) * (l - x);
    const gx = [
      [p, (v - t) / det],
      [q, (t - y) / det],
      [r, (y - v) / det],
    ];
    const gy = [
      [p, (l - u) / det],
      [q, (x - l) / det],
      [r, (u - x) / det],
    ];
    const { coverage, priority, lock = 0, scale, hold } = pressure[i];
    const salience = stiffness * priority;
    const area = det * 0.5;
    function term(axes, weight, offset = 0) {
      const terms = [];
      let value = offset;
      for (const [gradient, axis, sign] of axes)
        for (const [j, a] of gradient) {
          if (fixed.has(j)) value -= sign * a * (target[j][axis] - positions[j][axis]);
          else terms.push([slot.get(j) + axis, sign * a]);
        }
      add(terms, value, area * weight);
    }
    const importance = 0.08 + coverage * 0.5 + salience + lock;
    term(
      [
        [gx, 0, 1],
        [gy, 1, -1],
      ],
      importance,
    );
    term(
      [
        [gy, 0, 1],
        [gx, 1, 1],
      ],
      importance,
    );
    if (lock) {
      term([[gx, 0, 1]], lock * hold, scale - 1);
      term([[gy, 1, 1]], lock * hold, scale - 1);
      term([[gy, 0, 1]], lock * hold);
      term([[gx, 1, 1]], lock * hold);
    }
    // Suppress shear in striped garments. Keep transparent gaps cheaper
    // to move than artwork, with positive stiffness to avoid singular rows.
    const mass = 0.36 + 0.6 * coverage + 0.35 * salience;
    term([[gx, 1, 1]], shear * 0.35);
    term([[gy, 0, 1]], shear * 0.5);
    for (let axis = 0; axis < 2; axis++) for (const g of [gx, gy]) term([[g, axis, 1]], mass);
    for (const j of [p, q, r]) if (!fixed.has(j)) add([[slot.get(j), 1]], 0, shear * 0.011 * coverage);
  }
  const { stroke: lineWeight, lines: strokes } = prior ?? {};
  // Penalize non-affine motion along long straight strokes. A line may turn
  // or change length. Its image should not bow when the torso is stretched.
  function barycentric(x, y) {
    for (const [p, q, r] of triangles) {
      const [a, b] = positions[p],
        [u, v] = positions[q],
        [l, t] = positions[r];
      const det = (u - a) * (t - b) - (l - a) * (v - b);
      const m = ((x - a) * (t - b) - (y - b) * (l - a)) / det;
      const n = ((u - a) * (y - b) - (x - a) * (v - b)) / det;
      if (Math.min(m, n, 1 - m - n) >= -1e-8)
        return [
          [p, 1 - m - n],
          [q, m],
          [r, n],
        ];
    }
    throw Error('Stroke outside source');
  }
  // The row lives in displacement space. Eliminate pinned coordinates
  // before adding its projection onto the selected direction.
  const horizontal = [1,0], vertical = [0,1];
  function relation(rows, direction, strength) {
    let value = 0;
    const terms = [];
    for (const [row, weight] of rows) for (const [j,c] of row) {
      for (const axis of [0,1]){
        const a = weight*c*direction[axis];
        if (!a) continue;
        if(fixed.has(j))value -= a*(target[j][axis]-positions[j][axis]);
        else terms.push([slot.get(j)+axis,a]);
      }
    }
    add(terms, value, strength);
  }
  function stroke([[x,y],[u,v]],steps,strength,across) {
    const first = barycentric(x,y), last = barycentric(u,v);
    // Above the jaw the direction is already fixed by the upper rigid
    // frame. Constrain the normal but let the length follow the hand.
    const length = Math.hypot(v-y,u-x);
    const normal = [(v-y)/length, (x-u)/length];
    for(let k=1;k<=(across?steps:steps-1);k++){
      const f=k/steps;
      const point=barycentric((1-f)*x+f*u,(1-f)*y+f*v);
      if(across) relation([[point,1],[first,-1]],normal,strength);
      else for(const axis of [horizontal,vertical])
        relation([[point,1],[first,f-1],[last,-f]],axis,strength);
    }
  }
  if(lineWeight) for(const pair of strokes)stroke(pair,6,lineWeight,false);
  for(const pair of prior?.carried ?? [])stroke(pair,12,lineWeight*4,pair[0][1]<prior.jaw);
  // Repeated marks keep their offsets. A transverse band can change
  // width while preserving its original vertical thickness and slope.
  for (const { kind, points } of prior?.ties ?? []) {
    const [ref, ...rest] = points.map(([x, y]) => barycentric(x, y));
    for (const other of rest) {
      const row = [[ref, 1], [other, -1]];
      relation(row, vertical, kind === 'pair' ? 3200 : 800);
      if (kind === 'pair') relation(row, horizontal, 3200);
    }
  }

  if (prior?.stability) {
    const { cols, center, ratio, offset, stability } = prior;
    const numRows = positions.length / cols;
    // Keep the surrounding cloth close to a smooth trunk displacement.
    for (const [k, index] of slot) {
      const t = (Math.floor(k / cols) - 1) / (numRows - 3);
      const dx = (positions[k][0] - center) * (ratio - 1) * (1 - t) ** 1.35;
      add([[index, 1]], dx, stability * 0.45);
      add([[index + 1, 1]], offset * (1 - t), stability);
    }
  }
  const x = solve();
  if (!x) return null;
  for (const [i, k] of slot) {
    target[i][0] += x[k];
    target[i][1] += x[k + 1];
  }
  return target.map((p, i) => ({ vertex: i, target: p }));
}
