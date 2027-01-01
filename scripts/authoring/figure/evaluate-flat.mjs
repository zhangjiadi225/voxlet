// node evaluate-flat.mjs <voxlet> <labels.json> <runs-dir> <split> [heads=2.30] [manifest.json]
// Read only. Labels use original PNG pixel indices, left-to-right eyes, and
// null for occluded marks. A split must be chosen before looking at metrics.
// A run is <runs-dir>/<id>/{summary.json,project/,...}. Supply a manifest
// with id and sha256 per source to reject accidental input substitutions.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const json = file => JSON.parse(readFileSync(file, 'utf8'));
const finite = Number.isFinite;
const point = p => Array.isArray(p) && p.length === 2 && p.every(finite);
const pair = a => Array.isArray(a) && a.length === 2 && a.every(point);
const gap = ([a, b]) => Math.hypot(a[0]-b[0], a[1]-b[1]);
const eyeError = (a, b) => (gap([a[0], b[0]]) + gap([a[1], b[1]]))/2;
const centerX = eyes => (eyes[0][0]+eyes[1][0])/2;
const error = (a, b) => finite(a) && finite(b) ? Math.abs(a-b) : null;
const relative = (x, height) => finite(x) && height > 0 ? x/height : null;

function head({ crownY, chinY, soleY }) {
  const H = finite(crownY) && finite(soleY) ? soleY-crownY : null;
  const h = finite(crownY) && finite(chinY) ? chinY-crownY : null;
  assert.ok((H == null || H > 0) && (h == null || h > 0) && !(H && h && h >= H), 'Bad reference order');
  return { H, h, ratio: relative(h, H) };
}

// Missing measurements remain missing. Never normalize by the image height
// or by a detected foot if the corresponding reference is unavailable.
export function recognition(ref, measurement, pad, heads) {
  const { H, ratio } = head(ref);
  const original = position => finite(position) ? position-pad : null;
  const crown = original(measurement?.crown), chin = original(measurement?.chin?.[1]);
  const sole = original(measurement?.sole);
  const eyes = pair(measurement?.eyes) ? measurement.eyes.map(p => p.map(original)) : null;
  const eyePx = pair(ref.eyes) && eyes ? eyeError(eyes, ref.eyes) : null;
  const chinPx = error(chin, ref.chinY);
  const detected = [crown, chin, sole].every(finite) && sole > crown ? (chin-crown)/(sole-crown) : null;
  return { chinPx, eyePx, chinH: relative(chinPx, H), eyeH: relative(eyePx, H),
    crownH: relative(error(crown, ref.crownY), H), soleH: relative(error(sole, ref.soleY), H),
    fractionError: error(detected, ratio), fixedError: error(1/heads, ratio) };
}

// Two distinct questions. Did the artist's markers move to the requested
// positions? Did the shape distort given the head height actually achieved?
export function outcome(ref, moved, heads, stepHeads) {
  const { H, h } = head(ref);
  const actual = head(moved);
  const result = { heads: 1/actual.ratio, target: error(actual.ratio, 1/heads),
    step: error(actual.ratio, 1/stepHeads), chin: Math.abs(moved.chinY-ref.crownY-H/heads)/H,
    crown: Math.abs(moved.crownY-ref.crownY)/H, sole: Math.abs(moved.soleY-ref.soleY)/H };
  if (!pair(ref.eyes)) return result;
  const expected = (scale, cx, top) => ref.eyes.map(([x, y]) =>
    [cx+(x-centerX(ref.eyes))*scale, top+(y-ref.crownY)*scale]);
  const ideal = expected(H/heads/h, centerX(ref.eyes), ref.crownY);
  const similar = expected(actual.h/h, centerX(moved.eyes), moved.crownY);
  return { ...result, eyes: eyeError(moved.eyes, ideal)/H,
    eyeGap: Math.abs(gap(moved.eyes)-gap(ideal))/H, face: eyeError(moved.eyes, similar)/H,
    shapeGap: Math.abs(gap(moved.eyes)-gap(similar))/H };
}

function query(cli, project, task, draft) {
  const request = JSON.stringify({ op: 'shape_math', task });
  return JSON.parse(execFileSync(cli, ['entity', 'query', project, '--request', request,
    ...(draft ? ['--draft', draft] : [])], { maxBuffer: 16*1024*1024 }));
}

