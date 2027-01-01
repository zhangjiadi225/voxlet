// Read-only, independent rest geometry for evaluate-solid.mjs. Only embedded,
// uncompressed triangle GLBs and static, axis-aligned point patches are supported.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const validIndex = i => Number.isSafeInteger(i) && i >= 0;
const finite = p => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite);
const add = (a, b) => a.map((x, i) => x+b[i]);
const mul = (p, k) => p.map(x => x*k);
const sum = list => list.reduce(add);
const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
// glTF matrices are column-major.
const transform = (m, v) => [0, 1, 2, 3].map(i => v.reduce((s, x, j) => s+m[i+4*j]*x, 0));
const product = (a, b) => [0, 4, 8, 12].flatMap(i => transform(a, b.slice(i, i+4)));

function local(node) {
  if (node.matrix) return node.matrix;
  const [x, y, z, w] = node.rotation ?? [0, 0, 0, 1], [a, b, c] = node.scale ?? [1, 1, 1];
  return [a*(1-2*(y*y+z*z)), a*2*(x*y+w*z), a*2*(x*z-w*y), 0,
    b*2*(x*y-w*z), b*(1-2*(x*x+z*z)), b*2*(y*z+w*x), 0,
    c*2*(x*z+w*y), c*2*(y*z-w*x), c*(1-2*(x*x+y*y)), 0,
    ...(node.translation ?? [0, 0, 0]), 1];
}

export function mesh(bytes) {
  assert.ok(bytes.toString('ascii', 0, 4) === 'glTF' && bytes.readUInt32LE(4) === 2 &&
    bytes.readUInt32LE(8) === bytes.length && bytes.readUInt32LE(16) === 0x4e4f534a, 'Invalid GLB');
  const end = 20+bytes.readUInt32LE(12);
  const doc = JSON.parse(bytes.toString('utf8', 20, end));
  const bin = bytes.subarray(end+8, end+8+bytes.readUInt32LE(end));
  // Material lighting and UV transformations leave vertex positions unchanged.
  // Keep required geometry and compression extensions unsupported.
  const materialOnly = new Set(['KHR_materials_unlit', 'KHR_texture_transform']);
  assert.ok(bytes.readUInt32LE(end+4) === 0x004e4942 && !doc.buffers[0].uri &&
    doc.buffers[0].byteLength <= bin.length &&
    (doc.extensionsRequired ?? []).every(ext => materialOnly.has(ext)), 'Unsupported GLB layout');

  function read(i, type, allowed = [5126]) {
    const a = doc.accessors[i], v = doc.bufferViews[a.bufferView];
    assert.ok(a.type === type && allowed.includes(a.componentType) && !a.sparse && v.buffer === 0 &&
      !v.extensions && (!a.normalized || [5121, 5123].includes(a.componentType)), 'Unsupported accessor');
    const [size, method] = ({ 5121: [1, 'readUInt8'], 5123: [2, 'readUInt16LE'],
      5125: [4, 'readUInt32LE'], 5126: [4, 'readFloatLE'] })[a.componentType];
    const width = { SCALAR: 1, VEC3: 3, VEC4: 4, MAT4: 16 }[type];
    const base = v.byteOffset ?? 0, off = a.byteOffset ?? 0, stride = v.byteStride ?? size*width;
    assert.ok([base, off, stride, a.count, v.byteLength].every(validIndex) && a.count > 0 && stride >= size*width &&
      base+v.byteLength <= bin.length && off+(a.count-1)*stride+size*width <= v.byteLength, 'Accessor out of bounds');
    const divisor = a.normalized ? 2**(size*8)-1 : 1;
    return Array.from({ length: a.count }, (_, j) => Array.from({ length: width }, (_, k) =>
      bin[method](base+off+j*stride+k*size)/divisor));
  }

  const world = new Map(), parts = new Map();
  function visit(i, parent) {
    assert.ok(validIndex(i) && !world.has(i), 'Invalid scene hierarchy');
    const node = doc.nodes[i];
    world.set(i, product(parent, local(node)));
    for (const child of node.children ?? []) visit(child, world.get(i));
  }
  for (const i of doc.scenes[doc.scene ?? 0].nodes) visit(i, identity);
  for (const [i, matrix] of world) {
    const node = doc.nodes[i];
    if (node.mesh == null) continue;
    const m = doc.meshes[node.mesh], skin = node.skin == null ? null : doc.skins[node.skin];
    const binds = skin?.inverseBindMatrices == null ? null : read(skin.inverseBindMatrices, 'MAT4');
    const joints = skin?.joints.map((j, k) => product(world.get(j), binds ? binds[k] : identity));
    parts.set(i, m.primitives.map(p => {
      const a = p.attributes;
      assert.ok((p.mode ?? 4) === 4 && !p.extensions?.KHR_draco_mesh_compression &&
        a.WEIGHTS_1 == null && a.JOINTS_1 == null, 'Expected plain triangles and at most four skin weights');
      let xyz = read(a.POSITION, 'VEC3');
      for (const [k, t] of (p.targets ?? []).entries()) {
        const weight = (node.weights ?? m.weights)?.[k] ?? 0;
        if (weight && t.POSITION != null) {
          const delta = read(t.POSITION, 'VEC3');
          xyz = xyz.map((v, j) => add(v, mul(delta[j], weight)));
        }
      }
      const ids = joints && read(a.JOINTS_0, 'VEC4', [5121, 5123]);
      const weights = joints && read(a.WEIGHTS_0, 'VEC4', [5121, 5123, 5126]);
      xyz = xyz.map((v, j) => {
        const h = [...v, 1];
        if (!joints) return transform(matrix, h).slice(0, 3);
        const w = weights[j], total = w.reduce((u, v) => u+v);
        assert.ok(total > 0 && w.every(x => x >= 0), 'Invalid joint weights');
        return sum(w.map((x, k) => mul(transform(joints[ids[j][k]], h), x/total))).slice(0, 3);
      });
      const indices = p.indices == null ? xyz.map((_, j) => j) : read(p.indices, 'SCALAR', [5121, 5123, 5125]).flat();
      assert.ok(xyz.every(finite) && indices.length % 3 === 0 &&
        indices.every(j => validIndex(j) && j < xyz.length), 'Invalid triangle geometry');
      return { mesh: node.mesh, xyz, indices, used: new Set(indices) };
    }));
  }
  return parts;
}

