import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assembly, compareRows, maskSlide, outline, proportions } from '../../skills/voxlet-craft/scripts/figure.mjs';
import { audit, interfaces } from '../../skills/voxlet-craft/scripts/figure/contacts.mjs';

const drawing = { kind: 'drawing', rep: 'front', part: 'face', expected_tile: 'ink', tile: 'face2', origin: [100, 0] };
const surface = {
  kind: 'surface', source: { rep: 'solid', part: 'head', patch: 'paint', region: { kind: 'all' } },
  origin: [0, 0, 1], right: [1, 0, 0], down: [0, 0, -1],
};
const full = { kind: 'full_body', heads: 2.5, stations: [
  { id: 'crown', at: -1 }, { id: 'chin', at: 1 },
  { id: 'waist', at: 2, width: [4, 3], depth: [2, 3] }, { id: 'sole', at: 4 },
] };
const plan = { kind: 'outline', operation_id: 'jaw', rep: 'front', part: 'face', tile: 'jaw2', controls: [
  { y: 1, delta: [2, -2] }, { y: 12, delta: [2, -2] },
] };

test('contact checks preserve tied source IDs and detect sliding behind a new neighbor', () => {
  const dot = (id, z) => ({ id, pos: [0, 0, z], normal: [0, 0, 1], radius: 0.5 });
  const a = { root: dot('root', 0) }, b = { high: dot('high', 1), low: dot('low', -1) };
  const [forward, back] = interfaces({ a: { points: a }, b: { points: b } });
  assert.deepEqual(forward.edges, [[a.root, b.high]]);
  assert.equal(back.edges.length, 2);
  const moved = { ...b, high: dot('high', 4) };
  const swap = audit(forward.edges, a, moved);
  assert.equal(swap.opened, 0);
  assert.equal(swap.normalStep.max, 3);
  assert.equal(swap.spacing.max, 3);
  for (const [z, opened] of [[1.000001, 0], [1.00002, 1], [99, 1]]) {
    assert.equal(audit(forward.edges, a, { ...moved, low: dot('low', z) }).opened, opened);
  }
});

function profile(height = 16, span = () => [60, 140]) {
  return { revision: 'base', evidence: {
    basis: 'rest_source_alpha', units: 'canvas_px', part: 'face', rep: 'front', tile: 'ink',
    canvas: [200, height], size: [200, height], origin: [0, 0],
    source: { rows: Array.from({ length: height }, (_, y) => ({ y, spans: [span(y)] })) },
  } };
}

test('full height and local proportions use the stated measurement convention', () => {
  const input = proportions({ ...full, heads: 2 }).task.input;
  assert.equal(input.stations[1].to, 1.5);
  assert.deepEqual(input.stations[2].scale, [0.75, 1.5]);
  assert.equal(full.stations[1].to, undefined);
  const outer = { ...full, reference: ['crown', 'waist', 'sole'] };
  assert.equal(proportions(outer).task.input.stations[2].to, 1);
  assert.throws(() => proportions({ ...full, kind: 'portrait' }), /cropped/);
  assert.throws(() => proportions({ ...full, heads: 1 }), /head count/);
  assert.throws(() => proportions({ ...full, reference: ['top', 'jaw', 'foot'] }), /head count/);
  assert.throws(() => proportions({ ...full, wrong: true }), /Unexpected/);
});

test('groups share vertical pins and vary transverse proportions without changing siblings', () => {
  const req = { kind: 'assembly', operation_id: 'body', base_revision: 'base', designs: [
    { ...full, groups: [{ profile: { waist: { width: [4, 5] } }, targets: [drawing] }, { targets: [surface] }] },
  ] };
  const { tasks } = assembly(req);
  assert.equal(tasks.length, 2);
  assert.deepEqual(tasks.map(t => t.input.stations[1].to), [1, 1]);
  assert.deepEqual(tasks.map(t => t.input.stations[2].scale), [[1.25, 1.5], [0.75, 1.5]]);
  const group = req.designs[0].groups[0];
  group.profile = { non_existent: { width: [2, 3] } };
  assert.throws(() => assembly(req), /Unexpected/);
  group.profile = { waist: { to: 3 } };
  assert.throws(() => assembly(req), /Unexpected/);
  group.profile = {};
  group.targets = [surface];
  assert.throws(() => assembly(req), /repeated/);
});

