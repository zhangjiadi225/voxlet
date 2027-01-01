import assert from 'node:assert/strict';
import { test } from 'node:test';
import { appearanceSupport } from '../../../skills/voxlet-craft/scripts/figure/solid/appearance.mjs';
import {
  components,
  islands,
  attachedIslands,
} from '../../../skills/voxlet-craft/scripts/figure/solid/islands.mjs';
import {
  horizontalArms,
  centralSupport,
  shoulders,
} from '../../../skills/voxlet-craft/scripts/figure/solid/horizontal.mjs';
import {
  rods,
  rodPlan,
  rodStations,
  rodError,
} from '../../../skills/voxlet-craft/scripts/figure/solid/rods.mjs';

test('geometric components weld a duplicated edge, never a corner, loose coordinate or another node', () => {
  // The first two faces share an edge across a UV seam. The next only
  // shares one vertex. A one-ULP separation must remain a distinct edge.
  const a = [0, 0, 0],
    b = [1, 0, 0],
    c = [0, 1, 0],
    d = [1, 1, 0],
    e = [1 + 2 ** -23, 0, 0];
  const vs = [a, b, c, b, d, c, d, [2, 1, 0], [2, 2, 0], a, e, [0, 0, 1]];
  const bin = Buffer.alloc(4 + vs.length * 16);
  vs.forEach((p, i) => p.forEach((x, k) => bin.writeFloatLE(x, 4 + i * 16 + k * 4)));
  const source = {
    bin,
    gltf: {
      accessors: [{ bufferView: 0, type: 'VEC3', componentType: 5126, count: vs.length }],
      bufferViews: [{ buffer: 0, byteOffset: 4, byteLength: bin.length - 4, byteStride: 16 }],
    },
  };
  const primitive = { attributes: { POSITION: 0 } };

  const groups = components(source, primitive);
  assert.equal(groups[0], groups[1]);
  assert.equal(new Set(groups).size, 3);
  Object.assign(source.gltf, { nodes: [{ mesh: 0 }, { mesh: 0 }], meshes: [{ primitives: [primitive] }] });
  const list = [0, 1].map((index) => ({
    index,
    points: [0, 1, 2, 3].map((i) => ({ id: 'n' + index + '_m0_p0_t' + i + '_pos' })),
  }));
  assert.deepEqual(
    islands(source, list).map((g) => g.points.length),
    [2, 1, 1, 2, 1, 1],
  );
  assert.throws(
    () => islands(source, [list[1], { ...list[0], points: [{ id: 'n0_m0_p0_t4_ABC' }] }]),
    /absent triangle/,
  );
  assert.equal(components(source, { ...primitive, mode: 1 }), null);
  source.gltf.accessors[0].sparse = {};
  assert.equal(components(source, primitive), null);
  assert.equal(islands(source, list).length, 0);
});

test('partial joint overlap suggests an optional decoration without swallowing a trunk, arm or foot', () => {
  const points = Array.from({ length: 8 }, (_, i) => ({ id: String(i), pos: [0.12, 0.05, 0.73 - i * 0.04] }));
  const data = { islands: [{ points, part: 'a' }], parts: { a: {} } };
  const m = {
    evidence: { source: 'joint_cluster' },
    extent: { height: 1, high: 1, center_x: 0 },
    head_end: 0.4,
  };
  const head = new Set(['0', '1', '2']);
  assert.deepEqual(attachedIslands(data, m, head), [points]);
  assert.deepEqual(attachedIslands(data, m, new Set(['0'])), []);
  points[6].skin = 'arm';
  assert.deepEqual(attachedIslands(data, m, head), []);
  delete points[6].skin;
  points[7].pos[2] = 0.05;
  assert.deepEqual(attachedIslands(data, m, head), []);
});