// Compare real alpha spans in a fixed band ending on the annotated sole.
// Any props in this region also count. This is not a semantic shoe mask.
export function coverageLoss(before, after) {
  let area = 0, intersection = 0;
  for (const [y, a] of before) {
    const b = after.get(y);
    for (const [l, r] of a) area += r-l;
    for (const [l, r] of b) area += r-l;
    for (let i = 0, j = 0; i < a.length && j < b.length;) {
      const [x0, x1] = a[i], [u0, u1] = b[j];
      intersection += Math.max(0, Math.min(x1, u1)-Math.max(x0, u0));
      if (x1 <= u1) i++;
      else j++;
    }
  }
  return area ? 1-intersection/(area-intersection) : null;
}

function alpha(cli, dir, summary, rows, target, candidate) {
  const input = { rep: target.rep, part: target.part, rows: [...new Set(rows)], row_alpha_min: 128 };
  const result = query(cli, join(dir, 'project'), { kind: 'layer_profile', input }, candidate?.id);
  assert.equal(result.revision, (candidate ?? summary.base).revision, 'Stale project or draft');
  assert.equal(result.evidence.tile, candidate ? target.tile : target.expected_tile, 'Wrong rest tile');
  assert.deepEqual(result.evidence.canvas, summary.measurement.canvas);
  return new Map(result.evidence.source.rows.map(r => [r.y, r.spans_at_min]));
}

function support(ink, marks, pad) {
  const pixel = x => Math.round(x+pad);
  return {
    crownRow: !!ink.get(pixel(marks.crownY)).length, soleRow: !!ink.get(pixel(marks.soleY)).length,
    eyes: pair(marks.eyes) ? marks.eyes.every(([x,y]) =>
      ink.get(pixel(y)).some(([l,r]) => l <= pixel(x) && pixel(x) < r)) : null,
  };
}

function replay(cli, dir, summary, candidate, ref, heads, band) {
  const { pad, goal } = summary;
  const { id } = candidate;
  assert.match(id, /^[\w-]+$/);
  const request = json(join(dir, id+'.request.json'));
  assert.equal(request.operation_id, id);
  assert.equal(request.base_revision, summary.base.revision);
  assert.equal(request.tasks.length, 1);
  const { kind, input } = request.tasks[0];
  const target = kind === 'warp' ? input.drawing : input.target;
  // Original pixel indices -> continuous design coordinates -> original
  // index convention. The vertical map is independent of horizontal position.
  const offset = pad+.5;
  const landmarks = ['crownY', 'chinY', 'soleY'].map(k => ({ id: k, point: [0, ref[k]+offset] }));
  if (pair(ref.eyes)) ref.eyes.forEach(([x, y], i) =>
    landmarks.push({ id: 'eye'+i, point: [x+offset-goal.center, y+offset] }));
  let to;
  if (kind === 'warp') {
    // Replay the actual mesh with independent anchors in continuous canvas
    // coordinates. A preliminary form map would miss the lateral transport.
    const { drawing, ...mesh } = input;
    assert.deepEqual(mesh, candidate.mesh);
    assert.deepEqual(mesh.registered_canvas, summary.measurement.canvas);
    assert.equal(mesh.require_linear_orientation, true);
    assert.equal(mesh.linear_contact, 'report');
    assert.equal(drawing.rep, summary.rep);
    assert.equal(drawing.part, summary.measurement.layers[0].part);
    assert.equal(drawing.expected_tile, summary.measurement.layers[0].tile);
    assert.equal(drawing.action, '__rest');
    assert.equal(drawing.beat, 0);
    const anchors = landmarks.map(({ id, point: [x,y] }) => ({ id, source: [x+goal.center,y] }));
    const { evidence } = query(cli, '-', { kind, input: { ...mesh, anchors } });
    assert.equal(evidence.linear_contact.status, 'clear');
    to = Object.fromEntries(evidence.anchors.map(({ id, position: [x,y] }) => [id,[x-goal.center,y]]));
  } else {
    assert.equal(kind, 'form');
    assert.equal(target.kind, 'drawing');
    assert.deepEqual(input.stations, candidate.stations);
    assert.deepEqual(target.origin, [goal.center, 0]);
    assert.equal(target.unit ?? 1, 1);
    const { evidence } = query(cli, '-', { kind, input: { stations: input.stations, landmarks } });
    to = Object.fromEntries(evidence.landmarks.map(l => [l.id, l.to]));
  }
  const moved = { crownY: to.crownY[1]-offset, chinY: to.chinY[1]-offset, soleY: to.soleY[1]-offset,
    eyes: pair(ref.eyes) ? [to.eye0, to.eye1].map(([x, y]) => [x+goal.center-offset, y-offset]) : null };
  const pixel = x => Math.round(x+pad);
  const rows = [...band.keys(), pixel(moved.crownY), pixel(moved.soleY), ...(moved.eyes ?? []).map(([, y]) => pixel(y))];
  const ink = alpha(cli, dir, summary, rows, target, candidate);
  const errors = outcome(ref, moved, heads, goal.step_heads);
  errors.bottomLoss = coverageLoss(band, ink);
  return { id, moved, errors, support: support(ink, moved, pad) };
}

