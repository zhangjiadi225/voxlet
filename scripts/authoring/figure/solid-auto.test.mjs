import assert from 'node:assert/strict';
import { test } from 'node:test';
import { binding, role, selection, skinRoles } from '../../../skills/voxlet-craft/scripts/figure/solid/glb.mjs';
import { measure, parseHint } from '../../../skills/voxlet-craft/scripts/figure/solid/measure.mjs';
import { rank, train } from '../../../skills/voxlet-craft/scripts/figure/solid/profile.mjs';
import { design } from '../../../skills/voxlet-craft/scripts/figure/solid/design.mjs';
import { regions, reviewer } from '../../../skills/voxlet-craft/scripts/figure/solid/score.mjs';
import { solve } from '../../../skills/voxlet-craft/scripts/figure/solid/solve.mjs';

import { interfaceRows } from '../../../skills/voxlet-craft/scripts/figure/solid/junction.mjs';
import { separation, sharedIndex } from '../../../skills/voxlet-craft/scripts/figure/solid/contacts.mjs';
import { registerHands, armShape } from '../../../skills/voxlet-craft/scripts/figure/solid/limbs.mjs';
import { visualHint } from '../../../skills/voxlet-craft/scripts/figure/solid/index.mjs';

// Two calibration blocks, one rear tab and no external art or file metadata.
function blocks(named = true) {
  const points = [], parts = {}, byId = new Map();
  const add = (part, x, y, t) => {
    const id = 'p' + points.length;
    const p = { id, part, patch: 'p', pos: [x, y, 1 - t], normal: [0, -1, 0], radius: 0.018, material: { rgb: [1, 2, 3] } };
    parts[part] ??= { points: {}, label: named ? (part === 'a' ? 'head' : 'torso') : undefined };
    parts[part].points[id] = p;
    byId.set(id, p);
    points.push(p);
  };
  for (let i = 0; i <= 100; i++) {
    const upper = named && i <= 40;
    const size = upper ? 0.23 : 0.15;
    for (let k = -4; k <= 4; k++) for (const side of [-1, 1]) add(upper ? 'a' : 'b', k * size / 4, side * size, i / 100);
  }
  if (named) add('a', 0, 0.24, 0.58);
  const patches = Object.entries(parts).map(([part, g]) => ({ part, patch: 'p', points: Object.values(g.points) }));
  return { parts, points, patches, byId };
}

test('selection uses active node IDs, rejects unsupported nodes and retains rigid assemblies', () => {
  const inventory = { source_content_id: 'id', nodes: [{ node_idx: 1 }, { node_idx: 2 }] };
  const scene = { nodes: [{}, { skin: 0 }, {}] };
  assert.deepEqual(selection(inventory, scene), { source_content_id: 'id', parts: [{ part: 'mesh_1', nodes: [1] }] });
  inventory.nodes[1].name = 'head';
  assert.equal(selection(inventory, scene).parts.length, 2);
  delete scene.nodes[1].skin;
  assert.equal(selection(inventory, scene).parts.length, 2);
  inventory.nodes[1].reason = 'unsupported';
  assert.throws(() => selection(inventory, scene), /unsupported/);
  assert.equal(role('figure_Head.001'), 'head');
  assert.equal(role('RightUpperArm'), 'arm');
  assert.equal(role('Forehead'), undefined);
  assert.equal(role('Armature'), undefined);
  assert.equal(role('Farmer'), undefined);
});

test('a majority of triangle weights survives mesh renaming, missing skin data stays unknown', () => {
  const gltf = { nodes: [{ mesh: 0, skin: 0 }, { name: 'Head' }, { name: 'Chest' }],
    skins: [{ joints: [1, 2] }], meshes: [{ primitives: [{ attributes: { JOINTS_0: 0, WEIGHTS_0: 1 } }] }],
    bufferViews: [0, 12].map(byteOffset => ({ buffer: 0, byteOffset, byteLength: 12 })),
    accessors: [0, 1].map(bufferView => ({ bufferView, count: 3, componentType: 5121, type: 'VEC4' })) };
  const bin = Buffer.alloc(24);
  bin[8] = 1;
  bin[12] = bin[16] = bin[20] = 255;
  const id = 'n0_m0_p0_t0_a_b';
  const scan = () => skinRoles({ gltf, bin }, 0)(id);
  assert.deepEqual(scan(), { skin: 'head', joint: 1 });
  gltf.nodes[1].name = 'unlabeled';
  assert.deepEqual(scan(), { skin: undefined, joint: 1 });
  gltf.bufferViews[1].byteLength = 2;
  assert.equal(scan(), undefined);
});

test('a rear tab is measured separately and a disagreeing hint cannot force the pin', () => {
  const m = measure(blocks(), { head_end: 0.59, eye_line: 0.30, confidence: 0.9 });
  assert.equal(m.head_end, 0.4);
  assert.equal(m.piece_end, 0.58);
  assert.equal(m.evidence.network.consistent, false);
  assert.deepEqual(m.reasons, []);
  assert.equal(m.pins.head_end.pos[2], 0.60);
  assert.throws(() => parseHint({ head_end: 0.4, eye_line: 0.41 }));
  assert.throws(() => parseHint({ head_end: 0.4, confidence: NaN }));
});