test('a supported, planted object keeps a straight centerline even with initial tilt', () => {
  // Numerical samples only. The shaft can be tilted before transformation.
  for (const skew of [0, 0.12, -0.22]) {
    const box = { height: 1, low: 0, high: 1 };
    const sample = (x, z, joint = 0) => ({
      id: x + '/' + z,
      pos: [x + z * skew, 0.1, z],
      normal: [0, 1, 0],
      radius: 0.02,
      joint,
    });
    const shaft = {
      points: Array.from({ length: 64 }, (_, i) => sample(0.2 + (i % 2 ? -0.005 : 0.005), (0.8 * i) / 63)),
    };
    const hold = { points: Array.from({ length: 7 }, (_, i) => sample(0.225, 0.3 + i * 0.01)) };
    const [rod] = rods([shaft, hold], box);
    assert.equal(rod.points.length, 64);
    const points = shaft.points.concat(hold.points);
    const out = {
      byId: new Map(
        points.map((p) => {
          const [x, y, z] = p.pos;
          return [p.id, { ...p, pos: [x + 0.04 * z, y, 0.9 * z] }];
        }),
      ),
    };
    const fit = rodPlan(rod, out, box);
    assert.ok(rodError(rod, out, box).rms < 0.001);
    const knots = rodStations([{ id: 'base', at: 1, to: 1 }], fit);
    assert.ok(Math.hypot(...knots[0].shift) <= rod.radius + 1e-12);
    assert.ok(rodPlan(rod, out, box));
    assert.equal(
      rods(
        [shaft, hold].map((g) => ({
          points: g.points.map((p) => ({ ...p, pos: [p.pos[2], p.pos[1], p.pos[0]] })),
        })),
        box,
      ).length,
      0,
    );
    assert.equal(
      rods(
        [shaft, hold].map((g) => ({
          points: g.points.map((p) => ({ ...p, pos: [p.pos[0], p.pos[1], p.pos[2] + 0.15] })),
        })),
        box,
      ).length,
      0,
    );
    assert.equal(rods([shaft], box).length, 0);
    for (const p of hold.points) p.joint = 1;
    assert.equal(rods([shaft, hold], box).length, 0);
  }
});

function arms(tilt = 0) {
  const points = [];
  for (let i = -40; i <= 40; i++)
    for (const j of [-1, 1])
      for (const k of [-1, 1]) {
        const x = i * 0.012;
        points.push({
          id: String(points.length),
          part: 'a',
          pos: [x, tilt * x + 0.04 * j, 0.52 + 0.02 * k],
          normal: [0, 0, 1],
          radius: 0.015,
        });
      }
  for (let i = 0; i < 8; i++)
    for (const j of [-1, 1])
      for (const x of [-0.1, 0.1])
        points.push({
          id: String(points.length),
          part: 'a',
          pos: [x, j * 0.03, i < 4 ? 0.33 + i * 0.005 : 0.02 * i],
          normal: [0, 0, 1],
          radius: 0.015,
        });
  return points;
}

test('a unique bilateral bar survives a small yaw and audits its contacts on the original IDs', () => {
  const box = { high: 1, height: 1 };
  const points = arms(0.12),
    b = horizontalArms(points, box);
  assert.ok(Math.abs(b.yaw - 0.12) < 0.02);
  assert.equal(
    horizontalArms(
      points.filter((p) => p.pos[0] < 0.15),
      box,
    ),
    undefined,
  );
  assert.equal(horizontalArms(arms(0.7), box), undefined);
  const data = { points, parts: { a: {} } };
  const pair = shoulders(data, points, box, b);
  assert.ok(pair.ids.size);
  const out = { byId: new Map(points.map((p) => [p.id, structuredClone(p)])) };
  assert.equal(pair.inspect(out).opened, 0);
  for (const p of pair.arm) out.byId.get(p.id).pos[2] += 0.1;
  assert.ok(pair.inspect(out).opened > 0);
  pair.arm[0].skin = 'torso';
  assert.equal(shoulders(data, points, box, b), undefined);
});

