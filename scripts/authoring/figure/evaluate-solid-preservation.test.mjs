import assert from 'node:assert/strict';
import test from 'node:test';
import { compare, evaluate, preservation, upperBands } from './evaluate-solid-preservation.mjs';

const tetrahedron = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1]];
const close = (x, expected) => assert.ok(Math.abs(x-expected) < 1e-12, x+' != '+expected);

test('translation and uniform scaling preserve shape, a depth stretch changes distances and depth only', () => {
  const a = tetrahedron, uniform = preservation(a, a.map(p => p.map(x => 2*x+7)));
  close(uniform.distance_error, 0);
  close(uniform.width_height_error, 0);
  close(uniform.depth_height_error, 0);
  const b = preservation(a, a.map(([x, y, z]) => [x, y, 2*z]));
  assert.equal(b.pairs, 6);
  // Independent six-edge calculation: lengths (1,1,1,√2,√2,√2) vs (1,1,2,√2,√5,√5).
  close(b.distance_error, Math.sqrt(2-2*(6+2*Math.sqrt(10))/Math.sqrt(9*18)));
  close(b.depth_height_change, 1);
  close(b.depth_height_error, Math.log(2));
  close(b.width_height_error, 0);
});

test('matching axis spans cannot conceal a change in distances between the same source IDs', () => {
  const [a, b, c, d] = tetrahedron, p = preservation(tetrahedron, [b, a, c, d]);
  assert.ok(p.distance_error > 0);
  assert.equal(p.width_height_error, 0);
  assert.equal(p.depth_height_error, 0);
  const flat = preservation(tetrahedron, tetrahedron.map(([x, y]) => [x, y, 0]));
  assert.equal(flat.depth_height_error, null);
  assert.ok(flat.distance_error > 0);
  assert.throws(() => preservation([], []), /Missing/);
  assert.throws(() => preservation(tetrahedron, tetrahedron.map(() => a)), /Collapsed/);
});

test('sensitivity bands use original heights including jaw and crown, with no invented uncertainty', () => {
  const body = [0, 1.5, 2, 2.5, 4, 5].map(y => ({ xyz: [0, y, 0] }));
  const label = { sole_y: 0, crown_y: 4, jaw_y: 2 };
  assert.deepEqual(upperBands(body, label), { jaw: body.slice(2, 5) });
  const bands = upperBands(body, { ...label, jaw_review_band_y: .5 });
  assert.deepEqual(bands, { jaw: body.slice(2, 5), high_jaw: body.slice(3, 5), low_jaw: body.slice(1, 5) });
});

test('dense source strata cap the number of pairs while keeping the full sample count', () => {
  const dense = Array.from({ length: 6000 }, (_, i) => [i%5, i%19, i]);
  const result = preservation(dense, dense.map(p => p.map(x => x*2)));
  assert.equal(result.points, 6000);
  assert.equal(result.distance_points, 5793);
  assert.ok(result.pairs <= 2**24);
  close(result.distance_error, 0);
});

test('pairs retain failures, ties and missing sensitivity, weighting observed artists equally', () => {
  const row = (id, artist, a, b) => ({ id, artist, readings: {
    proportional: { jaw: { distance_error: a } }, winner: { jaw: { distance_error: b } } } });
  const rows = [row('a1', 'A', .3, .1), row('a2', 'A', .2, .2),
    row('b1', 'B', .2, .4), row('c1', 'C', null, .4), { id: 'd1' }];
  const s = compare(rows, 'proportional', 'jaw', 'distance_error');
  assert.deepEqual([s.denominator, s.n, s.improved, s.worse, s.tied], [5, 3, 1, 1, 1]);
  assert.deepEqual(s.missing, ['c1', 'd1']);
  assert.deepEqual(s.worse_ids, ['b1']);
  close(s.mean_reduction, 0);
  close(s.macro.mean_reduction, -.05);
  assert.equal(compare(rows, 'proportional', 'low_jaw', 'distance_error').n, 0);
});

test('unreadable selected inputs stay in the denominator and cannot yield a score', () => {
  const inputs = [{ id: 'a', file: 'missing.glb' }, { id: 'b' }];
  const result = evaluate(inputs, import.meta.filename, import.meta.filename, 2.3, { prefix: 'a' });
  assert.equal(result.denominator, 1);
  assert.ok(result.cases[0].errors.source);
  const s = result.totals.jaw.direct_to_winner.distance_error;
  assert.deepEqual(s.missing, ['a']);
  assert.equal(s.winner, null);
  assert.throws(() => evaluate(inputs, '.', '.', 2.3, { prefix: 'a', split: 'b' }), /Choose one/);
});
