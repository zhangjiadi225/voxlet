// node evaluate-solid.mjs labels.json input-dir runs-dir [heads=2.3] [--split NAME | --prefix PREFIX]
// Node 22+. Read only. Label the GLB default pose in original Y-up coordinates.
// Each sample needs id, file (basename), sha256, crown_y, sole_y and jaw_y or
// head_assembly_bottom_y. Exclude gear via excluded_gear_nodes. For local
// evidence supply reference_vertex / assembly_vertex {node,primitive,vertex,xyz}.
// Labels define the denominator. Runs live under runs-dir/<id>/{summary.json,project/}.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { contentId, correspondences, mesh, surface } from './evaluate-solid-source.mjs';

const json = path => JSON.parse(readFileSync(path));
const sha = data => createHash('sha256').update(data).digest('hex');
const finite = Number.isFinite;
const count = (list, f) => list.filter(f).length;
const distance = (a, b) => Math.hypot(...a.map((x, i) => x-b[i]));
const mean = a => a.length ? a.reduce((x, y) => x+y)/a.length : null;
const modes = { jaw: 'jaw_y', assembly: 'head_assembly_bottom_y' };
const directSlots = ['direct', 'proportional'], shapedSlots = ['matched', 'probe'];
const plannedSlots = [...directSlots, ...shapedSlots];
const extraRoles = ['direct_best', 'shaped_best', 'direct_two', 'shaped_two'];

// Reproduce solve.mjs's ranking from the recorded objective, before looking
// at any reference. Every failure still consumes its original slot.
function selection(summary, errors) {
  const { candidates = {}, rejected = {}, excluded = [] } = summary ?? {};
  function state(tag) {
    if (Object.hasOwn(rejected, tag)) return 'rejected';
    const c = candidates[tag];
    if (!c) return 'missing';
    const gap = c.terms?.shared_gap;
    if (excluded.includes(tag) || gap > .01 || c.terms?.shoulder_gap > .01 ||
        c.blocked || c.wrists?.some(w=>!w.safe)) return 'unsafe';
    if (!finite(gap) || gap < 0 || !finite(c.loss) || c.loss < 0) return 'unscored';
    return 'eligible';
  }
  const slots = Object.fromEntries(plannedSlots.map(tag => [tag, state(tag)]));
  const best = tags => tags.filter(tag => state(tag) === 'eligible')
    .sort((a, b) => candidates[a].loss-candidates[b].loss)[0] ?? null;
  function recorded(role, tags) {
    const chosen = best(tags);
    // Older summaries only persisted the scores. Never repair a conflicting
    // explicit winner by silently switching to a different draft.
    if (summary && Object.hasOwn(summary, role) && summary[role] !== chosen) {
      errors[role] = 'Recorded selection disagrees with eligible candidates';
      return null;
    }
    return chosen;
  }
  return { slots, direct_best: recorded('direct_best', directSlots),
    shaped_best: recorded('shaped_best', Object.keys(candidates).filter(tag => !directSlots.includes(tag))),
    direct_two: best(directSlots), shaped_two: best(shapedSlots),
    fallback: directSlots.includes(summary?.winner) ? summary.winner : null };
}

function quantile(values, p) {
  if (!values.length) return null;
  const a = values.toSorted((x, y) => x-y), i = p*(a.length-1), j = Math.floor(i);
  return a[j]+(i-j)*(a[Math.ceil(i)]-a[j]);
}

