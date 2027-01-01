// Group the source triangles before any draft, within each ordinary glTF
// primitive. Exact coordinate matches reconnect UV seams. Sharing just a
// corner is insufficient. A group is a geometric cue, not a rigid joint.
import { reader } from './glb.mjs';
import { nearby } from '../contacts.mjs';

export function components(glb, primitive) {
  const { attributes, indices } = primitive;
  const pos = reader(glb, attributes?.POSITION, 'VEC3', [5126]);
  const index = indices == null ? (i) => i : reader(glb, indices, 'SCALAR', [5121, 5123, 5125]);
  if (!pos || !index || (primitive.mode ?? 4) !== 4 || primitive.extensions?.KHR_draco_mesh_compression)
    return null;
  const { accessors } = glb.gltf;
  const count = accessors[indices ?? attributes.POSITION].count / 3;
  if (!Number.isSafeInteger(count)) return null;
  // This optional cue stores up to three distinct edges per triangle.
  // Avoid a multi-million-entry string table for dense render meshes.
  if (count > 250_000) return null;

  const parent = new Int32Array(count).fill(-1);
  const weld = new Map(),
    vertex = new Map(),
    edges = new Map();
  function find(i) {
    let root = i;
    while (parent[root] >= 0) root = parent[root];
    while (i !== root) {
      const next = parent[i];
      parent[i] = root;
      i = next;
    }
    return root;
  }
  function join(i, j) {
    i = find(i);
    j = find(j);
    if (i === j) return;
    if (parent[i] > parent[j]) [i, j] = [j, i];
    parent[i] += parent[j];
    parent[j] = i;
  }
  for (let t = 0; t < count; t++) {
    const points = [];
    for (let k = 0; k < 3; k++) {
      const v = index(3 * t + k);
      if (!vertex.has(v)) {
        const position = [pos(v, 0), pos(v, 1), pos(v, 2)];
        if (!position.every(Number.isFinite)) return null;
        const key = position.join(',');
        if (!weld.has(key)) weld.set(key, weld.size);
        vertex.set(v, weld.get(key));
      }
      points.push(vertex.get(v));
    }
    for (let k = 0; k < 3; k++) {
      const a = points[k],
        b = points[(k + 1) % 3];
      if (a === b) continue;
      const key = a < b ? a + '/' + b : b + '/' + a;
      const first = edges.get(key);
      if (first === undefined) edges.set(key, t);
      else join(t, first);
    }
  }
  return Int32Array.from(parent, (_, i) => find(i));
}

export function islands(glb, parts) {
  const result = [],
    cache = new Map();
  for (const [part, { index, points }] of Object.entries(parts)) {
    const mesh = glb.gltf.nodes[index].mesh;
    const primitives = glb.gltf.meshes[mesh].primitives;
    const groups = primitives.map(() => new Map());
    for (const p of Object.values(points)) {
      const [, n, m, i, t] = /^n(\d+)_m(\d+)_p(\d+)_t(\d+)_/.exec(p.id) ?? [];
      if (+n !== index || +m !== mesh || !groups[i]) throw Error('Invalid surface triangle identity');
      const prim = primitives[i];
      if (!cache.has(prim)) cache.set(prim, components(glb, prim));
      const labels = cache.get(prim);
      if (!labels) continue;
      const root = labels[t];
      if (root == null) throw Error('Surface sample refers to an absent triangle');
      if (!groups[i].has(root)) {
        const component = { part, primitive: +i, root, points: [] };
        groups[i].set(root, component);
        result.push(component);
      }
      groups[i].get(root).points.push(p);
    }
  }
  return result;
}

// Optional co-motion only. Do not move the detected jaw or reassign a
// hand to a hat just because the two share the same range of heights.
export function attachedIslands(data, m, head) {
  const kind = m.evidence.source;
  if (!data.islands?.length || !['mesh_cluster', 'joint_cluster', 'named_weights'].includes(kind)) return [];
  const { high, height, center_x } = m.extent;
  const u = (p) => (high - p.pos[2]) / height;
  const h = m.head_end;
  const extra = [];
  const contact = kind === 'mesh_cluster' && nearby(data.points.filter((p) => head.has(p.id)));
  for (const { points, part } of data.islands) {
    if (points.length < 3 || points.every((p) => head.has(p.id))) continue;
    const top = Math.min(...points.map(u)),
      bottom = Math.max(...points.map(u));
    if (
      top > h - 0.02 ||
      bottom > 0.84 ||
      bottom - top > 0.52 ||
      points.some((p) => p.skin && p.skin !== 'head' && p.skin !== 'face')
    )
      continue;
    const inside = points.filter((p) => head.has(p.id)).length;
    if (kind === 'mesh_cluster') {
      const { label, attachment } = data.parts[part];
      if (
        attachment ||
        (label && !['head', 'face'].includes(label)) ||
        bottom > h + 0.005 ||
        points.some((p) => p.joint != null || Math.abs(p.pos[0] - center_x) > 0.33 * height) ||
        points.filter((p) => contact(p)).length < 3
      )
        continue;
    } else {
      // A compact separate surface carrying both head and trunk weights
      // may be a hanging attachment. Never extend this to a full torso.
      if (
        inside < 0.35 * points.length ||
        top > h - 0.075 ||
        bottom > h + 0.24 ||
        points.some((p) => Math.abs(p.pos[0] - center_x) > 0.25 * height)
      )
        continue;
    }
    extra.push(points);
  }
  return extra;
}
