// Fit an orientation-preserving, axis-aligned similarity, not a scale on
// each axis. This keeps a held object in the same frame as the arm.
import { interfaces } from '../contacts.mjs';

export const onArm = (p, parts) => (p.skin ?? parts[p.part].attachment ?? parts[p.part].label) === 'arm';

function fit(points, out, { high, center_x, center_y, height }, limits) {
  const local = ([x, y, z]) => [(x-center_x)/height, (high-z)/height, (center_y-y)/height];
  const source = points.map(p => local(p.pos));
  const next = points.map(p => local(out.byId.get(p.id).pos));
  const center = rows => [0, 1, 2].map(k => rows.reduce((s, p) => s+p[k], 0)/rows.length);
  const a = center(source), b = center(next);
  let variance = 0, cov = 0;
  for (const [i, p] of source.entries()) for (let k = 0; k < 3; k++) {
    variance += (p[k]-a[k])**2;
    cov += (p[k]-a[k])*(next[i][k]-b[k]);
  }
  // A single contact cannot identify a scale. Translate it instead.
  const s = variance > 1e-12 ? cov/variance : 1;
  const scale = limits ? Math.max(Math.min(...limits), Math.min(Math.max(...limits), s)) : s;
  const offset = b.map((q, k) => q-scale*a[k]);
  const residual = source.reduce((sum, p, i) =>
    sum + p.reduce((d, v, k) => d + (scale*v+offset[k]-next[i][k])**2, 0), 0);
  return { count: points.length, scale, offset, rms: Math.sqrt(residual/source.length) };
}

export function armShape(arm, out, extent) {
  return arm.length ? fit(arm, out, extent) : null;
}

// A long object may be part of the hand's skin group. Register the new
// similarity at the contact with the forearm, not at the end of the object.
export function grips(arm) {
  const sets = new Map();
  for (const p of arm) if (p.grip !== undefined) {
    if (!sets.has(p.grip)) sets.set(p.grip, []);
    sets.get(p.grip).push(p);
  }
  return [...sets].filter(([, points]) => points.length >= 3);
}

export function registerHands(arm, out, extent, ratio) {
  return grips(arm).flatMap(([id, hand]) => {
    const rest = arm.filter(p => p.grip !== id);
    const seams = interfaces({ hand: { points: hand }, forearm: { points: rest } });
    const supports = new Set();
    for (const seam of seams) for (const [p, q] of seam.edges)
      supports.add(seam.a === 'hand' ? p : q);
    if (supports.size < 3) return [];
    const { scale } = fit(hand, out, extent, [1, ratio]);
    return [{ id, ...fit([...supports], out, extent, [scale,scale]) }];
  });
}

export function armStations({ scale, offset: [x, down, front], strength }, base) {
  // A convex combination of ordered axial pins stays ordered. For a soft
  // correction use exactly the knots of the parent field, including the
  // shoulder transition, then recheck the engine's nonlinear interpolation.
  if (base) return base.map(({ id, at, to, scale: [w,d] }) => {
    const blend = (a,b) => a + strength*(b-a);
    return { id, at, to: blend(to ?? at, down + at*scale),
      width: [1,blend(w,scale)], depth: [1,blend(d,scale)], shift: [strength*x, strength*front] };
  });
  return [-1, 0, 1, 2].map((at, i) => ({ id: 'support_' + i,
    at, to: down + at*scale, width: [1, scale], depth: [1, scale], shift: [x, front] }));
}