function sample(cli, dir, ref, heads, expectedDigest) {
  const { H, ratio } = head(ref);
  const path = join(dir, 'summary.json');
  const run = existsSync(path) ? json(path) : { status: 'missing' };
  if (run.measurement) {
    assert.equal(run.kind, 'flat');
    assert.ok(Number.isInteger(run.pad) && run.pad >= 0);
    assert.deepEqual(run.measurement.canvas, [ref.width+2*run.pad, ref.height+2*run.pad], 'Wrong source canvas');
  }
  if (expectedDigest && (run.measurement || run.digest)) assert.equal(run.digest, expectedDigest, 'Source changed');
  if (run.goal) assert.equal(run.goal.heads, heads, 'Mismatched request');
  const { id, artist, notes } = ref;
  const attempts = run.attempts ?? [];
  const missing = ['crownY', 'chinY', 'soleY'].filter(k => !finite(ref[k]));
  if (!pair(ref.eyes)) missing.push('eyes');
  const result = { id, artist, notes, missing, H, ratio, status: run.status, digest: run.digest,
    reasons: run.reasons ?? [], error: run.error, winner: run.winner ?? null,
    clipped: run.goal?.clipped, stepHeads: run.goal?.step_heads,
    recognition: recognition(ref, run.measurement, run.pad, heads),
    readback: attempts.map(({ id, observed: m }) => ({ id, warnings: m?.reasons ?? [],
      missing: !point(m?.chin) || !pair(m?.eyes) || !finite(m?.sole) || !finite(m?.crown) })) };
  if (!ratio || !attempts.length) return result;
  assert.equal(new Set(attempts.map(a => a.id)).size, attempts.length, 'Ambiguous attempt');
  const baseline = name => name === 'direct' || name === 'direct_feedback';
  assert.ok(!run.direct_best || baseline(run.direct_best), 'Expected a direct candidate');
  assert.ok(!run.shaped_best || !baseline(run.shaped_best), 'A fallback cannot replace a shaped candidate');
  const rows = Array.from({ length: Math.max(1, Math.round(.05*H)) }, (_, i) => Math.round(ref.soleY+run.pad)-i);
  const [layer] = run.measurement.layers;
  const originalRows = [ref.crownY, ...(pair(ref.eyes) ? ref.eyes.map(p => p[1]) : [])].map(y => Math.round(y+run.pad));
  const source = alpha(cli, dir, run, [...rows, ...originalRows],
    { rep: run.rep, part: layer.part, expected_tile: layer.tile });
  result.sourceSupport = support(source, ref, run.pad);
  const band = new Map(rows.map(y => [y, source.get(y)]));
  // A failed large-change experiment followed by a limited step can have
  // a different requested height. Compare first shots at the same step.
  const extended = run.winner?.startsWith('extended');
  const first = attempts.find(a => a.id === (extended ? 'extended' : 'matched'));
  const roles = { direct: 'direct', directFeedback: attempts.find(a => a.id === 'direct_feedback')?.id,
    shapedFirst: first?.revision && !first.rejected ? first.id : null,
    chosen: run.winner, directBest: run.direct_best, shapedBest: run.shaped_best };
  const cache = new Map();
  for (const [role, name] of Object.entries(roles)) {
    if (!name) continue;
    const candidate = attempts.find(a => a.id === name);
    assert.ok(candidate, 'Missing ' + role + ' attempt');
    if (candidate.rejected) {
      assert.ok((role === 'direct' || role === 'directFeedback') && !candidate.revision,
        'A rejected candidate cannot be replayed as a valid draft');
      continue;
    }
    if (!cache.has(name)) cache.set(name, replay(cli, dir, run, candidate, ref, heads, band));
    result[role] = cache.get(name);
  }
  return result;
}