test('rigid bands reject uneven shifts and changes in width', () => {
  const band = { kind: 'portrait', stations: [
    { id: 'a', at: 0 }, { id: 'b', at: 1, rigid_from_previous: true }, { id: 'c', at: 2 },
  ] };
  assert.equal(proportions(band).task.input.stations[1].rigid_from_previous, true);
  for (const values of [{ shift: [0, 2] }, { width: [3, 5] }, { length_scale: 2 }]) {
    const copy = structuredClone(band);
    Object.assign(copy.stations[0], values);
    assert.throws(() => proportions(copy));
  }
});

test('nonneutral endpoints stop exactly on pixel edges and raw spans retain asymmetry', () => {
  const p = profile(16, () => [50, 130]);
  const result = outline(plan, p);
  assert.equal(result.base_revision, p.revision);
  const { stations, target } = result.tasks[0].input;
  assert.equal(stations[0].at, 1);
  assert.equal(stations.at(-1).at, 13);
  assert.equal(stations[0].scale, undefined);
  assert.equal(stations.at(-1).shift, undefined);
  const { scale: [sx], shift: [dx] } = stations[1];
  assert.equal(100 - 50 * sx + dx, 52);
  assert.equal(100 + 30 * sx + dx, 128);
  assert.equal(target.expected_tile, 'ink');
  assert.deepEqual(target.origin, [100, 0]);
});

test('multiple spans, holes, collapsed widths and stale profile bindings stop before staging', () => {
  for (const spans of [[], [[60, 72], [80, 140]], [[60, 63]]]) {
    const p = profile();
    p.evidence.source.rows[6].spans = spans;
    assert.throws(() => outline(plan, p), /Row 6/);
  }
  const req = { kind: 'assembly', base_revision: 'other', operation_id: 'new', designs: [plan] };
  assert.throws(() => assembly(req, [profile()]), /revision/);
  req.base_revision = 'base';
  assert.equal(assembly(req, [profile()]).operation_id, 'new');
  assert.throws(() => outline({ ...plan, rep: 'side' }, profile()), /matching/);
});

test('outline registration uses measured ink bounds for rows, columns and signed offsets', () => {
  const p = profile(40);
  p.evidence.source.bounds = [60, 8, 80, 24];
  p.evidence.source.rows[15].spans = [[60, 62], [70, 140]];
  const reference = { ...plan, reference_bounds: [10, 1, 40, 12], shared_row_x: 30 };
  const same = { ...plan, shared_row_x: 101, controls: [
    { y: 8, delta: [4, -4] }, { y: 31, delta: [4, -4] },
  ] };
  assert.deepEqual(outline(reference, p), outline(same, p));
  for (const change of [{ shared_row_x: 50 }, { shared_row_x: 12 }, { shared_row_x: 30.5 },
    { reference_bounds: [10, 2, 40, 12] }, { reference_bounds: [10, 0, 40, 1] },
    { reference_bounds: [10, 0, 65536, 2] }]) {
    assert.throws(() => outline({ ...reference, ...change }, p));
  }
  assert.throws(() => outline(reference, profile()), /bounds/);
  p.evidence.source.bounds[3] = 2;
  assert.throws(() => outline({ ...reference, controls: [plan.controls[0],
    { y: 2, delta: [0, 0] }, plan.controls[1]] }, p), /coincide/);
});

