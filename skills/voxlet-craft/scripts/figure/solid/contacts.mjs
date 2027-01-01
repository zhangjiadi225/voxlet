// Distinguish local mesh support from mere proximity, such as hair over
// a garment. Shared *indices* are positive evidence. UV seams, duplicated
// vertices and different meshes can hide adjacency, so absence is unknown.
import { stats } from '../contacts.mjs';

export function sharedIndex(a, b) {
  return !!a.triangle && !!b.triangle && a.part === b.part &&
    a.triangle.positions === b.triangle.positions &&
    a.triangle.vertices.some(i => b.triangle.vertices.includes(i));
}

export function separation(seams, out, height) {
  const gap = [], slide = [], normal = [];
  let worst, confirmed = 0;
  for (const { edges } of seams) for (const [p, q] of edges) {
    const a = out.byId.get(p.id), b = out.byId.get(q.id);
    const d = b.pos.map((x, i) => x-a.pos[i]);
    const change = d.map((x,i) => (x-(q.pos[i]-p.pos[i]))/height);
    const length = Math.hypot(...d);
    const along = change.reduce((n, x, i) => n + x*p.normal[i], 0);
    const tangent = Math.sqrt(Math.max(0, Math.hypot(...change)**2 - along**2));
    const indexed = sharedIndex(p,q);
    if (indexed) {
      const opening = Math.max(0, length-a.radius-b.radius)/height;
      gap.push(opening);
      if (opening > .01) ++confirmed;
      if (!worst || opening > worst.opening) worst = { a:p.id, b:q.id, opening };
    } else {
      slide.push(tangent);
      normal.push(Math.abs(along));
    }
  }
  return { shared_vertex:gap.length ? { ...stats(gap), over_one_percent:confirmed, worst } : null,
    unconfirmed:slide.length ? { tangential:stats(slide), normal:stats(normal) } : null };
}
