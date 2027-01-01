// Use the CLI's active-scene inventory, not file names or mesh ordinals.
// These optional glTF attributes provide independent semantic evidence. The
// renderer and all actual point coordinates still come from Voxlet.
import { readFileSync } from 'node:fs';

export function readGlb(file) {
  const data = readFileSync(file);
  if (data.length < 20 || data.toString('ascii', 0, 4) !== 'glTF' ||
      data.readUInt32LE(4) !== 2 || data.readUInt32LE(8) !== data.length ||
      data.readUInt32LE(16) !== 0x4e4f534a) throw Error('Expected a GLB 2.0 file');
  const end = 20 + data.readUInt32LE(12);
  const gltf = JSON.parse(data.toString('utf8', 20, end));
  const bin = end + 8 <= data.length && data.readUInt32LE(end + 4) === 0x004e4942
    ? data.subarray(end + 8, end + 8 + data.readUInt32LE(end)) : null;
  return { gltf, bin };
}

export function binding(gltf, index, name) {
  const node = gltf.nodes[index];
  const label = role(name ?? node.name) ?? role(gltf.meshes?.[node.mesh]?.name);
  if (node.skin != null) return { label };
  // A mesh without its own skin can be a rigid child of a joint. A second
  // object of the same role can be the other limb or part of a headdress.
  const parent = gltf.nodes.findIndex(n => n.children?.includes(index));
  if (parent < 0 || !gltf.skins?.some(s => s.joints?.includes(parent))) return { label };
  const joint = gltf.nodes[parent].name;
  return { label, parent, attachment: role(joint), equipment: /\b(weapon|prop|item)\b|武器/i.test(
    String(joint).replace(/[_\d]/g, ' ')) };
}

// Full-body studies prefer the skinned character to unbound inventory objects.
// Keep all mesh instances when no skinned set exists, including rigid avatars.
export function selection({ source_content_id, nodes }, gltf) {
  const skinned = nodes.filter(n => gltf.nodes[n.node_idx].skin != null);
  const rigid = nodes.filter(n => {
    if (gltf.nodes[n.node_idx].skin != null) return false;
    const { label, parent, equipment } = binding(gltf, n.node_idx, n.name);
    // An unnamed joint is still a real binding. Only an explicit equipment
    // socket can override it. Preserve omitted IDs in static_copy.
    return !equipment && (label || parent !== undefined);
  });
  const active = skinned.length ? [...skinned, ...rigid] : nodes;
  if (!active.length) throw Error('No character mesh in the active scene');
  for (const n of active) if (n.reason) throw Error('Node ' + n.node_idx + ': ' + n.reason);
  return { source_content_id, parts: active.map(n => ({ part: 'mesh_' + n.node_idx, nodes: [n.node_idx] })) };
}

export function role(name = '') {
  const label = String(name).replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase().replace(/[\d_]/g, ' ');
  if (/\b(head|skull)\b|頭部|头部|^[頭头]$/.test(label)) return 'head';
  if (/\bneck\b|脖|首|颈/.test(label)) return 'neck';
  if (/\b(face|chin)\b|顔|脸/.test(label)) return 'face';
  if (/\b(upper|fore|lower)?(arm|shoulder|elbow|hand|finger|wrist)s?\b|手臂|腕/.test(label)) return 'arm';
  if (/\b(foot|feet|toe|ankle|shoe|boot)s?\b|脚|足/.test(label)) return 'foot';
  if (/\b(up|upper|lower)?(leg|knee|thigh|calf|shin)s?\b|腿/.test(label)) return 'leg';
  if (/\b(chest|torso|body|abdomen|pelvis|spine|hips?)\b|身体|躯干/.test(label)) return 'torso';
}