const count = (list, keep) => list.filter(keep).length;
function stats(values) {
  const sorted = values.filter(finite).sort((a, b) => a-b);
  const n = sorted.length;
  function quantile(p) {
    if (!n) return null;
    const i = (n-1)*p, j = Math.floor(i);
    return sorted[j] + (sorted[Math.ceil(i)]-sorted[j])*(i-j);
  }
  return { n, median: quantile(.5), p90: quantile(.9), mean: n ? sorted.reduce((a, b) => a+b, 0)/n : null };
}

const accuracy = values => ({ ...stats(values), within01: count(values, x => finite(x) && x <= .01),
  within04: count(values, x => finite(x) && x <= .04),
  over06: count(values, x => finite(x) && x > .06) });
const counts = names => Object.fromEntries(Object.entries(Object.groupBy(names, n => n)).map(([k, v]) => [k, v.length]));

function comparison(rows, from, to) {
  const fields = ['target', 'step', 'chin', 'crown', 'sole', 'eyes', 'eyeGap', 'face', 'shapeGap', 'bottomLoss'];
  const usable = rows.filter(r => r.ratio && r.readback.length);
  const pairs = usable.filter(r => r[from] && r[to]);
  const report = { pairing: { attemptedWithReference: usable.length, n: pairs.length,
    fromOnly: count(usable, r => r[from] && !r[to]), toOnly: count(usable, r => r[to] && !r[from]),
    neither: count(usable, r => !r[from] && !r[to]) } };
  for (const key of fields) {
    const both = pairs.filter(r => finite(r[from].errors[key]) && finite(r[to].errors[key]));
    const delta = both.map(r => r[to].errors[key]-r[from].errors[key]);
    const improved = count(delta, x => x < -1e-9), worse = count(delta, x => x > 1e-9);
    const summarizeMetric = key === 'bottomLoss' ? stats : accuracy;
    const changes = { improved, worse, tied: both.length-improved-worse };
    if (key !== 'bottomLoss') {
      const pixels = delta.map((v, i) => v*both[i].H);
      changes.improvedOverHalfPx = count(pixels, x => x < -.5);
      changes.worseOverHalfPx = count(pixels, x => x > .5);
    }
    report[key] = { [from]: summarizeMetric(both.map(r => r[from].errors[key])),
      [to]: summarizeMetric(both.map(r => r[to].errors[key])), ...changes };
  }
  return report;
}