function reference(label, parts, mode, target) {
  const { crown_y: top, sole_y: bottom } = label, y = label[modes[mode]], height = top-bottom;
  if (y == null) return null;
  assert.ok([top, bottom, y].every(finite) && bottom < y && y < top, 'Bad reference order');
  const q = (top-y)/height, ratio = target/q;
  let vertex = mode === 'jaw' ? label.reference_vertex : label.assembly_vertex;
  if (!vertex && y === label.jaw_y) vertex = label.reference_vertex;
  // A labeled assembly plane may have no explicit local vertex. Look only
  // on the annotated nodes for a vertex exactly at that level.
  if (!vertex && mode === 'assembly' && y !== label.jaw_y) {
    const nodes = [label.head_only_node, ...(label.additional_head_nodes ?? [])].filter(Number.isInteger);
    if (!nodes.length) nodes.push(label.body_node);
    let best = Infinity;
    for (const node of nodes.sort((a, b) => a-b))
      for (const [primitive, p] of (parts.get(node) ?? []).entries())
        for (const i of [...p.used].sort((a, b) => a-b)) {
          const gap = Math.abs(p.xyz[i][1]-y);
          if (gap < best && gap <= height*1e-6) {
            best = gap;
            vertex = { node, primitive, vertex: i, xyz: p.xyz[i], from_level: true };
          }
        }
  }
  if (vertex) {
    const p = parts.get(vertex.node)?.[vertex.primitive ?? 0];
    assert.ok(Array.isArray(vertex.xyz) && vertex.xyz.length === 3 && vertex.xyz.every(finite) &&
      p?.used.has(vertex.vertex) && !label.excluded_gear_nodes?.includes(vertex.node) &&
      distance(p.xyz[vertex.vertex], vertex.xyz) <= height*1e-6 &&
      Math.abs(y-vertex.xyz[1]) <= height*1e-6, 'Label does not match a source vertex');
  }
  return { y, q, vertex, ratio, initial_abs_error: Math.abs(q-target),
    step: ratio >= .55 && ratio <= 1.70 && target <= .72, step_q: Math.min(.72, 1.70*q, Math.max(.55*q, target)) };
}

function extent(points, surface) {
  let low = Infinity, high = -Infinity;
  for (const { key } of points) {
    const y = surface.points.get(key).xyz[1];
    low = Math.min(low, y);
    high = Math.max(high, y);
  }
  assert.ok(high > low, 'Missing or collapsed height');
  return { low, high, height: high-low };
}

// Follow *the same* stable points and difference normalized heights. This
// cancels the initial sampling offset without consulting the fitted chin.
function measure(anchor, target, body, all, base, trial, height, incomplete) {
  const { q, y, vertex } = anchor;
  const start = extent(body, base), end = extent(body, trial);
  const fraction = (s, e, key) => (e.high-s.points.get(key).xyz[1])/e.height;
  const shift = ({ key }) => fraction(trial, end, key)-fraction(base, start, key);
  const dy = p => Math.abs(p.xyz[1]-y)/height;
  const level = body.toSorted((a, b) => dy(a)-dy(b)).slice(0, 21);
  const changes = level.map(shift);
  const head = q+quantile(changes, .5);
  assert.ok(head > 0 && head <= 1, 'Invalid transferred height');
  const dist = p => distance(p.xyz, vertex.xyz)/height;
  const near = vertex ? body.filter(p => p.node === vertex.node && p.primitive === (vertex.primitive ?? 0))
    .sort((a, b) => dist(a)-dist(b)).slice(0, 9) : [];
  const local = near.length ? q+quantile(near.map(shift), .5) : null;
  const supported = !!near.length && dist(near[0]) <= .04;
  const a = extent(all, base), b = extent(all, trial);
  const top = (b.high-a.high)/a.height, sole = (b.low-a.low)/a.height;
  const bodyTop = (end.high-start.high)/start.height, bodySole = (end.low-start.low)/start.height;
  const fixed = Math.max(Math.abs(top), Math.abs(sole), Math.abs(bodyTop), Math.abs(bodySole)) <= 1e-5;
  const spread = quantile(changes, .9)-quantile(changes, .1);
  return { revision: trial.revision, record: trial.record, head_fraction: head, heads_tall: 1/head,
    requested_abs_error: Math.abs(head-target), bounded_abs_error: Math.abs(head-anchor.step_q),
    local_fraction: local, local_supported: supported, nearest_source_node_distance: near.length ? dist(near[0]) : null,
    local_window_distance: near.length ? dist(near.at(-1)) : null,
    local_support_issue: !vertex ? 'missing_reference_vertex' : !near.length ? 'unsampled_reference_primitive'
      : !supported ? 'distant_reference_sample' : near.length < 9 ? 'sparse_reference_samples' : null,
    nearest_sample_id: level[0].key, nearest_local_id: near[0]?.key,
    level_window_distance: dy(level.at(-1)), level_shift_p90_p10: spread,
    top_shift_height: top, sole_shift_height: sole, fixed_extrema: fixed,
    body_top_shift_height: bodyTop, body_sole_shift_height: bodySole,
    review_needed: incomplete || !fixed || !supported || level.length < 21 || near.length < 9 ||
      dy(level.at(-1)) > .01 || spread > .02 || Math.abs(local-head) > .02 };
}