// Content IDs are the existing repository's FNV-1a checksums. The caller
// separately pins the original file to the independent label's SHA-256.
export function contentId(bytes) {
  let h = 0xcbf29ce484222325n;
  for (const b of bytes) h = BigInt.asUintN(64, (h^BigInt(b))*0x100000001b3n);
  return h.toString(16).padStart(16, '0');
}

function checkedBytes(dir, id) {
  assert.match(id, /^[a-f0-9]{16}$/);
  const bytes = readFileSync(join(dir, id+'.json'));
  assert.equal(contentId(bytes), id, 'Changed repository record or block');
  return bytes;
}

// A revision hashes the expanded compact document. Preserve the exact Rust
// number tokens, e.g. 1.0 and -0.0, through expansion (Node 22+).
function source(project, revision) {
  assert.match(revision, /^[a-f0-9]{16}$/);
  const dir = join(project, 'sources');
  const parse = bytes => JSON.parse(bytes, (_, v, c) => typeof v === 'number' ? JSON.rawJSON(c.source) : v);
  const manifest = parse(readFileSync(join(dir, revision+'.json')));
  const doc = manifest.source ?? manifest;
  if (manifest.source) {
    assert.equal(manifest.revision, revision);
    assert.equal(manifest.source_chunks.rawJSON, '1');
  }
  for (const g of manifest.groups ?? []) {
    const table = g.samples ? doc.model_provenance.samples :
      doc.representations[g.rep].nodes[g.part].patches[g.patch].shape.points;
    assert.ok(!Object.keys(table).length && g.blocks.length, 'Invalid source group');
    for (const id of g.blocks) {
      const values = parse(checkedBytes(join(dir, 'blocks'), id));
      if (g.samples) table.push(...values);
      else for (const [key, p] of Object.entries(values)) {
        assert.ok(!Object.hasOwn(table, key), 'Duplicate point in source blocks');
        table[key] = p;
      }
    }
    if (g.samples) assert.equal(table.length, Number(g.samples.rawJSON));
  }
  const expanded = JSON.stringify(doc);
  assert.equal(contentId(Buffer.from(expanded)), revision, 'Expanded source revision mismatch');
  return JSON.parse(expanded);
}

