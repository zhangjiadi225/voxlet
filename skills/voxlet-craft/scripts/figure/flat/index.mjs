import { mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createHash } from 'node:crypto';
import { drawing, project, save } from './project.mjs';
import { candidates, feedback, goal, predict, score } from './plan.mjs';
import { rejection } from './rejection.mjs';
import { elasticTask, extension, stanceRetry } from './elastic.mjs';
import { risks } from './strain.mjs';
import { bridge } from './bridge.mjs';
import { ornamentPlan } from './ornaments.mjs';
import { reach, reachTask, checkReach } from './reach.mjs';

export function select(attempts, originalError) {
  return (
    attempts
      .filter((a) => Number.isFinite(a.score?.loss) && a.score.terms.height < originalError)
      .sort((a, b) => a.score.loss - b.score.loss)[0] ?? null
  );
}

export function enlargement(m, g) {
  if (
    !g.clipped ||
    g.requested - g.achieved <= 0.01 * g.H ||
    m.layers?.length !== 1 ||
    m.evidence.foreground !== 'alpha' ||
    m.eye_gap < 24 ||
    g.foot < 0.05 * g.H ||
    !m.detail?.grid?.cells?.length
  )
    return null;
  const limit = Math.min(0.34 * g.h, 0.25 * (g.base - g.foot - g.jaw));
  const achieved = Math.min(g.requested, g.h + limit);
  if (achieved - g.achieved <= 0.01 * g.H) return null;
  return { ...g, limit, achieved, clipped: achieved < g.requested, step_heads: g.H / achieved };
}

export async function solve(io, readView, m, heads) {
  const limited = goal(m, heads);
  let g = limited;
  const attempts = [],
    drafts = new Map();
  if (Math.abs(g.h - g.achieved) < 0.5)
    return { goal: g, status: 'unchanged', reasons: ['within_half_pixel'], attempts };
  const attempt = async (id, { p, task, geometry }) => {
    const binding = { rep: 'front', part: 'art', expected_tile: 'paper', tile: 'paper_' + id };
    const warp = task.kind === 'warp';
    const input = warp
      ? { ...task.input, drawing: { ...binding, action: '__rest', beat: 0 } }
      : { ...task.input, target: { kind: 'drawing', ...binding, origin: [g.center, 0] } };
    const result = { id, p, geometry, ...(warp ? { mesh: task.input } : { stations: input.stations }) };
    attempts.push(result);
    let draft;
    try {
      draft = io.draft(id, [{ ...task, input }]);
    } catch (error) {
      result.rejected = rejection(error);
      result.score = { loss: null, reasons: [result.rejected] };
      return result;
    }
    result.revision = draft.revision;
    drafts.set(id, draft);
    const observed = await readView(draft.file, 'front');
    result.observed = observed;
    result.score = score(m, g, geometry, observed);
    if (warp || p.bridge || (g === bigger && !p.direct)) checkReach(io, draft, g, result, g !== limited);
    return result;
  };
  // Decide the viable step before running its same-height direct control.
  // Every trial reads the same immutable source. Failed extensions stay in
  // the denominator and never stand in for the regular protected branch.
  const join = bridge(io, m, limited);
  const bigger = enlargement(m, limited);
  let large;
  if (join) {
    g = join.goal;
    const before = await attempt('joined', predict(io, m, g, join.p));
    const next = feedback(g, before.p, before.score);
    if (next) await attempt('joined_feedback', predict(io, m, g, next));
    large = select(attempts, Math.abs(g.h - g.achieved) / g.H);
    if (!large) g = limited;
  }
  // The inverse problem (enlarging a small head) shortens the trunk.
  // Spend at most a quarter of the free longitudinal span. The measured
  // width, shape, contact and new landmark checks still have to succeed.
  if (bigger) {
    g = bigger;
    const first = await attempt('enlarged', candidates(io, m, g)[0]);
    const next = feedback(g, first.p, first.score);
    if (next) await attempt('enlarged_feedback', predict(io, m, g, next));
    large = select(attempts, Math.abs(g.h - g.achieved) / g.H);
    if (!large) g = limited;
  }
  const tryReach = async (id, p) => {
    const task = p.elastic ? elasticTask(m, g, p) : reachTask(io, m, g, p);
    let trial;
    if (task) {
      try {
        trial = predict(io, m, g, p, task);
      } catch (error) {
        const message = error.stderr?.toString().trim() ?? '';
        if (!/warp (target: (degenerate triangle|triangles? )|linear path: triangle )/.test(message))
          throw error;
      }
    }
    if (trial) return attempt(id, trial);
    const rejected = 'unverified_mesh';
    attempts.push({ id, p, rejected, score: { loss: null, reasons: [rejected] } });
  };
  const details = async (id) => {
    const p = ornamentPlan(m, g);
    if (!p) return;
    const first = await tryReach(id, p);
    const aligned = !!m.detail.carried?.length;
    if (!m.detail.ties?.length && !aligned) return first;
    const paired = await tryReach(id + '_tied', { ...p, ornaments: { ...p.ornaments, tied: true, aligned } });
    return select([first, paired].filter(Boolean), Infinity);
  };
  const extended = !large && (reach(io, m, limited) ?? extension(m, limited));
  if (extended) {
    g = extended.goal;
    const start = attempts.length;
    const first = await tryReach('extended', extended.p);
    const detail = extended.p.elastic && (await details('extended_detail'));
    const seed = select([first, detail].filter(Boolean), Infinity);
    const adjust = seed && feedback(g, seed.p, seed.score);
    if (adjust) await tryReach('extended_feedback', adjust);
    else if (extended.p.elastic && !seed)
      await tryReach('extended_relaxed', { ...extended.p, stiffness: 3, shear: 2 });
    const retry = extended.p.elastic && !seed && stanceRetry(m, g, attempts.slice(start));
    if (retry) {
      const result = await tryReach('extended_stance', retry);
      const correction = result && feedback(g, retry, result.score);
      if (correction) await tryReach('stance_feedback', correction);
    }
    large = select(attempts, Math.abs(g.h - g.achieved) / g.H);
    if (!large) g = limited;
  }
  const ordered = large ? [large] : candidates(io, m, g);
  const predictions = ordered.map(({ p, geometry }) => ({ p, ...geometry }));
  const direct = await attempt('direct', predict(io, m, g, { height: g.achieved, direct: true }));
  // A fairer control gets exactly the same bounded height feedback as
  // the protected form. Record both branches separately from the winner.
  const adjust = feedback(g, direct.p, direct.score);
  if (adjust) await attempt('direct_feedback', predict(io, m, g, adjust));
  if (!large) {
    const first = await attempt('matched', ordered[0]);
    // Check a different transition against the raster, not just its proxy.
    const other =
      ordered.find((c) => c.p.neck !== first.p.neck) ??
      ordered.find((c) => c.p.taper !== first.p.taper && c.p.carry !== first.p.carry);
    const next = await attempt('alternate', other);
    const detail = await details('detail');
    let fitted = select([first, next, detail].filter(Boolean), Infinity);
    if (!fitted && first.p.stiffness && next.p.stiffness)
      fitted = select(
        [
          await attempt(
            'uniform',
            ordered.find((c) => !c.p.stiffness),
          ),
        ],
        Infinity,
      );
    if (fitted) {
      const p = feedback(g, fitted.p, fitted.score);
      if (p?.elastic) await tryReach('corrected', p);
      else if (p) await attempt('corrected', predict(io, m, g, p));
    }
  }
  const initialError = Math.abs(g.h - g.achieved) / g.H;
  const simple = select(
    attempts.filter((a) => a.p.direct),
    initialError,
  );
  const shaped = select(
    attempts.filter((a) => !a.p.direct),
    initialError,
  );
  // The direct control has no mesh, rigid shoe guarantee or support check.
  const best = large ?? select(attempts, initialError);
  for (const a of attempts)
    if (a.revision && (a.id === 'direct' || a === best)) {
      a.output = io.prove(a.id, drafts.get(a.id));
    }
  const checkDetail =
    best &&
    (best.p.ornaments || m.detail?.carried?.length || best.geometry.terms.ornament_rms > 0.25 || best.geometry.terms.ornament_bow > 0.006);
  return {
    goal: g,
    status: best ? 'draft' : 'abstained',
    winner: best?.id ?? null,
    reasons: best ? [] : ['no_verified_improvement'],
    risks: [
      ...risks(m),
      ...(checkDetail ? ['inspect_detail_shape'] : []),
      ...(large ? ['large_proportion_change'] : []),
      ...(best?.score.tracking ? ['inspect_tracked_landmarks'] : []),
    ],
    predictions,
    attempts,
    ...(extended || join || bigger ? { limited_goal: limited, review_required: !!large } : {}),
    direct_best: simple?.id ?? null,
    shaped_best: shaped?.id ?? null,
  };
}