// Shared with the preservation audit. Only the raw source and bound drafts
// are read here. Ranking and detection belong to their respective reports.
export function readSolidSource(label, inputs, runs, heads) {
  const { id, artist, file, crown_y: top, sole_y: bottom, excluded_gear_nodes: gear = [] } = label;
  const height = top-bottom, target = 1/heads, dir = join(runs, id), project = join(dir, 'project');
  const row = { id, artist, status: 'missing', anchors: {}, errors: {},
    missing_reference: Object.values(modes).filter(key => label[key] == null) };
  let summary;
  try {
    const path = join(dir, 'summary.json');
    summary = existsSync(path) ? json(path) : null;
    if (summary) Object.assign(row, { status: summary.status, reasons: summary.reasons, error: summary.error, winner: summary.winner });
    assert.match(file, /^[^/\\]+\.glb$/i);
    const bytes = readFileSync(join(inputs, file));
    assert.equal(sha(bytes), label.sha256, 'Wrong reference GLB');
    row.sha256 = label.sha256;
    const sourceId = contentId(bytes);
    if (label.source_content_id != null) assert.equal(sourceId, label.source_content_id, 'Wrong label source ID');
    const parts = mesh(bytes);
    let low = Infinity, high = -Infinity;
    for (const [node, primitives] of parts) if (!gear.includes(node))
      for (const p of primitives) for (const i of p.used) {
        low = Math.min(low, p.xyz[i][1]);
        high = Math.max(high, p.xyz[i][1]);
      }
    assert.ok(gear.every(i => parts.has(i)) && finite(top) && finite(bottom) && height > 0 &&
      Math.max(Math.abs(low-bottom), Math.abs(high-top)) <= height*1e-5, 'Mismatched crown, sole or gear');
    for (const mode in modes) {
      try { row.anchors[mode] = reference(label, parts, mode, target); }
      catch (e) { row.errors[mode] = e.message; }
    }
    if (!summary?.base) {
      assert.ok(!summary?.winner, 'Selected run has no base');
      return { row, summary };
    }
    assert.equal(summary.source_content_id, sourceId, 'Wrong run source');
    if (summary.requested_heads != null) assert.equal(summary.requested_heads, heads, 'Wrong requested target');
    if (summary.winner || Object.keys(summary.candidates ?? {}).length || summary.target_heads != null)
      assert.equal(summary.target_heads, heads, 'Wrong trial target');
    const index = json(join(project, 'entity-build.json'));
    const base = surface(project, index, summary);
    assert.equal(base.meta.source_content_id, sourceId, 'Wrong imported source');
    const all = correspondences(parts, base), body = all.filter(p => !gear.includes(p.node));
    const gaps = all.map(p => p.gap/height);
    row.source_gap_max = quantile(gaps, 1);
    row.source_gap_p95 = quantile(gaps, .95);
    assert.ok(row.source_gap_max < .001, 'Sample disagrees with original triangle');
    row.sample_count = all.length;
    row.source_revision = base.revision;
    const present = new Set(all.map(p => p.node));
    row.omitted_nodes = [...parts.keys()].filter(n => !present.has(n)).sort((a, b) => a-b);
    row.missing_character_nodes = row.omitted_nodes.filter(n => !gear.includes(n));
    const sampled = new Set(body.map(p => [p.node, p.primitive].join('/')));
    row.unsampled_character_primitives = [...parts].filter(([n]) => !gear.includes(n))
      .flatMap(([n, ps]) => ps.map((_, k) => [n, k].join('/'))).filter(k => !sampled.has(k));
    return { row, summary, index, project, base, all, body, height, target };
  } catch (e) {
    row.errors.source = e.message;
    return { row, summary };
  }
}

