import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { assemblySimilarity, evaluate, summarize } from './evaluate-solid.mjs';
import { contentId, correspondences, mesh } from './evaluate-solid-source.mjs';

// Two instances of a triangle. One is a labeled prop outside the import.
// Twenty-one distinct samples surround the jaw, plus a crown and a sole.
function fixture(t, extensionsRequired) {
  const dir = mkdtempSync(join(tmpdir(), 'solid-audit-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const project = join(dir, 'unit', 'project');
  for (const path of ['records', 'sources/blocks']) mkdirSync(join(project, path), { recursive: true });
  const bytes = value => Buffer.from(JSON.stringify(value));
  const store = (path, data) => {
    const id = contentId(bytes(data));
    writeFileSync(join(project, path, id+'.json'), bytes(data));
    return id;
  };
  const doc = JSON.stringify({ extensionsRequired, scenes: [{ nodes: [0, 1] }], nodes: [{ mesh: 0 }, { mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
    buffers: [{ byteLength: 36 }], bufferViews: [{ buffer: 0, byteLength: 36 }],
    accessors: [{ type: 'VEC3', componentType: 5126, bufferView: 0, count: 3 }] });
  const n = Math.ceil(doc.length/4)*4, glb = Buffer.alloc(n+64);
  [0x46546c67, 2, glb.length, n, 0x4e4f534a].forEach((x, i) => glb.writeUInt32LE(x, i*4));
  glb.write(doc.padEnd(n), 20);
  glb.writeUInt32LE(36, n+20);
  glb.writeUInt32LE(0x004e4942, n+24);
  [0, 4, 0, 0, 2.5, 0, 0, 0, 1].forEach((x, i) => glb.writeFloatLE(x, n+28+4*i));
  writeFileSync(join(dir, 'unit.glb'), glb);
  const label = { id: 'unit', file: 'unit.glb', sha256: createHash('sha256').update(glb).digest('hex'),
    crown_y: 4, sole_y: 0, jaw_y: 2.5, reference_vertex: { node: 0, vertex: 1, xyz: [0, 2.5, 0] }, excluded_gear_nodes: [1] };
  const source_content_id = contentId(glb);
  const tri = { node_idx: 0, mesh_idx: 0, primitive_idx: 0, triangle_idx: 0, vertex_indices: [0, 1, 2] };
  const samples = [[1, 0, 0], [0, 0, 1], ...Array.from({ length: 21 }, (_, i) => [0, 1-i/8192, i/8192])]
    .map(barycentric => ({ tri, barycentric }));
  const meta = { coord_transform: 'gltf_yup_to_voxlet_zup_rot_x_90', units_scale: 1, origin_offset: [0, 0, 0],
    source_content_id, samples };
  const bits = x => { const b = Buffer.alloc(4); b.writeFloatBE(x); return b.toString('hex'); };
  function draft(shift) {
    const points = Object.fromEntries(samples.map(({ barycentric: [a, b, c] }) =>
      ['n0_m0_p0_t0_'+bits(b)+'_'+bits(c), { pos: [0, -c, 4*a+2.5*b-(b ? shift : 0)] }]));
    const shape = { kind: 'points', points };
    const patch = { shape, center: [0, 0, 0], rotation_deg: [0, 0, 0], material: { rgb: [1, 2, 3] } };
    const source = { actions: {}, parts: { body: {} }, model_provenance: meta, representations: { solid: {
      nodes: { body: { offset: [0, 0, 0], patches: { p: patch } } } } } };
    const revision = contentId(bytes(source)), block = store('sources/blocks', points);
    shape.points = {};
    const groups = [{ rep: 'solid', part: 'body', patch: 'p', blocks: [block] }];
    writeFileSync(join(project, 'sources', revision+'.json'), bytes({ source_chunks: 1, revision, source, groups }));
    const representations = { solid: { kind: 'surface', asset: { revision } } };
    return { revision, representations, block, record: store('records', { build: { representations } }) };
  }
  const base = draft(0), direct = draft(.25), fitted = draft(.5);
  const score = (d, loss) => ({ ...d, loss, terms: { shared_gap: 0 } });
  const candidates = { direct: score(direct, .3), proportional: score(draft(.375), .2),
    matched: score(draft(.125), .25), probe: score(draft(.1875), .15), fitted: score(fitted, .1) };
  const operations = {};
  for (const [key, d] of Object.entries(candidates)) operations[key] = { state: 'draft', eligible: true,
    base_revision: base.revision, candidate: d.record, candidate_revision: d.revision };
  writeFileSync(join(project, 'entity-build.json'), bytes({ representations: base.representations,
    repository: { history: [base.record], operations } }));
  const summary = { status: 'draft', base, source_content_id, target_heads: 2, winner: 'fitted',
    measurement: { head_end: .99 }, candidates: { direct, fitted } };
  const run = (overrides = {}, patch = {}) => {
    writeFileSync(join(dir, 'unit', 'summary.json'), bytes({ ...summary, ...patch }));
    return evaluate([{ ...label, ...overrides }], dir, dir, 2);
  };
  return { run, project, fitted, glb, meta, candidates };
}

test('real draft displacement is independent of the predicted chin, with gear and omissions separated', t => {
  const { run } = fixture(t);
  const good = run(), row = good.cases[0];
  assert.deepEqual(row.errors, {});
  assert.deepEqual(row.omitted_nodes, [1]);
  assert.deepEqual(row.missing_character_nodes, []);
  assert.equal(row.anchors.jaw.direct.head_fraction, .4375);
  assert.equal(row.anchors.jaw.winner.head_fraction, .5);
  assert.equal(good.totals.jaw.all.winner.substantiated_within_04, 1);
  assert.equal(good.totals.assembly.all.winner.labeled, 0);
  const shared = run({ head_assembly_bottom_y: 2.5 }).totals.assembly_similarity;
  assert.equal(shared.all.winner.requested.mae, 0);
  assert.equal(shared.extensions.denominator, 0);
  const missing = run({ excluded_gear_nodes: [] });
  assert.deepEqual(missing.incomplete_characters, ['unit']);
  assert.deepEqual(missing.completeness, { denominator: 1, inspected: 1, complete: 0, incomplete: 1,
    missing_nodes: 1, uninspected: 0 });
  assert.equal(missing.totals.jaw.all.winner.substantiated_within_04, 0);
  assert.equal(missing.totals.jaw.all.paired_comparison.substantiated.n, 0);
  const unsupported = run({ reference_vertex: null });
  assert.equal(unsupported.cases[0].anchors.jaw.winner.local_supported, false);
  assert.equal(unsupported.cases[0].anchors.jaw.winner.local_support_issue, 'missing_reference_vertex');
  assert.equal(unsupported.totals.jaw.all.winner.missing_reference_vertex, 1);
  assert.deepEqual(row.missing_reference, ['head_assembly_bottom_y']);
  assert.equal(good.recognition.fixed_paired.mae, .125);
  const absent = run({}, { measurement: {} }).recognition;
  assert.deepEqual([absent.eligible, absent.missed, absent.coverage, absent.n, absent.fixed_paired.n], [1, 1, 0, 0, 0]);
});

test('family and first-two comparisons use recorded loss, never the independent jaw error', t => {
  const { run, candidates } = fixture(t);
  const report = run({ head_assembly_bottom_y: 2.5 }, { candidates, direct_best: 'proportional', shaped_best: 'fitted' });
  const { selection, anchors: { jaw }, errors } = report.cases[0];
  assert.deepEqual(errors, {});
  assert.equal(selection.direct_two, 'proportional');
  assert.equal(selection.shaped_two, 'probe');
  assert.equal(jaw.winner, jaw.shaped_best);
  assert.equal(jaw.direct_best, jaw.direct_two);
  const { direct_best_to_shaped_best: full, first_two: pair } = report.totals.jaw.all;
  assert.equal(full.improved, 1);
  assert.equal(pair.worse, 1);
  assert.equal(pair.direct_two.mae, .03125);
  assert.equal(pair.shaped_two.mae, .078125);
  assert.equal(pair.substantiated.n, 1);
  assert.equal(report.totals.assembly_similarity.all.first_two.worse, 1);
  assert.equal(report.selection.fallback, 0);
});

test('refused or unsafe slots stay spent even when a later protected draft succeeds', t => {
  const { run, candidates: { matched, probe, ...others } } = fixture(t);
  const unsafe = { ...matched, loss: 0, terms: { shared_gap: .0101 } };
  const report = run({}, { candidates: { ...others, matched: unsafe }, rejected: { probe: 'infeasible' } });
  const { direct_best_to_shaped_best: full, first_two: pair } = report.totals.jaw.all;
  assert.equal(full.n, 1);
  assert.deepEqual([pair.denominator, pair.n, pair.direct_two_only, pair.neither], [1, 0, 1, 0]);
  assert.equal(report.selection.slots.matched.unsafe, 1);
  assert.equal(report.selection.slots.probe.rejected, 1);
  assert.equal(report.selection.missing.shaped_two, 1);
  const one = run({}, { candidates: { ...others, matched, probe }, excluded: ['probe'] });
  assert.equal(one.cases[0].selection.shaped_two, 'matched');
  assert.equal(one.selection.slots.probe.unsafe, 1);
});

test('a direct-family fallback stays out of the protected branch and stale selections cannot be substituted', t => {
  const { run, candidates } = fixture(t);
  candidates.proportional.loss = .01;
  const report = run({}, { candidates, winner: 'proportional' });
  assert.equal(report.selection.fallback_to_proportional, 1);
  assert.equal(report.selection.fallback, 1);
  assert.equal(report.cases[0].selection.shaped_best, 'fitted');
  assert.equal(report.totals.jaw.all.direct_best_to_shaped_best.improved, 1);
  const stale = run({}, { candidates, winner: 'proportional', shaped_best: 'proportional' });
  assert.match(stale.cases[0].errors.shaped_best, /disagrees/);
  assert.equal(stale.totals.jaw.all.direct_best_to_shaped_best.direct_best_only, 1);
  assert.equal(stale.totals.jaw.all.first_two.n, 1);
});

test('one stale draft invalidates every role it serves without re-ranking the surviving trials', t => {
  const { run, candidates } = fixture(t);
  candidates.proportional.loss = .01;
  candidates.proportional.revision = 'stale';
  const report = run({}, { candidates, winner: 'proportional' });
  const { selection, errors } = report.cases[0];
  assert.equal(selection.direct_two, 'proportional');
  for (const name of ['winner', 'direct_best', 'direct_two']) assert.match(errors[name], /Stale candidate/);
  const { paired_comparison, first_two, direct_best_to_shaped_best } = report.totals.jaw.all;
  assert.equal(paired_comparison.direct_only, 1);
  assert.equal(first_two.shaped_two_only, 1);
  assert.equal(direct_best_to_shaped_best.shaped_best_only, 1);
});

test('assembly similarity preserves the original extension and separates unsupported or infeasible targets', () => {
  const measured = { local_supported: true, review_needed: false, head_fraction: .75, local_fraction: .74 };
  const jaw = { q: .25, winner: measured, direct: measured };
  const assembly = { q: .375, winner: measured, direct: { ...measured, local_supported: false } };
  const result = assemblySimilarity({ jaw, assembly }, 2);
  assert.equal(result.target_fraction, .75);
  assert.equal(result.winner.requested_abs_error, 0);
  assert.ok(Math.abs(result.winner.local_abs_error-.01) < 1e-10);
  assert.equal(result.direct, undefined);
  const beyond = assemblySimilarity({ jaw, assembly: { ...assembly, q: .75 } }, 2);
  assert.equal(beyond.target_fraction, 1.5);
  assert.equal(beyond.beyond_sole, true);
  assert.equal(beyond.winner, undefined);
  assert.equal(assemblySimilarity({ jaw }, 2), null);
});

test('stale inputs, wrong triangles and altered candidate blocks cannot become successful readings', t => {
  const { run, glb, meta, project, fitted } = fixture(t);
  assert.match(run({ sha256: 'wrong' }).cases[0].errors.source, /reference GLB/);
  assert.match(run({}, { target_heads: 3 }).cases[0].errors.source, /trial target/);
  assert.match(run({}, { status: 'refused' }).cases[0].errors.winner, /did not select/);
  const stale = run({}, { candidates: { fitted: { revision: 'wrong' } } });
  assert.match(stale.cases[0].errors.winner, /Stale candidate/);
  assert.match(run({ reference_vertex: { node: 0, vertex: 0, xyz: [0, 2.5, 0] } }).cases[0].errors.jaw, /source vertex/);
  meta.samples[0].tri.vertex_indices = [1, 0, 2];
  assert.throws(() => correspondences(mesh(glb), { meta }), /triangle vertices/);
  writeFileSync(join(project, 'sources/blocks', fitted.block+'.json'), '{}');
  const report = run();
  assert.match(report.cases[0].errors.winner, /Changed repository/);
  assert.equal(report.totals.jaw.all.paired_comparison.direct_only, 1);
  assert.equal(report.totals.jaw.all.paired_comparison.n, 0);
});

test('missing labels and runs stay in the denominator without manufacturing pairs', () => {
  const label = { id: 'unknown', split: 'held', file: 'absent.glb' };
  const report = evaluate([label, { id: 'other' }], import.meta.filename, import.meta.filename, 2, { split: 'held' });
  assert.equal(report.statuses.missing, 1);
  assert.equal(report.completeness.uninspected, 1);
  assert.equal(report.selection.slots.matched.missing, 1);
  assert.equal(report.totals.jaw.all.first_two.neither, 1);
  assert.equal(report.totals.jaw.all.winner.missing, 1);
  assert.throws(() => evaluate([label, label], '.', '.'), /duplicate/);
  assert.throws(() => evaluate([label], '.', '.', 2, { prefix: 'none' }), /Empty/);
  const result = x => ({ requested_abs_error: x, bounded_abs_error: x });
  const { winner, paired_comparison: p } = summarize([null, {}, { winner: result(.02) }, { direct: result(.04) },
    { direct: result(.08), winner: result(.03) }, { direct: result(.01), winner: result(.04) }]);
  assert.deepEqual([p.n, p.winner_only, p.direct_only, p.neither, p.improved, p.worse], [2, 1, 1, 2, 1, 1]);
  assert.equal(winner.denominator, 6);
  assert.equal(winner.requested.p90, .038);
});

test('material-only extensions preserve a vertex reference while unknown geometry remains blocked', t => {
  const a = fixture(t, ['KHR_materials_unlit', 'KHR_texture_transform']);
  assert.doesNotThrow(() => mesh(a.glb));
  const b = fixture(t, ['EXT_meshopt_compression']);
  assert.throws(() => mesh(b.glb), /Unsupported GLB layout/);
});