export function summarize(rows) {
  const knownEyes = rows.filter(r => !r.missing.includes('eyes'));
  const chin = rows.filter(r => r.H && !r.missing.includes('chinY'));
  function metric(scope, key, baseline = false) {
    const known = scope.filter(r => finite(r.recognition[key]));
    return { eligible: scope.length, missed: scope.length-known.length,
      coverage: scope.length ? known.length/scope.length : null,
      ...accuracy(known.map(r => r.recognition[key])),
      fixedPaired: baseline ? accuracy(known.map(r => r.recognition.fixedError)) : undefined };
  }
  const noHeight = knownEyes.filter(r => !r.H);
  const checked = rows.filter(r => r.chosen);
  const readbacks = rows.flatMap(r => r.readback);
  return {
    n: rows.length, artists: new Set(rows.map(r => r.artist)).size, statuses: counts(rows.map(r => r.status)),
    reasons: counts(rows.flatMap(r => r.reasons)), winners: counts(rows.map(r => r.winner ?? 'none')),
    attempts: readbacks.length, missingReadbacks: count(readbacks, x => x.missing),
    warnedReadbacks: count(readbacks, x => x.warnings.length), clipped: count(rows, r => r.clipped),
    chosenWithoutReference: count(rows, r => r.winner && !r.ratio),
    recognition: { chinH: metric(chin, 'chinH', true), fractionError: metric(chin, 'fractionError', true),
      eyeH: metric(knownEyes.filter(r => r.H), 'eyeH'),
      eyePxWithoutHeight: { eligible: noHeight.length, ...stats(noHeight.map(r => r.recognition.eyePx)) } },
    originalToChosen: { n: checked.length, original: accuracy(checked.map(r => r.recognition.fixedError)),
      improved: count(checked, r => r.chosen.errors.target < r.recognition.fixedError-1e-9),
      worse: count(checked, r => r.chosen.errors.target > r.recognition.fixedError+1e-9) },
    directToChosen: comparison(rows, 'direct', 'chosen'),
    directToShapedFirst: comparison(rows, 'direct', 'shapedFirst'),
    chosenFromDirect: count(checked, r => r.winner === 'direct' || r.winner === 'direct_feedback'),
    directBestToShapedBest: comparison(rows, 'directBest', 'shapedBest'),
    originalSupportMisses: checked.filter(r => Object.values(r.sourceSupport ?? {}).includes(false)).map(r => r.id),
    newSupportMisses: checked.filter(r => Object.entries(r.chosen.support).some(([k,v]) =>
      v === false && r.sourceSupport?.[k] === true)).map(r => r.id),
    supportMisses: checked.filter(r => Object.values(r.chosen.support).includes(false)).map(r => r.id),
  };
}

export function evaluate(voxlet, labels, runs, split, heads = 2.3, manifest) {
  assert.ok(finite(heads) && heads > 1, 'Invalid head count');
  const items = labels.filter(r => r.split === split);
  assert.ok(items.length && new Set(items.map(r => r.id)).size === items.length, 'Empty or duplicate sample IDs');
  const rows = items.map(ref => {
    assert.match(ref.id, /^[\w-]+$/);
    const digest = manifest?.find(m => m.id === ref.id)?.sha256;
    if (manifest) assert.match(digest, /^[0-9a-f]{64}$/);
    return sample(resolve(voxlet), join(runs, ref.id), ref, heads, digest);
  });
  return { split, heads, sourceDigestsChecked: manifest ? count(rows, r => r.digest) : null,
    method: {
      recognition: 'Original pixel centers, independent of gate status. H = reference sole minus crown. Paired eyes use mean Euclidean distance. Fixed chin uses reference crown + H/heads on the same subset.',
      replay: 'Independent reference points transported by the saved request. Target and step are absolute head fraction errors against requested and limited head counts. Other distances use reference H.',
      eyes: 'Eyes and eyeGap use requested similarity at the original eye midpoint x and crown y. Face and shapeGap use achieved head height and recenter at mapped eye midpoint x and crown y.',
      support: 'Revision-checked alpha >= 128 at nearest mapped eye pixels or anywhere on each crown and foot row. Does not establish anatomy or visual quality.',
      bottomLoss: 'One minus intersection over union at alpha >= 128 in the original lower 5% of H through the labeled sole. Includes any overlapping prop. Both empty yields null.',
      comparisons: 'Direct vs actual choice includes fallbacks. DirectBest vs shapedBest needs explicit, valid representatives on both sides. No fallback fills in for a failed method.',
      statistics: 'Per image. Quantiles linearly interpolate sorted observations at p*(n-1). Direct and chosen use the same inputs. Changes <= 1e-9 tie. Readback warnings and missing markers may overlap.',
    },
    all: summarize(rows), byArtist: Object.fromEntries(Object.entries(Object.groupBy(rows, r => r.artist))
      .map(([name, group]) => [name, summarize(group)])), rows };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [, , cli, file, runs, split, heads, manifest] = process.argv;
  if (!split || process.argv.length > 8)
    throw Error('Use evaluate-flat.mjs <voxlet> <labels.json> <runs-dir> <split> [heads=2.30] [manifest.json]');
  const labels = json(file);
  const report = evaluate(cli, labels.samples ?? labels.labels ?? labels, runs, split,
    Number(heads ?? 2.3), manifest ? json(manifest) : undefined);
  console.log(JSON.stringify(report, null, 2));
}