test('central support needs a broad, deep facet near the existing cut', () => {
  const pins = [];
  for (let i = -4; i <= 4; i++)
    for (let j = -2; j <= 2; j++) pins.push({ id: String(pins.length), pos: [i * 0.03, j * 0.03, 0.7] });
  const cut = (ps) => centralSupport(ps, { high: 1, height: 1 }, { axis: 0, top: 0.42 }, 0.312);
  assert.equal(cut(pins).kind, 'facet');
  assert.equal(cut(pins.map((p) => ({ ...p, pos: [0, p.pos[1], p.pos[2]] }))), undefined);
  assert.equal(cut(pins.slice(0, 16)), undefined);
});

test('quarter turns keep the same lateral shelf and shoulder IDs', () => {
  const box = { high: 1, height: 1, width: 1, depth: 0.2 };
  const points = arms(0.12);
  const side = points.map((p) => ({ ...p, pos: [-p.pos[1], p.pos[0], p.pos[2]] }));
  const a = horizontalArms(points, box);
  const b = horizontalArms(side, { ...box, width: 0.2, depth: 1 });
  assert.equal(b.lateral, 1);
  const data = { parts: { a: {} } };
  assert.deepEqual(shoulders(data, side, box, b).ids, shoulders(data, points, box, a).ids);
});

test('opposing downward chin and upward shoulders require bilateral support', () => {
  const ps = [];
  for (const dir of [1, -1])
    for (let i = -5; i <= 5; i++)
      for (let j = -2; j <= 2; j++) {
        const x = i * (dir > 0 ? 0.03 : 0.015),
          t = 0.33 + dir * 0.003 - (i * i + j * j) * 0.00036;
        ps.push({ id: String(ps.length), pos: [x, j * 0.025, 1 - t], normal: [0, 0, dir] });
      }
  const cut = (points) =>
    centralSupport(points, { high: 1, height: 1 }, { axis: 0, shoulder: 0.1, top: 0.34 }, 0.31);
  const m = cut(ps);
  assert.equal(m.kind, 'opposed_surfaces');
  assert.ok(m.t > 0.32 && m.t < 0.33);
  assert.equal(cut(ps.filter((p) => p.normal[2] < 0 || p.pos[0] > 0)), undefined);
  assert.equal(cut(ps.map((p) => ({ ...p, normal: [0, 0, 0] }))), undefined);
});

test('a false upper shelf needs two matching distal islands, a broad rim and a unique trunk', () => {
  const box = { high: 1, height: 1, center_x: 0, center_y: 0 };
  function piece(root, primitive, x, w, t, end) {
    const points = Array.from({ length: 25 }, (_, i) => ({
      id: root + '/' + i,
      pos: [x + (w * ((i % 5) - 2)) / 4, (w * (Math.floor(i / 5) - 2)) / 4, 1 - (t + (i * (end - t)) / 24)],
    }));
    return { part: 'a', root, primitive, points };
  }
  const face = piece(1, 0, 0, 0.21, 0.2, 0.35),
    left = piece(2, 0, -0.35, 0.09, 0.4, 0.48),
    right = piece(3, 0, 0.36, 0.1, 0.42, 0.52);
  const trunk = piece(4, 1, 0, 0.3, 0.36, 0.68),
    rim = piece(5, 2, 0, 0.24, 0.26, 0.37);
  const read = (...rest) => appearanceSupport([face, left, ...rest], box, 0.26);
  const witness = read(right, trunk, rim);
  assert.equal(witness.face, 1);
  assert.equal(witness.id, rim.points.at(-1).id);
  assert.equal(read(right, trunk), undefined);
  assert.equal(read({ ...right, primitive: 3 }, trunk, rim), undefined);
  assert.equal(read({ ...right, part: 'other' }, trunk, rim), undefined);
  assert.equal(read(left, trunk, rim), undefined);
  assert.equal(read(right, trunk, rim, { ...trunk, root: 6 }), undefined);
  assert.equal(read(right, trunk, { ...rim, points: rim.points.slice(0, 8) }), undefined);
});
