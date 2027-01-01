// A detached glove can follow its branch as a unit. For a connected wrist,
// compare the same source disc pairs on the current and proposed drafts.
// The usual nearest-neighbour test alone can miss a sliding interface.
import { sharedIndex } from './contacts.mjs';
import { registerHands } from './limbs.mjs';

function indexed(group, other) {
  if (group.some(p => !p.triangle) || other.some(p => !p.triangle)) return true;
  const keys = p => p.triangle.vertices.map(i => p.part + '/' + p.triangle.positions + '/' + i);
  const refs = new Set(group.flatMap(keys));
  return other.some(p => keys(p).some(v => refs.has(v)));
}

const gap = (a, b) => Math.hypot(a.pos[0]-b.pos[0], a.pos[1]-b.pos[1], a.pos[2]-b.pos[2])-a.radius-b.radius;

// Dampen a failed rigid fit using the measured overshoot. Only trial
// scores can accept the damped fit. An isolated branch may not gain contact.
export function dampWrist(plan, check) {
  if (check.safe) return plan;
  if (check.contacts === 0) return null;
  const stress = Math.max(check.shared_gap/.01, check.extra_opened/(.05*check.contacts),
    check.extra_added/(.10*check.contacts));
  return { ...plan, params: { ...plan.params, strength: .8/stress } };
}

// Sweep the original or moved vertical intervals. Compare *all* overlapping
// pairs, not the nearest center in each direction used in the global audit.
function touching(members, other, out) {
  const point = p => out ? out.byId.get(p.id) : p;
  const rest = other.map(point).sort((a,b) => a.pos[2]-b.pos[2]);
  const radius = rest.reduce((v,p) => Math.max(v, p.radius), 0);
  const group = members.map(point).sort((a,b) => a.pos[2]-b.pos[2]);
  const reach = radius + group.reduce((v,p) => Math.max(v, p.radius), 0);
  const hits = new Map();
  let lo = 0;
  for (const p of group) {
    while (lo < rest.length && rest[lo].pos[2] < p.pos[2]-reach) ++lo;
    for (let i = lo; i < rest.length && rest[i].pos[2] <= p.pos[2]+reach; ++i) {
      const q = rest[i];
      const r = p.radius+q.radius;
      if (Math.abs(p.pos[0]-q.pos[0]) <= r && Math.abs(p.pos[1]-q.pos[1]) <= r && gap(p,q) <= 0)
        hits.set(p.id + '/' + q.id, [p.id, q.id]);
    }
  }
  return hits;
}

export function wristPlans(data, arm, out, box, ratio) {
  const arms = new Set(arm);
  const detached = new Set(), plans = [];
  function propose(key, id, fit) {
    const group = [], rest = [];
    for (const p of data.points) (p[key] === id ? group : rest).push(p);
    if (group.length < 3 || !group.every(p => arms.has(p) && !detached.has(p.armRoot))) return;
    const floating = key === 'armRoot';
    if (floating && indexed(group, rest)) return;
    const source = touching(group, rest);
    if (floating !== (source.size === 0)) return;
    const before = touching(group, rest, out);
    if (floating) {
      if (before.size) return;
      detached.add(id);
      // Preserve absolute size and move the centroid by the measured shift.
      const d = [0,0,0];
      for (const p of group) for (let k=0; k<3; k++)
        d[k] += (out.byId.get(p.id).pos[k]-p.pos[k]) / (box.height*group.length);
      fit = { scale: 1, offset: [d[0],-d[2],-d[1]] };
    }
    const absent = (a, b) => {
      let count = 0;
      for (const name of a.keys()) if (!b.has(name)) ++count;
      return count;
    };
    const opened = absent(source, before), added = absent(before, source);
    const verify = trial => {
      const after = touching(group, rest, trial);
      let shared_gap = 0;
      for (const [a,b] of source.values()) if (sharedIndex(data.byId.get(a),data.byId.get(b))) {
        shared_gap = Math.max(shared_gap, gap(trial.byId.get(a),trial.byId.get(b))/box.height);
      }
      const extra_opened = absent(source, after)-opened;
      const extra_added = absent(after, source)-added;
      const safe = shared_gap <= .01 && extra_opened <= .05*source.size && extra_added <= .10*source.size;
      return { key, id, contacts: source.size, shared_gap, extra_opened, extra_added, safe };
    };
    plans.push({ params: { key, id, ...fit, count: group.length }, verify });
  }
  for (const root of new Set(arm.map(p => p.armRoot))) if (root != null) propose('armRoot',root);
  for (const fit of registerHands(arm, out, box, ratio)) propose('grip',fit.id,fit);
  return plans;
}
