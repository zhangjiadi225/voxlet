// node evaluate-solid-preservation.mjs labels.json input-dir runs-dir [heads=2.3] [--split NAME | --prefix PREFIX]
// Same source and run format as evaluate-solid.mjs. This audit asks only how
// well static geometry above the labeled jaw retains its shape. Read target
// accuracy separately: an unchanged model would score perfectly here.
import { createHash } from 'node:crypto';
import { readFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { readSolidSource, readSolidTrial, selectLabels } from './evaluate-solid.mjs';

const finite = Number.isFinite;
const mean = a => a.length ? a.reduce((x, y) => x+y)/a.length : null;
const bands = ['jaw', 'high_jaw', 'low_jaw'];
const metrics = ['distance_error', 'width_height_error', 'depth_height_error'];
// Bound dense imports to 2^24 distance evaluations per band per candidate.
// correspondences() returns points in stable source key order. Use the same
// midpoint of each equal-count stratum for all drafts. Axis spans stay exact.
const pointLimit = Math.floor((1+Math.sqrt(1+8*2**24))/2);

function spans(xyz) {
  return [0, 1, 2].map(j => {
    const a = xyz.map(p => p[j]).sort((x, y) => x-y);
    const q = p => {
      const i = p*(a.length-1), k = Math.floor(i);
      return a[k]+(i-k)*(a[Math.ceil(i)]-a[k]);
    };
    return q(.95)-q(.05);
  });
}

function squared(a, b) {
  return (a[0]-b[0])**2+(a[1]-b[1])**2+(a[2]-b[2])**2;
}

// sum(i<j) d(i,j)^2 = n * sum(i) |x_i - centroid|^2.
function rms(points) {
  const center = [0, 1, 2].map(j => mean(points.map(p => p[j])));
  return Math.sqrt(2*points.reduce((s, p) => s+squared(p, center), 0)/(points.length-1));
}

function profile(xyz) {
  const points = xyz.length <= pointLimit ? xyz : Array.from({ length: pointLimit },
    (_, i) => xyz[Math.floor((i+.5)*xyz.length/pointLimit)]);
  return { points, span: spans(xyz), scale: rms(points) };
}

// The same source samples, in the same order, before and after the edit.
// Stream unordered pairs without constructing a quadratic distance matrix.
export function preservation(before, after) {
  if (before.length !== after.length || before.length < 2) throw Error('Missing upper samples');
  const a = profile(before), b = profile(after), n = a.points.length, pairs = n*(n-1)/2;
  if (![a.scale, b.scale].every(x => finite(x) && x > 0)) throw Error('Collapsed upper samples');
  let residual = 0;
  for (let i = 1; i < n; i++) {
    let sum = 0;
    for (let j = 0; j < i; j++) {
      const d = Math.sqrt(squared(a.points[i], a.points[j]))/a.scale;
      const t = Math.sqrt(squared(b.points[i], b.points[j]))/b.scale;
      sum += (d-t)**2;
    }
    residual += sum;
  }
  const result = { points: before.length, distance_points: n, pairs, distance_error: Math.sqrt(residual/pairs) };
  for (const [axis, j] of [['width', 0], ['depth', 2]]) {
    const ratio = (b.span[j]/b.span[1])/(a.span[j]/a.span[1]);
    const valid = finite(ratio) && ratio > 0;
    result[axis+'_height_change'] = valid ? ratio-1 : null;
    result[axis+'_height_error'] = valid ? Math.abs(Math.log(ratio)) : null;
  }
  return result;
}

export function upperBands(body, { jaw_y: jaw, crown_y: top, sole_y: bottom, jaw_review_band_y: delta }) {
  const tol = (top-bottom)*1e-6;
  const levels = { jaw };
  if (finite(delta) && delta >= 0 && jaw-delta > bottom && jaw+delta < top)
    Object.assign(levels, { high_jaw: jaw+delta, low_jaw: jaw-delta });
  return Object.fromEntries(Object.entries(levels).map(([name, y]) =>
    [name, body.filter(p => p.xyz[1] >= y-tol && p.xyz[1] <= top+tol)]));
}

function measure(source, tag, windows) {
  const trial = readSolidTrial(source, tag), result = { tag, revision: trial.revision, record: trial.record };
  // The bands are nested, so identical counts imply identical memberships.
  const seen = new Map();
  for (const [name, points] of Object.entries(windows)) {
    if (!seen.has(points.length)) {
      try {
        const reading = preservation(points.map(p => p.xyz), points.map(p => trial.points.get(p.key).xyz));
        seen.set(points.length, reading);
      } catch (e) { seen.set(points.length, { points: points.length, error: e.message }); }
    }
    result[name] = seen.get(points.length);
  }
  return result;
}

function sample(label, inputs, runs, heads) {
  const source = readSolidSource(label, inputs, runs, heads);
  const { row, summary, base, body } = source;
  if (!base || !row.anchors.jaw) return row;
  const windows = upperBands(body, label), byTag = new Map();
  row.has_jaw_band = !!windows.high_jaw;
  for (const role of ['direct', 'proportional', 'winner']) {
    const tag = role === 'winner' ? summary.winner : role;
    if (!tag || (role === 'winner' && !['draft', 'review'].includes(summary.status))) continue;
    if (Object.hasOwn(summary.rejected ?? {}, tag)) { row.errors[role] = 'Rejected candidate'; continue; }
    if (summary.excluded?.includes(tag)) { row.errors[role] = 'Excluded candidate'; continue; }
    if (role !== 'winner' && !Object.hasOwn(summary.candidates ?? {}, tag)) continue;
    if (!byTag.has(tag)) {
      try { byTag.set(tag, measure(source, tag, windows)); }
      catch (e) { byTag.set(tag, { error: e.message }); }
    }
    const reading = byTag.get(tag);
    if (reading.error) row.errors[role] = reading.error;
    else (row.readings ??= {})[role] = reading;
  }
  return row;
}

export function compare(rows, from, band, metric) {
  const pairs = [], missing = [];
  for (const { id, artist, readings } of rows) {
    const x = readings?.[from]?.[band]?.[metric], y = readings?.winner?.[band]?.[metric];
    if (finite(x) && finite(y)) pairs.push({ id, artist, x, y });
    else missing.push(id);
  }
  function stats(group) {
    const reduction = group.map(p => p.x-p.y);
    return { n: group.length, from: mean(group.map(p => p.x)), winner: mean(group.map(p => p.y)),
      mean_reduction: mean(reduction), improved: reduction.filter(d => d > 1e-6).length,
      worse: reduction.filter(d => d < -1e-6).length, tied: reduction.filter(d => Math.abs(d) <= 1e-6).length };
  }
  const artists = Object.groupBy(pairs.filter(p => p.artist), p => p.artist);
  const macro = stats(Object.values(artists).map(group => {
    const { from: x, winner: y } = stats(group);
    return { x, y };
  }));
  return { denominator: rows.length, ...stats(pairs), missing, macro,
    worse_ids: pairs.filter(p => p.x-p.y < -1e-6).map(p => p.id) };
}

export function evaluate(labels, inputs, runs, heads = 2.3, { split, prefix } = {}) {
  const selected = selectLabels(labels, heads, split, prefix);
  const cases = selected.map(l => sample(l, inputs, runs, heads));
  const totals = {};
  for (const band of bands) {
    totals[band] = {};
    for (const from of ['direct', 'proportional'])
      totals[band][from+'_to_winner'] = Object.fromEntries(metrics.map(k => [k, compare(cases, from, band, k)]));
  }
  return { split, prefix, target_heads: heads, denominator: cases.length,
    protocol: 'Non-gear source points from jaw to crown inclusive, tolerance 1e-6 of stature. Sensitivity uses jaw ± jaw_review_band_y. Static sample centers only.',
    distance: 'RMS difference of 3D pair distances normalized by each shape’s RMS pair distance. Includes every unordered pair up to '+pointLimit+' points per band, then one midpoint per equal-count stratum in source key order.',
    axes: 'Absolute natural log change of width/height and depth/height using full-band P95 minus P05 spans. Signed relative changes accompany errors. Collapsed ratios are null.',
    statistics: 'Lower errors are better. Same-source pairs only, ties within 1e-6. Macro weights each observed named artist equally. Missing readings stay in the denominator.',
    incomplete_characters: cases.filter(c => c.unsampled_character_primitives?.length).map(c => c.id),
    totals, cases };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { positionals, values } = parseArgs({ allowPositionals: true, options: { split: { type: 'string' }, prefix: { type: 'string' } } });
  const [file, inputs, runs, heads] = positionals;
  if (!runs || positionals.length > 4)
    throw Error('Use evaluate-solid-preservation.mjs labels.json input-dir runs-dir [heads] [--split NAME | --prefix PREFIX]');
  const bytes = readFileSync(file), labels = JSON.parse(bytes);
  const report = evaluate(labels.samples ?? labels, inputs, runs, Number(heads ?? 2.3), values);
  console.log(JSON.stringify({ reference_sha256: createHash('sha256').update(bytes).digest('hex'), ...report }, null, 2));
}