export function readSolidTrial({ project, index, summary, base }, tag) {
  assert.ok(typeof tag === 'string' && Object.hasOwn(summary.candidates ?? {}, tag), 'Missing candidate');
  const trial = surface(project, index, summary, tag);
  assert.deepEqual(trial.meta, base.meta, 'Draft provenance changed');
  assert.equal(base.points.size, trial.points.size, 'Changed point count');
  for (const [key, p] of base.points) {
    const t = trial.points.get(key);
    assert.ok(t && p.part === t.part && p.patch === t.patch, 'Missing or reassigned point');
    assert.deepEqual(p.material, t.material, 'Changed point material');
  }
  return trial;
}

function sample(label, inputs, runs, heads) {
  const source = readSolidSource(label, inputs, runs, heads);
  const { row, summary, base, all, body, height, target } = source;
  try {
    if (summary !== undefined) row.selection = selection(summary, row.errors);
    if (!base) return row;
    const detected = summary.measurement?.head_end;
    if (finite(detected) && detected > 0 && detected < 1 && row.anchors.jaw)
      row.recognition_abs_error = Math.abs(detected-row.anchors.jaw.q);
    if (summary.baseline != null) assert.equal(summary.baseline, 'direct', 'Wrong direct baseline');
    // A tag can serve several comparisons. Verify its operation, blocks and
    // correspondences just once, including when the read fails.
    const byTag = new Map();
    const roles = { direct: summary.candidates?.direct && 'direct', winner: summary.winner };
    for (const role of extraRoles) roles[role] = row.selection[role];
    for (const [role, tag] of Object.entries(roles)) {
      if (!tag) continue;
      if (role === 'winner' && !['review', 'draft'].includes(summary.status)) {
        row.errors.winner = 'Run did not select a draft';
        continue;
      }
      if (!byTag.has(tag)) byTag.set(tag, []);
      byTag.get(tag).push(role);
    }
    for (const [tag, names] of byTag) {
      try {
        const trial = readSolidTrial(source, tag);
        for (const [name, anchor] of Object.entries(row.anchors)) if (anchor) {
          try {
            const reading = measure(anchor, target, body, all, base, trial, height, !!row.unsampled_character_primitives.length);
            for (const role of names) anchor[role] = reading;
          } catch (e) { for (const role of names) row.errors[name+'_'+role] = e.message; }
        }
      } catch (e) { for (const role of names) row.errors[role] = e.message; }
    }
  } catch (e) { row.errors.source = e.message; }
  return row;
}

function scores(errors) {
  return { n: errors.length, mae: mean(errors), median: quantile(errors, .5), p90: quantile(errors, .9),
    max: quantile(errors, 1), exact: count(errors, x => x <= .01), within_04: count(errors, x => x <= .04),
    borderline: count(errors, x => x > .04 && x <= .06), over_06: count(errors, x => x > .06) };
}

function pairedComparison(rows, from = 'direct', to = 'winner') {
  const pairs = rows.filter(a => a?.[from] && a[to]);
  function compare(data) {
    const errors = role => data.map(a => a[role].requested_abs_error);
    const delta = data.map(a => a[from].requested_abs_error-a[to].requested_abs_error);
    return { n: data.length, [from]: scores(errors(from)), [to]: scores(errors(to)), mean_error_reduction: mean(delta),
      improved: count(delta, x => x > 1e-6), worse: count(delta, x => x < -1e-6), tied: count(delta, x => Math.abs(x) <= 1e-6) };
  }
  return { denominator: rows.length, labeled: count(rows, Boolean), ...compare(pairs),
    [from+'_only']: count(rows, a => a?.[from] && !a[to]), [to+'_only']: count(rows, a => a?.[to] && !a[from]),
    neither: count(rows, a => !a?.[from] && !a?.[to]),
    substantiated: compare(pairs.filter(a => !a[from].review_needed && !a[to].review_needed)) };
}