// Restrict semantic reads to ordinary embedded GLB accessors. Missing or
// compressed skin data is unknown, never a reason to fabricate a joint.
export function reader({ gltf, bin }, i, type, allowed) {
  const a = gltf.accessors?.[i], v = gltf.bufferViews?.[a?.bufferView];
  if (!a || !v || !bin || a.type !== type || a.sparse || v.buffer !== 0 || v.extensions?.EXT_meshopt_compression ||
      gltf.buffers?.[0]?.uri || !allowed.includes(a.componentType)) return;
  const [bytes, read] = ({ 5121: [1, 'readUInt8'], 5123: [2, 'readUInt16LE'],
    5125: [4, 'readUInt32LE'], 5126: [4, 'readFloatLE'] })[a.componentType];
  const packed = bytes * (type === 'VEC4' ? 4 : type === 'VEC3' ? 3 : 1);
  const offset = a.byteOffset ?? 0, stride = v.byteStride ?? packed, base = v.byteOffset ?? 0;
  if (![offset, stride, base, a.count, v.byteLength].every(x => Number.isSafeInteger(x) && x >= 0) ||
      a.count < 1 || stride < packed || base + v.byteLength > bin.length ||
      offset + (a.count - 1) * stride + packed > v.byteLength) return;
  return (index, k = 0) => index >= 0 && index < a.count ? bin[read](base + offset + index * stride + k * bytes) : undefined;
}

// Vote by average skin weight on the three original vertices. Material
// patches may split one mesh and one triangle may own many surface samples.
export function skinRoles(glb, nodeIndex, inferred) {
  const { gltf } = glb;
  const node = gltf.nodes[nodeIndex], joints = gltf.skins?.[node.skin]?.joints;
  const names = joints?.map(i => inferred ? inferred.labels.get(i) : role(gltf.nodes[i]?.name));
  const fields = gltf.meshes[node.mesh].primitives.map(p => {
    const j = reader(glb, p.attributes.JOINTS_0, 'VEC4', [5121, 5123]);
    const w = reader(glb, p.attributes.WEIGHTS_0, 'VEC4', [5121, 5123, 5126]);
    const idx = p.indices == null ? i => i : reader(glb, p.indices, 'SCALAR', [5121, 5123, 5125]);
    const positions = p.attributes.POSITION;
    const count = gltf.accessors?.[positions]?.count;
    const hasIndices = Number.isInteger(positions) && Number.isSafeInteger(count) && count > 0;
    // A rigid triangle can establish adjacency even if there is no skin.
    // Partial influence sets cannot establish a majority.
    const vote = names && j && w && p.attributes.JOINTS_1 == null && p.attributes.WEIGHTS_1 == null;
    if (!idx || (p.mode ?? 4) !== 4 || (!hasIndices && !vote)) return;
    const cache = new Map();
    return tri => {
      if (cache.has(tri)) return cache.get(tri);
      const totals = new Map(), votes = new Map(), hands = new Map(), roots = new Map();
      const vertices = [0, 1, 2].map(v => idx(tri * 3 + v));
      if (!vertices.every(i => Number.isSafeInteger(i) && i >= 0 && (!hasIndices || i < count))) return;
      const triangle = hasIndices ? { positions, vertices } : undefined;
      if (!vote) return { triangle };
      let total = 0;
      for (const vertex of vertices) {
        for (let k = 0; k < 4; k++) {
          const index = j(vertex, k), name = names[index], weight = w(vertex, k);
          if (!(weight > 0 && Number.isFinite(weight))) continue;
          total += weight;
          if (joints[index] !== undefined) votes.set(joints[index], (votes.get(joints[index]) ?? 0) + weight);
          const root = inferred?.roots.get(joints[index]);
          if (root != null) roots.set(root, (roots.get(root) ?? 0) + weight);
          const hand = inferred?.grips.get(joints[index]);
          if (hand != null) hands.set(hand, (hands.get(hand) ?? 0) + weight);
          if (name) totals.set(name, (totals.get(name) ?? 0) + weight);
        }
      }
      const majority = tally => [...tally].find(([, sum]) => sum > total / 2)?.[0];
      const best = { skin: majority(totals), joint: majority(votes) };
      if (best.skin === 'arm') {
        if (inferred) {
          best.armRoot = majority(roots);
          best.grip = majority(hands);
        }
        else if (/hand|palm|wrist|手首|手掌/i.test(gltf.nodes[best.joint]?.name)) best.grip = best.joint;
      }
      if (triangle) best.triangle = triangle;
      cache.set(tri, best);
      return best;
    };
  });
  return id => {
    const address = /^n(\d+)_m(\d+)_p(\d+)_t(\d+)_/.exec(id);
    if (address && +address[1] === nodeIndex && +address[2] === node.mesh)
      return fields[+address[3]]?.(+address[4]);
  };
}
