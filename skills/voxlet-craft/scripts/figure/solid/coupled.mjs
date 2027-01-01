// Three fields on a shared axial lattice. Each observation touches two
// stations, each contact at most four. Solve small bounded normal equations
// on the authoring side, then score the engine's actual nonlinear mapping.
import { interfaces } from '../contacts.mjs';
import { onArm } from './limbs.mjs';
import { sharedIndex } from './contacts.mjs';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function system(size) {
  const lhs = Array.from({ length: size }, () => new Float64Array(size));
  const rhs = new Float64Array(size);
  function row(terms, target, weight) {
    for (const [i, a] of terms) {
      rhs[i] += weight * a * target;
      for (const [j, b] of terms) lhs[i][j] += weight * a * b;
    }
  }
  function solve(values, project) {
    for (let pass = 0; pass < 160; ++pass) {
      let change = 0;
      for (let k = 0; k < size; k++) {
        const i = pass % 2 ? size-k-1 : k;
        let r = rhs[i];
        for (let j = 0; j < size; j++) if (j !== i) r -= lhs[i][j]*values[j];
        const next = project(i, r/lhs[i][i], values);
        change = Math.max(change, Math.abs(next-values[i]));
        values[i] = next;
      }
      if (change < 1e-8) break;
    }
    return values;
  }
  return { row, solve };
}

export function coupled(data, m, heads, params, head, contacts, armIds) {
  const steps = params.steps ?? 5;
  const stride = 2*steps + 1;
  const { high, height, center_x, center_y } = m.extent;
  const h = m.head_end, foot = 1 - params.hold;
  const ratio = 1 / (h * heads), trunk = (foot - 1/heads)/(foot - h);
  if (!(trunk > 0 && h < foot)) throw Error('No room for the protected stance');
  const at = Array.from({ length: stride }, (_, i) => i <= steps
    ? i*h/steps : h + (foot-h)*(i-steps)/steps);
  const u = p => (high - p.pos[2])/height;
  const group = p => head.has(p.id) ? 0 : (armIds?.has(p.id) || onArm(p, data.parts)) ? 1 : 2;
  const groups = [0,1,2].map(i => ({ points: data.points.filter(p => group(p) === i) }));
  const seams = interfaces(groups);
  const size = groups.length * stride;
  const axial = t => t <= h ? t*ratio : 1/heads + (t-h)*trunk;
  const extent = data.points.length / size;

  function axis(k) {
    const vertical = k === 2;
    const offset = p => (p.pos[k] - (k ? center_y : center_x))/height;
    const { row, solve } = system(size);
    const start = Array.from({ length: size }, (_, i) => vertical ? axial(at[i%stride]) : 0);
    function basis(g, t, sign = 1) {
      let i = 0;
      while (i < stride-2 && at[i+1] < t) ++i;
      const x = clamp((t-at[i])/(at[i+1]-at[i]), 0, 1);
      const w = vertical ? x : x*x*(3-2*x);
      const index = g*stride+i;
      return [[index, sign*(1-w)], [index+1, sign*w]];
    }
    for (let i = 0; i < size; ++i) {
      const weight = extent * params.smoothness;
      row([[i,1]], start[i], weight*.005);
      if (i%stride) row([[i,1],[i-1,-1]], start[i]-start[i-1], weight);
    }
    for (const p of data.points) {
      const t = u(p), g = group(p);
      if (t >= foot) continue;
      const goal = vertical ? (g === 0 ? t*ratio : g === 1 ? t + h*(ratio-1) : axial(t)) :
        (g === 0 ? 1 : 0);
      const mass = g === 0 ? params.head_weight : g === 1 ? params.arm_weight : 1;
      row(basis(g, t), goal, mass * (vertical ? 1 : (offset(p)/.15)**2));
    }
    // Equal coordinates at the shared height preserve the original seam.
    // Give pairs known to share a source vertex a stronger coupling.
    for (const { a, b, edges } of seams) for (const [p, q] of edges) {
      const t = (u(p)+u(q))/2;
      if (t >= foot) continue;
      const leverage = vertical ? 1 : ((offset(p)+offset(q))/.30)**2;
      const overhang = params.preserve_head && (a === '0' || b === '0') && t > h;
      const fade = overhang ? 1 / (1 + ((t-h)/.036)**4) : 1;
      const stiffness = sharedIndex(p,q) ? 3 : fade;
      row([...basis(+a, t), ...basis(+b, t, -1)], 0, stiffness*params.contact*leverage);
      // The two nearest samples often have different heights. Agreement
      // at their midpoint alone does not preserve the actual gap. Preserve
      // the rest vector at the two actual heights when contact has failed.
      if (params.anchor) {
        const A = vertical ? 1 : offset(p)/.15, B = vertical ? 1 : offset(q)/.15;
        row([...basis(+a,u(p),A),...basis(+b,u(q),-B)],
          vertical ? u(p)-u(q) : 0, stiffness*params.anchor);
      }
    }
    // Preserve local vertical distances at original contact bands, including
    // pairs that share a field (e.g. jacket and trousers). Allocate more
    // of the required length to bands with fewer such constraints.
    if (params.support && vertical) {
      for (const { edges } of contacts) for (const [p, q] of edges) {
        const t = (u(p)+u(q))/2;
        if (t <= h || t >= foot) continue;
        const a = group(p), b = group(q);
        const weight = params.support*(sharedIndex(p,q) ? 2 : 1);
        const dt = Math.min(.35*(foot-h)/steps, foot-t, t-h);
        for (const g of a === b ? [a] : [a,b]) {
          const slope = g === 0 ? ratio : 1;
          row([...basis(g,t+dt), ...basis(g,t-dt,-1)], 2*dt*slope, weight);
        }
        if (a !== b) row([...basis(a,t), ...basis(b,t,-1)], 0, weight*.25);
      }
    }
    const lo = .50 * Math.min(1, ratio, trunk), hi = 1.5 * Math.max(1, ratio, trunk);
    return solve(start, (i, x, v) => {
      const j = i%stride;
      if (params.preserve_head && i < stride) return vertical ? at[j]*ratio : 1;
      if (!vertical) return j === stride-1 ? 0 : clamp(x, 0, 1);
      if (j === 0 || j === steps || j === stride-1) return axial(at[j]);
      const left = at[j]-at[j-1], right = at[j+1]-at[j];
      return clamp(x, Math.max(v[i-1]+lo*left, v[i+1]-hi*right),
        Math.min(v[i-1]+hi*left, v[i+1]-lo*right));
    });
  }
  const [width, depth, down] = [0,1,2].map(axis);
  return groups.map((_, g) => {
    if (g === 0 && params.preserve_head) return [-1, 0, 1, 2].map((t,i) => ({
      id: 'similarity_' + i, at: t, to: t*ratio, width: [1, ratio], depth: [1, ratio],
    }));
    const pins = at.map((t, i) => {
      const j = g*stride+i;
      return { id: 'band_' + i, at: t, to: down[j],
        width: [1, 1+width[j]*(ratio-1)], depth: [1, 1+depth[j]*(ratio-1)] };
    });
    return [{ ...pins[0], id: 'before', at: -at[1], to: -pins[1].to },
      ...pins, { id: 'sole', at: 1, to: 1, rigid_from_previous: true }];
  });
}