test('a shared row moves detached strokes with the selected span and checks their outer edges', () => {
  const p = profile(), row = p.evidence.source.rows[6];
  row.spans = [[10, 15], [60, 140], [165, 180]];
  const shared = { ...plan, shared_row_x: 60 };
  const { stations } = outline(shared, p).tasks[0].input;
  assert.equal(stations.find(s => s.at === 6.5).scale[0], 0.95);
  for (const x of [59, 140, 170]) assert.throws(() => outline({ ...plan, shared_row_x: x }, p));
  for (const delta of [[-10, 0], [0, 20]]) {
    assert.throws(() => outline({ ...shared, controls: plan.controls.map(c => ({ ...c, delta })) }, p), /clip/);
  }
  for (const spans of [[], [[60, 100], [80, 140]], [[100, 130], [60, 80]], [[60, 145], [175, 201]]]) {
    row.spans = spans;
    assert.throws(() => outline(shared, p), /Row 6/);
  }
});

test('draft comparison locates lost strokes and mask changes only on matching canvas rows', () => {
  const before = { ...profile(), entity_id: 'sample', draft: null };
  before.evidence.source.rows[6].spans = [[60, 61], [62, 140]];
  before.evidence.mask = { part: 'eyelid', tile: 'lid' };
  before.evidence.masked = structuredClone(before.evidence.source);
  const after = structuredClone(before);
  after.revision = 'new';
  after.draft = 'jaw';
  after.evidence.tile = drawing.tile;
  after.evidence.source.rows[6].spans = [[60, 140]];
  after.evidence.masked.rows[7].spans = [];
  const trial = { active_revision: 'base', operation_id: 'jaw',
    entry: { base_revision: 'base', candidate_revision: 'new', state: 'draft' },
    shape_summary: [{ kind: 'form', source: { ...drawing, mask: 'eyelid' } }] };
  const diff = compareRows(before, trial, after);
  assert.equal(diff.source.sampled_rows, 16);
  assert.deepEqual(diff.source.interval_changes, [{ y: 6, before: 2, after: 1 }]);
  assert.deepEqual(diff.masked.interval_changes, [{ y: 7, before: 1, after: 0 }]);
  for (const change of [{ revision: 'old' }, { draft: 'old' }, { entity_id: 'copy' },
    { evidence: { ...after.evidence, tile: 'other' } }, { evidence: { ...after.evidence, mask: undefined } }])
    assert.throws(() => compareRows(before, trial, { ...after, ...change }));
  assert.throws(() => compareRows(before, { ...trial, active_revision: 'new' }, after));
  after.evidence.source.rows[4].y++;
  assert.throws(() => compareRows(before, trial, after), /row/i);
});

test('changing a stencil alone can clip an untouched drawing through its direct mask', () => {
  const before = { ...profile(), entity_id: 'sample' };
  const a = before.evidence;
  a.mask = { part: 'outline', tile: 'edge' };
  a.masked = structuredClone(a.source);
  a.row_alpha_min = 128;
  for (const plane of [a.source, a.masked]) {
    for (const row of plane.rows) row.spans_at_min = [[61, 139]];
  }
  const after = structuredClone(before);
  after.revision = 'copy';
  after.draft = 'trim';
  after.evidence.mask.tile = 'taper';
  after.evidence.masked.rows[5].spans = [[60, 139], [140, 141]];
  const stencil = { ...drawing, part: 'outline', expected_tile: 'edge', tile: 'taper',
    mask_consumers: ['face'], sampling: 'linear' };
  const trial = { active_revision: 'base', operation_id: 'trim',
    entry: { base_revision: 'base', candidate_revision: 'copy', state: 'draft' },
    shape_summary: [{ kind: 'form', source: stencil }] };
  const diff = compareRows(before, trial, after);
  assert.equal(diff.source.changed_rows, 0);
  assert.equal(diff.sampling, undefined);
  assert.equal(diff.mask_sampling, 'linear');
  assert.equal(diff.masked.changed_rows, 1);
  assert.equal(diff.at_min.masked.changed_rows, 0);
  for (const change of [{ tile: 'x' }, { row_alpha_min: 64 }, { mask: a.mask }])
    assert.throws(() => compareRows(before, trial, { ...after, evidence: { ...after.evidence, ...change } }));
  stencil.mask_consumers = ['other'];
  assert.throws(() => compareRows(before, trial, after));
});

