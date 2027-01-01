// Locate a pair of small masking layers near the independent face detections.
// No names, layer indices or template IDs participate in the assignment.
import assert from 'node:assert/strict';
import { isDeepStrictEqual } from 'node:util';
import { distance } from './plan.mjs';
import { proposal } from './overlap.mjs';
import { read } from './project.mjs';
import { rejection } from './rejection.mjs';

const size = ([x, y, r, b]) => [r-x, b-y];
const area = b => size(b).reduce((a, b) => a*b);
const midpoint = ([x, y, w, h]) => [x+w/2, y+h/2];
const around = ([x, y, r, b]) => midpoint([x, y, r-x, b-y]);
const mean = ([a, b]) => (a+b)/2;

export function sockets(m) {
  if (m.evidence.multiple || !m.eyes || m.evidence.detector[4] < .45 || m.eye_gap < 20) return null;
  const options = [];
  for (const layer of m.layers) {
    if (!layer.bounds || layer.mask) continue;
    const dims = size(layer.bounds);
    if (Math.max(...dims) > .89*m.eye_gap || Math.min(...dims) < .12*m.eye_gap) continue;
    const group = m.layers.filter(l => l.bounds && !l.mask_only && l.mask === layer.part)
      .sort((a,b) => area(b.bounds)-area(a.bounds));
    if (!group.length || group.some(l => m.layers.some(child => child.mask === l.part))) continue;
    // A mask reused across unrelated facial regions cannot identify an iris.
    if (group.some(l => distance(around(l.bounds), around(layer.bounds)) > .43*m.eye_gap) ||
        area(group[0].bounds) < .12*area(layer.bounds) ||
        area(group[0].bounds) > 1.7*area(layer.bounds)) continue;
    options.push({ layer, group, dims });
  }
  const pairs = [];
  for (const a of options) for (const b of options) {
    if (a === b) continue;
    const gaps = [a,b].map((e, i) => distance(around(e.layer.bounds), m.eyes[i])/m.eye_gap);
    const ratio = a.dims.map((x,i) => Math.abs(Math.log(x/b.dims[i])));
    if (Math.max(...gaps) > .27 || Math.max(...ratio) > .49) continue;
    pairs.push({ pair: [a,b], cost: mean(gaps)+.4*mean(ratio) });
  }
  pairs.sort((a,b) => a.cost-b.cost);
  if (!pairs.length || (pairs[1] && pairs[1].cost-pairs[0].cost < .08)) return null;
  return pairs[0];
}

function observe(io, state, pair) {
  return pair.map(({ layer, group }) => {
    const { source, mask, masked, tile } = io.profile(state, group[0].part);
    assert.ok(mask?.part === layer.part && mask.tile === layer.tile, 'Iris mask changed');
    if (!state.id) assert.equal(tile, group[0].tile, 'Stale iris drawing');
    if (!(masked?.alpha_mass_px > 0)) return null;
    return { mask: layer.part, iris: group[0].part, bounds: source.bounds,
      masked: masked.bounds, mass: masked.alpha_mass_px,
      coverage: masked.alpha_mass_px/source.alpha_mass_px };
  });
}

function tasksFor(pair, original, scales, rep, tiles) {
  return pair.flatMap(({ group }, i) => {
    const origin = midpoint(original[i].bounds);
    const v = scales[i];
    const { sx, sy, dx, dy } = typeof v === 'number' ? { sx: v, sy: v, dx: 0, dy: 0 } : v;
    const span = Math.max(...group.flatMap(l =>
      [Math.abs(l.bounds[1]-origin[1]), Math.abs(l.bounds[3]-origin[1])])) + 1;
    // Extra knots keep the scale uniform all the way through the iris.
    const stations = [-2, -1, 1, 2].map((k, n) => ({
      id: 'axis'+n, at: k*span, to: k*span*sy+dy, scale: [sx, 1], shift: [dx, 0] }));
    return group.map(({ part, tile }, j) => {
      const key = 'iris_'+i+'_'+j;
      let name = key, suffix = 0;
      while (Object.hasOwn(tiles, name)) name = key+'_'+(++suffix);
      return { kind: 'form', input: { stations,
        target: { kind: 'drawing', rep, part, expected_tile: tile, tile: name, origin } } };
    });
  });
}

function registered({ file, revision }) {
  const doc = read(file);
  if (!Object.hasOwn(doc, 'source_chunks')) return doc;
  assert.ok(doc.source_chunks === 1 && doc.revision === revision, 'Unregistered source manifest');
  return doc.source;
}

// Only the new tiles, their appended frame slots and rest selections may
// differ. The same named keys on reassigned frame indices would be unsafe.
function verifyDraft(before, state, rep, tasks) {
  const after = registered(state);
  const old = before.representations[rep].live;
  const live = after.representations[rep].live;
  for (const { input: { target: { part, tile } } } of tasks) {
    const i = old.layers.findIndex(l => l.part === part);
    const original = old.layers[i], next = live.layers[i];
    assert.ok(!Object.hasOwn(old.tiles, tile) && Object.hasOwn(live.tiles, tile), 'Unexpected drawing replacement');
    assert.deepEqual(next.frames, [...original.frames, tile], 'Existing drawing indices changed');
    assert.deepEqual(next.keys.__rest, [{ frame: original.frames.length, hidden: false }], 'Wrong rest drawing');
    // Normalize a private parsed copy for a complete retained-source check.
    delete live.tiles[tile];
    next.frames = original.frames;
    if (original.keys.__rest) next.keys.__rest = original.keys.__rest;
    else delete next.keys.__rest;
  }
  assert.ok(isDeepStrictEqual(after, before), 'Non-rest source, tile or action changed');
}

