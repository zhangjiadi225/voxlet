// Estimate bilateral limb subtrees from source samples carrying an actual
// majority joint. No labels or actor-specific data enter this decision.
export function branches(points, gltf, { high, height }) {
  const labels = new Map(), grips = new Map();
  const roots = new Map();
  const result = { labels, grips, roots, arms: [], feet: [] };
  if (!(height > 0) || !points.some(p => p.joint != null)) return result;
  const u = p => (high - p.pos[2]) / height;
  const top = points.filter(p => u(p) < .28).map(p => p.pos[0]).sort((a,b) => a-b);
  if (top.length < 20) return result;
  const trim = Math.floor(top.length * .05);
  const mid = (top[trim]+top[top.length-1-trim])/2;
  const x = p => (p.pos[0]-mid)/height;
  const tree = new Map();
  for (const { joints } of gltf.skins ?? []) for (const id of joints)
    tree.set(id, { id, children: [], own: [] });
  for (const p of points) tree.get(p.joint)?.own.push(p);
  const queue = [];
  for (const node of tree.values()) {
    for (const id of gltf.nodes[node.id]?.children ?? []) {
      const child = tree.get(id);
      if (!child) continue;
      if (child.parent) return result;
      child.parent = node;
      node.children.push(child);
    }
    node.pending = node.children.length;
    if (!node.pending) queue.push(node);
  }
  // Summarize each active subtree, including unweighted helpers, bottom up.
  // Ignore cycles and ambiguous parents rather than guessing a traversal.
  for (const b of queue) {
    const active = b.children.filter(c => c.count);
    b.start = active.reduce((v, c) => Math.min(v, c.start), Math.min(...b.own.map(u)));
    b.end = active.reduce((v, c) => Math.max(v, c.end), Math.max(...b.own.map(u)));
    b.count = b.own.length + active.reduce((s,c) => s + c.count, 0);
    // Keep the proximal center independent of a distal carried object.
    b.core = b.own.length >= 3 ? b : active.length === 1 ? active[0].core : null;
    b.at = b.own.length ? b.own.reduce((s,p) => s+x(p), 0)/b.own.length : 0;
    b.reach = active.reduce((v,c) => Math.max(v,c.reach), Math.abs(b.at));
    b.level = b.own.length ? b.own.reduce((s,p) => s+u(p), 0)/b.own.length : 0;
    b.sole = b.own.filter(p => u(p) >= .98 && p.normal?.[2] < -.55).length;
    if (b.parent && --b.parent.pending === 0) queue.push(b.parent);
  }
  if (queue.length !== tree.size) return result;
  const opposite = (a,b) => a.at*b.at < 0 && Math.abs(a.at+b.at) < .06 &&
    Math.abs(a.level-b.level) < .055;
  const pair = list => list.length === 2 && opposite(list[0].core, list[1].core);
  const collect = (arr, map, role) => {
    const stack = arr.slice();
    for (const n of stack) {
      map.set(n.id, role);
      for (const child of n.children) stack.push(child);
    }
  };
  const candidates = [];
  for (const root of tree.values()) {
    if (!root.children.some(b => b.start < .14 && b.count > points.length*.035)) continue;
    const sides = root.children.filter(b => b.core && b.count >= 12 &&
      b.start > .16 && b.end < .93 && b.reach > .125 &&
      b.core.level < .8 && Math.abs(b.core.at) > .012);
    if (pair(sides)) candidates.push(sides);
  }
  if (candidates.length === 1) {
    const sides = candidates[0];
    collect(sides, labels, 'arm');
    for (const arm of sides) {
      collect([arm], roots, arm.id);
      let end = arm;
      while (end.children.length === 1) end = end.children[0];
      let hand = [];
      if (end.children.length >= 2) {
        const span = Math.max(...[0,1,2].map(k =>
          Math.max(...end.own.map(p=>p.pos[k]))-Math.min(...end.own.map(p=>p.pos[k]))))/height;
        // A long branch immediately before the digits can be a forearm.
        hand = end !== arm && span > .11 ? end.children : [end];
      } else if (end !== arm && end.own.length >= 3) {
        hand = [end];
      }
      if (hand.length) collect(hand, grips, end.id);
      result.arms.push({ root: arm.id, distal: hand.map(q => q.id), count: arm.count });
    }
  }
  // A low shin is not a distinct shoe. Require downward-facing contact
  // samples on each side and retain any toes on the same subtree.
  const grounded = queue.filter(b => b.sole >= 2 && b.start >= .84 && b.core && b.count >= 6);
  const soles = new Set(grounded);
  const feet = grounded.filter(b => !soles.has(b.parent));
  if (pair(feet)) {
    collect(feet, labels, 'foot');
    result.feet = feet.map(b => ({ root: b.id, count: b.count, sole: b.sole }));
  }
  return result;
}