test('a featureless upright block is not a reliable subject even with a confident hint', () => {
  const m = measure(blocks(false), { head_end: 0.22, confidence: 1 });
  assert.equal(m.confidence, 'refuse');
  assert.ok(m.reasons.includes('uncertain_profile'));
});

test('an inverted labeled assembly is rejected instead of inferring a new head at the foot', () => {
  const data = blocks();
  for (const p of data.points) p.pos[2] = 1 - p.pos[2];
  assert.ok(measure(data).reasons.includes('inconsistent_upright_landmarks'));
});

test('the section ranker fits shifted geometric transitions, not asset identifiers', () => {
  const profile = head_end => Array.from({ length: 64 }, (_, i) => i / 64 < head_end
    ? [0.40, 0.35, 0.17, 0.18] : [0.55, 0.16, 0.08, 0.08]);
  const records = [0.28, 0.40, 0.56].map(head_end => ({ head_end, rows: profile(head_end) }));
  const weights = train(records);
  assert.ok(Math.abs(rank(profile(0.48), weights).head_end - 0.48) < 0.04);
  assert.throws(() => train([]));
});

test('regularized form fits two axes and preserves a common ordered set of height pins', () => {
  const data = blocks(), m = measure(data), r = regions(data, m);
  const params = { hold: 0.06, head_weight: 4, smoothness: 0.4, trunk: 0.5 };
  const request = design(data, m, 2.3, params, 'fitted', 'base', new Set(r.head.map(p => p.id)));
  assert.equal(request.mode, 'shape_trial');
  assert.equal(request.tasks.length, 2);
  const { stations } = request.tasks[0].input;
  assert.equal(stations.find(s => s.id === 'chin').to, 1 / 2.3);
  assert.deepEqual(request.tasks[1].input.stations, stations);
  assert.equal(stations.at(-1).rigid_from_previous, true);
  assert.ok(stations.every((s, i) => (!i || stations[i - 1].at < s.at) && s.scale.every(v => v >= 1 && v <= m.heads / 2.3)));
  assert.notDeepEqual(stations[4].scale[0], stations[4].scale[1]);
  assert.equal(solve({}, data, m, m.heads, false).status, 'unchanged');
  assert.equal(solve({}, data, m, 8, false).status, 'refused');
});

test('scoring identity preserves the held-out silhouette and rejects lost source material', () => {
  const data = blocks(), m = measure(data), score = reviewer(data, m, m.heads, regions(data, m));
  const candidate = { data: structuredClone(data), result: { shape_summary: [{ source: { sampled_volume_ratio: [1, 1] } }] } };
  const measured = score(candidate);
  assert.equal(measured.head_mask_holdout.iou, 1);
  assert.equal(measured.score, 100);
  candidate.data.points[1].material.rgb[0]++;
  assert.throws(() => score(candidate), /material/);
});

test('a rigid child survives an unnamed joint, only explicit equipment is omitted', () => {
  const gltf = { nodes: [{ skin: 0 }, { children: [2] }, { mesh: 1 }, { children: [4], name: 'Weapon_02' },
    { mesh: 2 }], skins: [{ joints: [1, 3] }] };
  const inventory = { nodes: [0, 2, 4].map(node_idx => ({ node_idx })) };
  assert.deepEqual(selection(inventory, gltf).parts.map(p => p.nodes[0]), [0, 2]);
  gltf.nodes[1].name = 'Head';
  assert.equal(binding(gltf, 2).attachment, 'head');
  gltf.nodes[3].name = 'Unlabeled';
  assert.equal(selection(inventory, gltf).parts.length, 3);
});

test('a rigid primitive keeps real indices without fabricating missing joint votes', () => {
  const gltf = { nodes: [{ mesh: 0 }], accessors: [{ count: 3 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }] };
  const scan = skinRoles({ gltf }, 0);
  assert.deepEqual(scan('n0_m0_p0_t0_1'), { triangle: { positions: 0, vertices: [0, 1, 2] } });
  assert.equal(scan('n0_m1_p0_t0_1'), undefined);
  assert.equal(scan('n0_m0_p0_t1_1'), undefined);
  gltf.meshes[0].primitives[0].mode = 5;
  assert.equal(skinRoles({ gltf }, 0)('n0_m0_p0_t0_1'), undefined);
});

test('shared indices and unconfirmed tangential slide are not interchangeable', () => {
  const a = { part: 'body', id: 'p', pos: [0,0,0], normal: [0,0,1], radius: .02,
    triangle: { positions: 2, vertices: [1,2,3] } };
  const b = { ...a, id: 'q', pos: [.02,0,0], triangle: { positions: 2, vertices: [3,4,5] } };
  const seams = [{ edges: [[a,b]] }];
  const out = { byId: new Map([['p', a], ['q', { ...b, pos: [.08,0,0] }]]) };
  assert.equal(sharedIndex(a,b), true);
  const confirmed = separation(seams, out, 1);
  assert.equal(confirmed.unconfirmed, null);
  assert.equal(confirmed.shared_vertex.over_one_percent, 1);
  assert.ok(Math.abs(confirmed.shared_vertex.max-.04) < 1e-12);
  b.part = 'cap';
  assert.equal(sharedIndex(a,b), false);
  b.part = 'body';
  b.triangle.positions = 1;
  const unknown = separation(seams, out, 1);
  assert.equal(unknown.shared_vertex, null);
  assert.equal(unknown.unconfirmed.tangential.max, .06);
  assert.equal(unknown.unconfirmed.normal.max, 0);
});