function compare(m, after, original, current, goal) {
  if (current.some(v => !v)) return { loss: null, reasons: ['empty_masked_iris'] };
  if (!after.eyes || after.evidence.multiple || after.evidence.detector[4] < .45)
    return { loss: null, reasons: ['face_lost'] };
  // Effective diameter is the square root of alpha-weighted area inside
  // the original clipping mask. Eyebrows/hair may still occlude the result.
  const gains = current.map((v,i) => Math.sqrt(v.mass/original[i].mass));
  const error = mean(gains.map(x => Math.abs(x-goal)));
  const cut = Math.max(...current.map((v,i) => Math.max(0, original[i].coverage-v.coverage)));
  const shift = Math.max(...current.map((v,i) =>
    distance(midpoint(v.masked), midpoint(original[i].masked))/m.eye_gap));
  const drift = Math.max(...m.eyes.map((p,i) => distance(p, after.eyes[i])/m.eye_gap));
  const reasons = [];
  if (cut > .16 || drift > .12 || shift > .055) reasons.push('mask_or_eye_drift');
  const loss = error + .3*Math.abs(gains[1]-gains[0]) + .08*cut + .15*shift + .04*drift;
  return { gains, error, cut, shift, drift, reasons, loss: reasons.length ? null : loss };
}

export async function portrait(io, readView, m, rep, scale, measureOnly) {
  const selection = sockets(m);
  if (!selection) return { status: 'abstained', reasons: ['no_unambiguous_iris_pair'] };
  const { pair, cost } = selection;
  const original = observe(io, io.base, pair);
  if (original.some(v => !v)) return { status: 'abstained', reasons: ['empty_masked_iris'] };
  const reported = { mask_cost: cost, original, groups: pair.map(e => e.group.map(l => l.part)) };
  if (measureOnly || scale === undefined) return { ...reported, status: 'measured' };
  if (!Number.isFinite(scale) || scale < .85 || scale > 1.15)
    throw Error('Use an iris diameter factor in 0.85..1.15');
  if (scale === 1) return { ...reported, status: 'unchanged' };
  const drafts = new Map(), attempts = [];
  const baseline = registered(io.base);
  const live = baseline.representations[rep].live;
  const nearest = new Set(live.layers.filter(l => l.sampling === 'nearest').map(l => l.part));
  async function attempt(id, factors) {
    const reject = reason => {
      const trial = { id, factors, score: { loss: null, reasons: [reason] } };
      attempts.push(trial);
      return trial;
    };
    let draft, tasks;
    try {
      // Subpixel changes can leave nearest-sampled highlights identical.
      // Omit only confirmed no-ops. Never silently discard a changed layer.
      tasks = tasksFor(pair, original, factors, rep, live.tiles).filter(task => {
        if (!nearest.has(task.input.target.part)) return true;
        const { changed } = io.query(io.base, task);
        assert.equal(typeof changed, 'boolean', 'Missing drawing change evidence');
        return changed;
      });
      if (!tasks.length) return reject('unchanged_pixels');
      draft = io.draft(id, tasks);
    } catch (err) {
      return reject(rejection(err));
    }
    drafts.set(id, draft);
    verifyDraft(baseline, draft, rep, tasks);
    const current = observe(io, draft, pair);
    const after = await readView(draft.file, rep);
    const score = compare(m, after, original, current, scale);
    const trial = { id, factors, revision: draft.revision, current, eyes: after.eyes, score };
    attempts.push(trial);
    return trial;
  }
  let trial = await attempt('direct', [scale, scale]);
  for (let i = 0; i < 2 && trial.score.gains; i++) {
    if (trial.score.error < .003 || trial.score.reasons.length) break;
    const factors = trial.factors.map((r,k) => Math.min(1.20, Math.max(.8,
      r*Math.pow(scale/trial.score.gains[k], .85))));
    if (factors.every((r,k) => Math.abs(trial.factors[k]-r) < .002)) break;
    trial = await attempt('corrected'+i, factors);
  }
  const factors = pair.map(({ layer, group: [iris] }, i) => proposal(
    io.profile(io.base, iris.part, iris.bounds), io.profile(io.base, layer.part, layer.bounds),
    midpoint(original[i].bounds), m.eye_gap, scale));
  if (factors.every(p => p && (p.sx !== 1 || p.sy !== 1 || p.dx !== 0 || p.dy !== 0)))
    await attempt('fitted', factors);
  const best = attempts.filter(a => Number.isFinite(a.score.loss) && a.score.loss < Math.abs(scale-1))
    .sort((a,b) => a.score.loss-b.score.loss)[0];
  for (const a of attempts) if (a.revision && (a.id === 'direct' || a === best))
    a.output = io.prove(a.id, drafts.get(a.id));
  return { ...reported, status: best ? 'draft' : 'abstained', winner: best?.id ?? null,
    reasons: best ? [] : ['no_verified_improvement'], attempts, scale,
    named_actions_retained: Object.keys(baseline.actions ?? {}).length };
}