test('a long outline retains a one-row protrusion missed by uniform decimation', () => {
  const doc = profile(1024, y => y === 511 ? [50, 150] : [98, 102]);
  const controls = [0, 1023].map(y => ({ y, delta: [1, -1] }));
  const { stations } = outline({ ...plan, controls }, doc).tasks[0].input;
  assert.ok(stations.length <= 1024);
  assert.equal(stations.find(s => s.at === 511.5).scale[0], 0.98);
  const noisy = profile(1100, y => y % 2 ? [50, 150] : [98, 102]);
  controls[1].y = 1099;
  assert.throws(() => outline({ ...plan, controls }, noisy), /station budget/);
});

test('a separate head and neck can use one head count without squashing the face', () => {
  const attachment = { center: [0, 1, 0], inner: 0.5, outer: 1 };
  const group = { head_piece: { attachment }, targets: [surface] };
  const plan = { kind: 'assembly', operation_id: 'full', base_revision: 'base', designs: [
    { ...full, heads: 2, groups: [group, { targets: [drawing] }] },
  ] };
  const [head, body] = assembly(plan).tasks.map(t => t.input);
  assert.deepEqual(head.attachment, attachment);
  assert.equal(head.stations[1].at, -1);
  assert.equal(head.stations[2].to, body.stations[1].to);
  assert.deepEqual(head.stations.map(s => s.scale[0]), [1.25, 1.25, 1.25, 1.25]);
  group.targets = [drawing];
  assert.throws(() => assembly(plan), /3D attachment/);
});

test('a joined upper block matches one scale at every contact and keeps the feet fixed', () => {
  const body = { ...full, heads: 2, match_head: { through: 'arm_end', margin: 0.05 },
    stations: [...full.stations.slice(0, 2), { id: 'arm_end', at: 1.2 }, ...full.stations.slice(2)] };
  const knots = proportions(body).task.input.stations;
  assert.deepEqual(knots.map(s => s.id), ['before_top', 'crown', 'chin', 'arm_end', 'after_join', 'waist', 'sole']);
  for (const s of knots.slice(0, 5)) {
    assert.deepEqual(s.scale, [1.25, 1.25]);
    assert.equal(s.to, -1 + (s.at + 1) * 1.25);
  }
  assert.equal(knots.at(-1).at, 4);
  assert.equal(knots.at(-1).to, undefined);
  assert.equal(proportions({ ...body, heads: 2.5 }).task.input.stations[2].scale[0], 1);
  for (const m of [{ through: 'unknown', margin: 1 }, { through: 'chin' }, { through: 'arm_end', margin: 1 }])
    assert.throws(() => proportions({ ...body, match_head: m }));
  assert.throws(() => proportions({ ...body, attachment: {} }), /matched/);
  assert.throws(() => proportions({ ...body, match_head: { through: 'waist', margin: 0.1 } }), /Unexpected/);
  assert.throws(() => assembly({ kind: 'assembly', base_revision: 'rev', operation_id: 'new',
    designs: [{ ...body, groups: [{ head_piece: {}, targets: [surface] }] }] }), /without match_head/);
});

test('hat and hair can extend the uniform span independently of the measured head count', () => {
  const group = { head_piece: { span: [-1.4, 2] }, targets: [surface] };
  const landmarks = [{ id: 'hair', point: [0, 1.5, 0] }];
  const req = { kind: 'assembly', operation_id: 'hat', base_revision: 'revision', designs: [
    { ...full, heads: 2, landmarks, groups: [group] },
  ] };
  const { input } = assembly(req).tasks[0];
  assert.deepEqual(input.landmarks, landmarks);
  assert.equal(input.stations[1].at, -1.4);
  assert.equal(input.stations[2].at, 2);
  assert.equal(input.stations[2].to, 2.75);
  group.head_piece.span = [-1, 0.75];
  assert.throws(() => assembly(req), /cover both/);
});

