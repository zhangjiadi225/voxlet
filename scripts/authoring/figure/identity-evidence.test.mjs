import assert from 'node:assert/strict';
import test from 'node:test';
import { scoreImport, scoreViews } from './identity-evidence.mjs';

const pt = (x, y) => ({ kind: 'point', patch: 'ink', point_id: `p${x}_${y}` });
const layer = (part, origin, visible = 1, input_index = 0) => ({ part, input_index, origin, visible, excluded: 0 });
const group = (id, cells, pts) => ({ id, cells, particles: pts.map(([x, y]) => pt(x, y)) });
const table = (part, groups) => ({
  entity_id: 'fixture', revision: 'rev1', part,
  pixels: 'front', surface: 'dots', action: '__rest', beat: 0,
  links: { kind: 'groups', groups },
});
const report = ({ layers = [], tables = [], unconfirmed = [] } = {}) => ({
  basis: 'sampled_ink', confirmed: false, source_size: [32, 32], canvas: [32, 32],
  layers, tables, unconfirmed,
});
const singleLayer = (origin, groups, unconfirmed = []) => report({
  layers: [layer('layer0', origin, groups.reduce((n, g) => n + g.cells.length, 0))],
  tables: [table('layer0', groups)],
  unconfirmed,
});
const label = (part, groupId, expected) => ({ part, group: groupId, expected });
const view = (view_deg, visible, observed) => ({ view_deg, visible, observed });

const IMPORT_CASES = [
  ['nonzero origin', singleLayer([10, 20], [group('eyes', [[2, 3], [4, 3]], [[12, 23], [14, 23]])]),
    [label('layer0', 'eyes', [[12, 23], [14, 23]])],
    { correct: 2, wrong: 0, missed: 0, unconfirmed: 0, unknown: 0, exact: true }],
  ['same point on separate layers', report({
    layers: [layer('layer0', [2, 3], 1, 0), layer('layer1', [5, 6], 1, 1)],
    tables: [table('layer0', [group('base', [[3, 3]], [[5, 6]])]), table('layer1', [group('accent', [[0, 0]], [[5, 6]])])],
  }), [label('layer0', 'base', [[5, 6]]), label('layer1', 'accent', [[5, 6]])],
    { correct: 2, wrong: 0, missed: 0, unconfirmed: 0, unknown: 0, exact: true }],
  ['wrong and missed', singleLayer([10, 20], [group('eyes', [[2, 3]], [[12, 23]])]),
    [label('layer0', 'eyes', [[13, 23]])],
    { correct: 0, wrong: 1, missed: 1, unconfirmed: 0, unknown: 0, exact: false }],
  ['unknown ground truth', singleLayer([4, 5], [group('eyes', [[0, 0]], [[4, 5]]), group('mouth', [[1, 0]], [[5, 5]])]),
    [label('layer0', 'eyes', [[4, 5]]), label('layer0', 'mouth', null)],
    { correct: 1, wrong: 0, missed: 0, unconfirmed: 0, unknown: 1, exact: false }],
  ['unconfirmed empty group', singleLayer([4, 5], [group('eyes', [[0, 0]], [[4, 5]])], [{ part: 'layer0', group: 'badge', reason: 'no_visible_ink' }]),
    [label('layer0', 'eyes', [[4, 5]]), label('layer0', 'badge', [])],
    { correct: 1, wrong: 0, missed: 0, unconfirmed: 1, unknown: 0, exact: false }],
  ['empty report and labels', report(), [],
    { correct: 0, wrong: 0, missed: 0, unconfirmed: 0, unknown: 0, exact: false }],
];

const REJECT_CASES = [
  ['forged origin/cell mismatch', singleLayer([10, 20], [group('eyes', [[2, 3]], [[13, 23]])]), [label('layer0', 'eyes', [[13, 23]])]],
  ['duplicate point in layer', singleLayer([10, 20], [group('eyes', [[2, 3], [2, 3]], [[12, 23], [12, 23]])]), [label('layer0', 'eyes', [[12, 23]])]],
];

const VIEW_CASES = [
  ['returned true', [view([0, 0], true, true), view([90, 0], false, false), view([0, 0], true, true)], { correct: 3, wrong: 0, unknown: 0, returned: true }],
  ['returned false', [view([0, 0], true, true), view([90, 0], false, false), view([0, 0], true, false)], { correct: 2, wrong: 1, unknown: 0, returned: false }],
  ['returned null unrepeated', [view([0, 0], true, true), view([90, 0], false, false)], { correct: 2, wrong: 0, unknown: 0, returned: null }],
  ['returned null missing final', [view([0, 0], true, true), view([90, 0], false, false), view([0, 0], true, null)], { correct: 2, wrong: 0, unknown: 1, returned: null }],
  ['unknown truth or observation', [view([0, 0], null, true), view([90, 0], false, null), view([0, 0], null, true)], { correct: 0, wrong: 0, unknown: 3, returned: true }],
  ['empty observations', [], { correct: 0, wrong: 0, unknown: 0, returned: null }],
];

test('scoreImport scores valid reports', () => {
  for (const [name, rep, labels, want] of IMPORT_CASES) assert.deepEqual(scoreImport(rep, labels), want, name);
});

test('scoreImport rejects forged coordinates and duplicate points', () => {
  for (const [name, rep, labels] of REJECT_CASES) assert.throws(() => scoreImport(rep, labels), Error, name);
});

test('scoreViews scores visibility and return checks', () => {
  for (const [name, observations, want] of VIEW_CASES) assert.deepEqual(scoreViews(observations), want, name);
});