export function surface(project, index, summary, tag) {
  const { history, operations } = index.repository;
  let record = history.at(-1), revision = summary.base.revision;
  if (tag != null) {
    const op = operations[tag];
    assert.ok(op?.state === 'draft' && op.eligible && op.base_revision === revision, 'Invalid draft or base');
    record = op.candidate;
    revision = summary.candidates[tag].revision;
    assert.equal(op.candidate_revision, revision, 'Stale candidate revision');
  }
  const { build } = JSON.parse(checkedBytes(join(project, 'records'), record));
  if (tag == null) assert.deepEqual(index.representations, build.representations, 'Stale active index');
  const surfaces = Object.entries(build.representations).filter(([, r]) => r.kind === 'surface');
  assert.equal(surfaces.length, 1);
  const [[rep, desc]] = surfaces;
  assert.equal(desc.asset.revision, revision, 'Wrong source revision');
  const doc = source(project, revision), meta = doc.model_provenance;
  assert.ok(!Object.keys(doc.actions).length && meta.coord_transform === 'gltf_yup_to_voxlet_zup_rot_x_90' &&
    meta.units_scale > 0 && finite(meta.origin_offset), 'Expected static GLB import');
  const nodes = doc.representations[rep].nodes, points = new Map();
  function origin(part, seen = new Set()) {
    assert.ok(!seen.has(part), 'Cyclic rig');
    const { parent } = doc.parts[part], { offset } = nodes[part];
    return parent == null ? offset : add(offset, origin(parent, seen.add(part)));
  }
  for (const [part, node] of Object.entries(nodes)) {
    const offset = origin(part);
    for (const [patch, p] of Object.entries(node.patches)) {
      assert.ok(p.shape.kind === 'points' && !p.strokes?.length && finite(p.rotation_deg) &&
        p.rotation_deg.every(x => x === 0), 'Expected unrotated static point patch');
      const center = add(offset, p.center);
      for (const [key, q] of Object.entries(p.shape.points)) {
        const [x, z, y] = add(mul(add(center, q.pos), 1/meta.units_scale), meta.origin_offset);
        const xyz = [x, y, -z];
        assert.ok(finite(xyz) && !points.has(key), 'Invalid or duplicate point');
        points.set(key, { part, patch, material: q.material ?? p.material, xyz });
      }
    }
  }
  assert.ok(points.size, 'Empty surface');
  return { record, revision, meta, points };
}

const bits = n => {
  const b = Buffer.alloc(4);
  b.writeFloatBE(n);
  return b.toString('hex');
};

// Bind every rest point to the *actual* triangle, not just a stored vertex list.
export function correspondences(parts, base) {
  const points = new Map();
  for (const { tri: t, barycentric: w } of base.meta.samples) {
    const { node_idx: node, mesh_idx: m, primitive_idx: k, triangle_idx: i } = t;
    const p = parts.get(node)[k];
    assert.ok(m === p.mesh && validIndex(i) && (i+1)*3 <= p.indices.length, 'Invalid source face');
    const vertices = p.indices.slice(i*3, i*3+3);
    assert.deepEqual(vertices, t.vertex_indices, 'Wrong source triangle vertices');
    assert.ok(finite(w) && w.every(x => x >= -1e-6) && Math.abs(w.reduce((a, b) => a+b)-1)<1e-5,
      'Invalid barycentric coordinates');
    const key = 'n'+node+'_m'+m+'_p'+k+'_t'+i+'_'+bits(w[1])+'_'+bits(w[2]);
    assert.ok(!points.has(key) && base.points.has(key), 'Missing or duplicate source sample');
    const { xyz } = base.points.get(key);
    const expected = sum(vertices.map((v, j) => mul(p.xyz[v], w[j])));
    points.set(key, { key, node, primitive: k, xyz, gap: Math.hypot(...xyz.map((x, j) => x-expected[j])) });
  }
  assert.equal(points.size, base.points.size, 'Incomplete source provenance');
  return [...points.values()].sort((a, b) => a.key < b.key ? -1 : 1);
}