test('mask slide keeps source texels separate from newly uncovered ones and clips the search to the canvas', () => {
  const before = { ...profile(1, () => [2, 10]), entity_id: 'sample' };
  const a = before.evidence;
  Object.assign(a.source, { bounds: [2, 0, 8, 1], nonzero_pixels: 8 });
  a.mask = { part: 'cutout', tile: 'wide' };
  a.masked = { rows: [{ y: 0, spans: [[2, 7]] }], nonzero_pixels: 5 };
  const after = structuredClone(before);
  after.revision = 'copy';
  after.draft = 'trim';
  after.evidence.mask.tile = 'narrow';
  after.evidence.masked = { rows: [{ y: 0, spans: [[4, 10]] }], nonzero_pixels: 6 };
  const mask = structuredClone(after);
  Object.assign(mask.evidence, { ...after.evidence.mask, mask: undefined, masked: undefined,
    mask_consumers: ['face'], source: { rows: [{ y: 0, spans: [[4, 10]] }] } });
  const trial = { active_revision: 'base', operation_id: 'trim',
    entry: { base_revision: 'base', candidate_revision: 'copy', state: 'draft' },
    shape_summary: [{ kind: 'form', source: { ...drawing, part: 'cutout',
      expected_tile: 'wide', tile: 'narrow', mask_consumers: ['face'] } }] };
  const run = range => maskSlide({ kind: 'mask_slide', part: 'face', rep: 'front',
    tile: 'moved', range }, before, trial, after, mask);
  const result = run([-50, 50]);
  assert.deepEqual(result.unchanged, { dx: 0, lost: 2, revealed: 3 });
  assert.equal(result.keep_hidden.dx, 3);
  assert.equal(result.keep_visible.dx, 3);
  assert.equal(result.keep_hidden.task.input.stations[0].shift[0], 3);
  assert.equal(result.keep_hidden.task.input.target.expected_tile, 'ink');
  assert.equal(run([-1, 2]).keep_hidden, null);
  assert.equal(run([-1, 2]).keep_visible.dx, 2);
  assert.throws(() => run([-50, -5]), /canvas/);
  assert.throws(() => run([1, 0]));
  mask.revision = 'old';
  assert.throws(() => run([-5, 5]), /draft/);
  mask.revision = after.revision;
  mask.evidence.source.rows[0].spans = [[4, 6], [8, 10]];
  assert.throws(() => run([-5, 5]), /interval/);
  mask.evidence.source.rows.length = 0;
  assert.throws(() => run([-5, 5]), /row/i);
});


test('explicit disjoint point selections may share a surface, implicit selections may not', () => {
  const choose = region => ({ ...surface, source: { ...surface.source, region } });
  const a = choose({ kind: 'points', ids: ['p', 'q'] });
  const b = choose({ kind: 'points', ids: ['r'] });
  const plan = (...targets) => assembly({ kind: 'assembly', operation_id: 'parts', base_revision: 'base',
    designs: [{ ...full, groups: targets.map(target => ({ targets: [target] })) }] });
  assert.deepEqual(plan(a, b).tasks.map(t => t.input.target), [a, b]);
  for (const other of [surface, choose({ kind: 'neighborhood', seed: 'r', radius: 0.5 }), a]) {
    assert.throws(() => plan(a, other), /repeated/);
    assert.throws(() => plan(other, a), /repeated/);
  }
  assert.throws(() => plan(a, b, choose({ kind: 'points', ids: ['q'] })), /repeated/);
  assert.throws(() => plan(choose({ kind: 'points', ids: ['z', 'z'] })), /repeated/);
  assert.throws(() => plan(choose({ kind: 'points', ids: [] })), /explicit/);
});
