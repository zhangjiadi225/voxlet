// Measure a prospective iris against a FIXED stencil by intersecting
// continuous row rectangles. No image is synthesized, sampled or written.
// This cheap binary approximation proposes one candidate. The engine then
// computes actual subpixel filtering and alpha-weighted visibility.
import { index } from '../rows.mjs';

export function coverage(ink, mask, [cx, cy], { sx, sy, dx, dy }) {
  let total = 0, visible = 0, mx = 0, my = 0;
  for (const [row, spans] of ink) {
    const top = cy + (row-cy)*sy + dy;
    const bottom = top+sy;
    for (const [a, b] of spans) {
      const left = cx + (a-cx)*sx + dx;
      const right = left+(b-a)*sx;
      total += (right-left)*sy;
      for (let y = Math.floor(top); y < bottom; y++) {
        const lo = Math.max(y, top), hi = Math.min(y+1, bottom);
        for (const [l, r] of mask.get(y) ?? []) {
          const x0 = Math.max(left, l), x1 = Math.min(right, r);
          if (x0 >= x1) continue;
          const area = (hi-lo)*(x1-x0);
          visible += area;
          mx += area*(x0+x1)/2;
          my += area*(lo+hi)/2;
        }
      }
    }
  }
  if (!visible) return null;
  return { visible, retained: visible/total, x: mx/visible, y: my/visible };
}

export function proposal(iris, socket, origin, gap, goal) {
  const ink = index(iris.source.rows, iris.canvas, 'spans_at_min');
  const mask = index(socket.source.rows, socket.canvas, 'spans_at_min');
  const before = coverage(ink, mask, origin, { sx: 1, sy: 1, dx: 0, dy: 0 });
  if (!before) return null;
  function evaluate(p) {
    if (Math.min(p.sx,p.sy) < .80 || Math.max(p.sx,p.sy) > 1.23 ||
        Math.hypot(p.dx, p.dy) > gap*.022 || Math.abs(Math.log(p.sx/p.sy)) > .115) return Infinity;
    const after = coverage(ink, mask, origin, p);
    if (!after) return Infinity;
    const cut = Math.max(0, before.retained-after.retained);
    const move = Math.hypot(before.x-after.x, before.y-after.y)/gap;
    if (move > .038 || cut > .15) return Infinity;
    return Math.abs(Math.sqrt(after.visible/before.visible)-goal) +
      .08*cut + .17*move + .023*Math.abs(Math.log(p.sx/p.sy)) + .06*Math.hypot(p.dx,p.dy)/gap;
  }
  // Use the same start for both directions and all four variables at each
  // step, then refine. Offsets are relative to the original fixation point.
  let best = null, loss = Infinity;
  for (const r of [1, goal, 1+1.6*(goal-1)]) {
    let p = { sx: r, sy: r, dx: 0, dy: 0 };
    let energy = evaluate(p);
    for (const step of [.08, .04, .02, .01, .005]) {
      const start = p;
      for (const [a,b] of [[-1,0],[1,0],[0,1],[0,-1],[1,1],[-1,-1],[.5,-.5],[-.5,.5],[0,0]]) {
        for (const [u,v] of [[0,0],[1,0],[-1,0],[0,1],[0,-1]]) {
          const q = { sx: start.sx+a*step, sy: start.sy+b*step,
            dx: start.dx+u*step*gap*.20, dy: start.dy+v*step*gap*.20 };
          const value = evaluate(q);
          if (value < energy) { p=q; energy=value; }
        }
      }
    }
    if (energy < loss) { best = p; loss = energy; }
  }
  return best;
}