function comparisons(rows) {
  return { paired_comparison: pairedComparison(rows),
    direct_best_to_shaped_best: pairedComparison(rows, 'direct_best', 'shaped_best'),
    first_two: pairedComparison(rows, 'direct_two', 'shaped_two') };
}

export function summarize(rows) {
  const stats = role => {
    const data = rows.map(a => a?.[role]).filter(Boolean);
    return { denominator: rows.length, labeled: count(rows, Boolean), read: data.length, missing: rows.length-data.length,
      requested: scores(data.map(a => a.requested_abs_error)), bounded: scores(data.map(a => a.bounded_abs_error)),
      fixed_extrema: count(data, a => a.fixed_extrema), source_local_support: count(data, a => a.local_supported),
      missing_reference_vertex: count(rows, a => a && !a.vertex),
      review_needed: count(data, a => a.review_needed),
      substantiated_within_04: count(data, a => !a.review_needed && a.requested_abs_error <= .04) };
  };
  return { direct: stats('direct'), winner: stats('winner'), ...comparisons(rows) };
}

// Keep the source assembly-to-jaw ratio when scaling the face. An assembly
// ending below the original sole cannot keep that ratio AND the fixed bounds.
export function assemblySimilarity({ jaw, assembly }, heads) {
  if (!jaw || !assembly) return null;
  const target = assembly.q / jaw.q / heads;
  const result = { target_fraction: target, beyond_sole: target > 1, extends_below_jaw: assembly.q > jaw.q };
  if (result.beyond_sole) return result;
  for (const role of ['direct', 'winner', ...extraRoles]) {
    const face = jaw[role], piece = assembly[role];
    if (!face?.local_supported || !piece?.local_supported || face.review_needed || piece.review_needed) continue;
    result[role] = { requested_abs_error: Math.abs(piece.head_fraction-target),
      local_abs_error: Math.abs(piece.local_fraction-target) };
  }
  return result;
}

function similarityStats(rows) {
  const stats = role => {
    const data = rows.map(a => a?.[role]).filter(Boolean);
    return { read: data.length, missing: rows.length-data.length,
      requested: scores(data.map(a => a.requested_abs_error)), local: scores(data.map(a => a.local_abs_error)) };
  };
  return { denominator: rows.length, labeled: count(rows, Boolean), beyond_sole: count(rows, a => a?.beyond_sole),
    direct: stats('direct'), winner: stats('winner'), ...comparisons(rows) };
}

function selectionStats(cases) {
  const slots = {}, missing = { winner: count(cases, c => !c.winner) };
  for (const tag of plannedSlots) {
    const counts = { eligible: 0, rejected: 0, unsafe: 0, unscored: 0, missing: 0 };
    for (const c of cases) counts[c.selection?.slots[tag] ?? 'missing']++;
    slots[tag] = counts;
  }
  for (const role of extraRoles) missing[role] = count(cases, c => !c.selection?.[role]);
  return { denominator: cases.length, slots, missing,
    fallback: count(cases, c => c.selection?.fallback),
    fallback_to_direct: count(cases, c => c.selection?.fallback === 'direct'),
    fallback_to_proportional: count(cases, c => c.selection?.fallback === 'proportional') };
}

export function selectLabels(labels, heads, split, prefix) {
  assert.ok(finite(heads) && heads > 1, 'Invalid head count');
  assert.ok(!(split && prefix) && split !== '' && prefix !== '', 'Choose one split or prefix');
  const selected = labels.filter(l => split ? l.split === split : !prefix || l.id.startsWith(prefix));
  assert.ok(selected.length && new Set(selected.map(l => l.id)).size === selected.length, 'Empty or duplicate sample IDs');
  for (const l of selected) assert.match(l.id, /^[\w-]+$/);
  return selected;
}