export async function flat(
  { cli, file, dir, render, heads, layered, rep = 'front', eyes, measureOnly },
  readView,
) {
  mkdirSync(dir);
  const bytes = readFileSync(file);
  const summary = {
    schema: 'drawing-study-v1',
    kind: layered ? 'layers' : 'flat',
    digest: createHash('sha256').update(bytes).digest('hex'),
    rep,
    status: 'abstained',
  };
  try {
    const { source, pad } = layered
      ? { source: JSON.parse(bytes), pad: 0 }
      : await drawing(bytes, async () => (await readView(file, undefined, summary.digest)).rgba);
    summary.pad = pad;
    const io = project(cli, dir, source, rep, render);
    summary.base = { revision: io.base.revision, ...io.prove('base', io.base) };
    const m = (summary.measurement = await readView(io.base.file, rep));
    if (layered) {
      const { portrait } = await import('./portrait.mjs');
      Object.assign(summary, await portrait(io, readView, m, rep, eyes, measureOnly));
    } else if (m.reasons.length) summary.reasons = m.reasons;
    else if (measureOnly) summary.status = 'measured';
    else Object.assign(summary, await solve(io, readView, m, heads));
  } catch (err) {
    summary.status = 'error';
    summary.error = (err.stderr?.toString().trim() || err.message).slice(0, 1200);
  }
  summary.review_required = !!(
    summary.review_required ||
    summary.risks?.length ||
    summary.goal?.clipped ||
    summary.reasons?.includes('unverified_face_boundary')
  );
  save(join(dir, 'summary.json'), summary);
  return summary;
}