test('hand similarity fits real contacts, clamps scale and declines a lone support', () => {
  const hand = [0,1,2].map(i => ({ id: 'h'+i, pos: [i*.06,0,.45], radius: .01, grip: 7 }));
  const elbow = hand.map((p,i) => ({ id: 'e'+i, pos: [p.pos[0],0,.44], radius: .01 }));
  const out = { byId: new Map(hand.map(p => [p.id, { ...p, pos: [p.pos[0]*1.4+.05,0,.45] }])) };
  const box = { high: 1, height: 1, center_x: 0, center_y: 0 };
  assert.ok(armShape(hand, out, box).rms < 1e-12);
  const [fit] = registerHands([...hand,...elbow], out, box, 1.2);
  assert.equal(fit.scale, 1.2);
  assert.equal(fit.count, 3);
  assert.ok(fit.rms > 0);
  assert.deepEqual(registerHands([...hand,elbow[0]], out, box, 1.2), []);
});

test('a single mesh can have three ordered fields at the same height with disjoint IDs', () => {
  const data = blocks();
  for (const p of data.points) {
    p.skin = p.part === 'a' ? 'head' : p.pos[2] > .25 && Math.abs(p.pos[0]) > .1 ? 'arm' : 'torso';
    p.part = 'one';
  }
  data.parts = { one: { points: Object.fromEntries(data.byId) } };
  data.patches = [{ part: 'one', patch: 'p', points: data.points }];
  const unchanged = structuredClone(data);
  const m = measure(data), head = new Set(regions(data,m).head.map(p => p.id));
  assert.equal(m.evidence.source, 'named_weights');
  assert.ok(!m.evidence.candidates.some(c => c.kind === 'mesh_cluster'));
  for (const heads of [2.1, 3.2]) for (const preserve_head of [true, false]) {
    const params = { contact: 80, hold: .06, head_weight: 7, arm_weight: 8, smoothness: .55, preserve_head };
    const { tasks } = design(data, m, heads, params, 'test', 'base', head);
    assert.equal(tasks.length, 3);
    const ids = tasks.flatMap(t => t.input.target.source.region.ids);
    assert.deepEqual([...ids].sort(), [...data.byId.keys()].sort());
    for (const { input } of tasks) {
      const { stations } = input;
      assert.deepEqual(input.target.source.region.ids, [...input.target.source.region.ids].sort());
      assert.ok(stations.every((s,i) => s.scale.every(v => v > 0) &&
        (!i || s.at > stations[i-1].at && s.to > stations[i-1].to)));
      if (preserve_head && input === tasks[0].input) {
        const ratio = m.heads/heads;
        assert.ok(stations.every(s => Math.abs(s.to-s.at*ratio) < 1e-8 &&
          s.scale.every(v => Math.abs(v-ratio) < 1e-8)));
      } else assert.equal(stations.at(-1).rigid_from_previous, true);
    }
  }
  assert.deepEqual(data, unchanged);
});

test('inverted or one-sided normals cannot claim a head transition', () => {
  const cloud = blocks(false), box = measure(cloud).extent;
  assert.equal(interfaceRows(cloud.points, box), undefined);
  for (const p of cloud.points) p.normal = [0,0,Math.sign(p.pos[2]-.5)];
  assert.ok(interfaceRows(cloud.points, box));
  for (const p of cloud.points) p.normal[2] *= -1;
  assert.equal(interfaceRows(cloud.points, box), undefined);
});

test('projection uses pixel centers and rejects a missing box and high eye skew', () => {
  const view = { evidence: { detector: [25,20,80,81,.85] }, chin: [30,49.5], eye_gap: 20,
    eyes: [[20,34.5],[40,34.5]], reasons: [], confidence: .9 };
  const project = () => visualHint(view, { top_px: 10, bottom_px: 110 });
  assert.deepEqual(project().hint, { head_end: .4, eye_line: .25, confidence: .85 });
  view.reasons = ['unverified_face_boundary'];
  assert.deepEqual(project().reasons, ['unverified_face']);
  view.reasons = [];
  view.eyes[1][1] += 10;
  assert.equal(project().hint, undefined);
  delete view.evidence.detector;
  assert.deepEqual(project().reasons, ['unverified_face']);
});

test('revision failures stop the entire search', () => {
  const data = blocks(), m = measure(data);
  const io = { editable: { revision: 'start' }, trial() { throw Error('Stale geometry'); } };
  assert.throws(() => solve(io, data, m, 2.3), /Stale geometry/);
});