export function evaluate(labels, inputs, runs, heads = 2.3, { split, prefix } = {}) {
  const selected = selectLabels(labels, heads, split, prefix);
  const cases = selected.map(l => sample(l, inputs, runs, heads));
  const measured = cases.filter(c => finite(c.recognition_abs_error));
  const eligible = count(cases, c => c.anchors.jaw);
  const inspected = cases.filter(c => c.unsampled_character_primitives);
  const incomplete = inspected.filter(c => c.unsampled_character_primitives.length);
  const totals = {}, artists = Object.groupBy(cases.filter(c => c.artist), c => c.artist);
  for (const mode in modes) {
    const rows = cases.map(c => c.anchors[mode]);
    const byArtist = Object.fromEntries(Object.entries(artists).map(([artist, cs]) =>
      [artist, summarize(cs.map(c => c.anchors[mode])).winner]));
    totals[mode] = { all: summarize(rows), within_step: summarize(rows.filter(a => a?.step)),
      beyond_step: summarize(rows.filter(a => a && !a.step)), winner_by_artist: byArtist,
      macro_winner_mae_over_observed_artists_only: mean(Object.values(byArtist).map(s => s.requested.mae).filter(finite)) };
  }
  const pieces = cases.map(c => {
    c.anchors.assembly_similarity = assemblySimilarity(c.anchors, heads);
    return c.anchors.assembly_similarity;
  });
  totals.assembly_similarity = { all: similarityStats(pieces),
    extensions: similarityStats(pieces.filter(a => a?.extends_below_jaw)) };
  return { split, prefix, target_heads: heads, denominator: cases.length, source_hashes_checked: count(cases, c => c.sha256),
    statuses: Object.fromEntries(Object.entries(Object.groupBy(cases, c => c.status)).map(([k, cs]) => [k, cs.length])),
    readback_errors: cases.filter(c => Object.keys(c.errors).length).map(c => c.id),
    incomplete_characters: incomplete.map(c => c.id),
    completeness: { denominator: cases.length, inspected: inspected.length, uninspected: cases.length-inspected.length,
      complete: inspected.length-incomplete.length, incomplete: incomplete.length,
      missing_nodes: count(inspected, c => c.missing_character_nodes.length) },
    selection: selectionStats(cases),
    recognition: { eligible, missed: eligible-measured.length, coverage: eligible ? measured.length/eligible : null,
      ...scores(measured.map(c => c.recognition_abs_error)),
      fixed_paired: scores(measured.map(c => c.anchors.jaw.initial_abs_error)) },
    protocol: 'Original GLB Y, median normalized displacement at 21 nearest heights. Local check uses 9 nearest samples on the annotated primitive. Static sample centers only.',
    comparisons: 'Selection counts precede independent readback. The two-slot comparison uses direct/proportional and matched/probe. The lowest eligible loss wins within each family after trial exclusions, shared and shoulder gaps <= 0.01. Failed slots stay spent. Substantiated pairs require both readings without review flags. The fixed baseline uses 1/requested heads on the same measured jaw subset.',
    assembly_similarity: 'Assembly height / jaw height / requested heads. Values above 1 would extend below the sole and remain unscored. Both anchors require supported, stable local readings and complete parts. Extensions exclude a shared jaw plane.',
    statistics: 'Errors are fractions of full height. Bounded target uses independent reference scale [0.55,1.70] and fraction cap 0.72. Means exclude missing values. Paired differences within 1e-6 tie.',
    totals, cases };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { positionals, values } = parseArgs({ allowPositionals: true, options: { split: { type: 'string' }, prefix: { type: 'string' } } });
  const [file, inputs, runs, heads] = positionals;
  if (!runs || positionals.length > 4)
    throw Error('Use evaluate-solid.mjs labels.json input-dir runs-dir [heads] [--split NAME | --prefix PREFIX]');
  const bytes = readFileSync(file), labels = JSON.parse(bytes);
  const report = evaluate(labels.samples ?? labels, inputs, runs, Number(heads ?? 2.3), values);
  console.log(JSON.stringify({ reference_sha256: sha(bytes), ...report }, null, 2));
}
