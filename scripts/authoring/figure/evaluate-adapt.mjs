#!/usr/bin/env node
// Real-asset opt-in identity_trial surface adapt and restore_history evaluation CLI.
// Usage: node scripts/authoring/figure/evaluate-adapt.mjs <voxlet-bin> <manifest.json> <existing-.context-dir>
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { isDeepStrictEqual as eq } from 'node:util';
import { scoreImport } from './identity-evidence.mjs';
import { assert, dirBytes, isObj, isStr, isUInt, ms, prepareRun, runEntity } from './identity-experiment.mjs';

const ADAPT_DELTA = [0, -0.12, 0], ADAPT_RADIUS = 3, ADAPT_SPACING = 0.64, MAX_PASSES = 6, ADAPT_REPAIR_GAPS = false;
const POS_TOL = 1e-4, MAX_BUF = 64 * 1024 * 1024, DELTA_LEN = Math.hypot(...ADAPT_DELTA);
const DELTA_UNIT = ADAPT_DELTA.map((v) => v / DELTA_LEN);
const isVec3 = (v) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);
const mid3 = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
const maxDiff3 = (a, b) => Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]), Math.abs(a[2] - b[2]));
const cellOf = (v) => Math.floor(v / ADAPT_RADIUS);

function runEntityDraft(voxletBin, projectDir, reqDir, name, draftOpId, payload) {
  const reqFile = path.join(reqDir, `${name}.json`); writeFileSync(reqFile, JSON.stringify(payload));
  const t0 = performance.now();
  return { data: JSON.parse(execFileSync(voxletBin, ['entity', 'query', projectDir, '--draft', draftOpId, '--request', reqFile], { encoding: 'utf8', maxBuffer: MAX_BUF })), elapsedMs: ms(t0) };
}
function extractInkPatch(surfResp, expectedRev, part, caseId) {
  assert(isObj(surfResp) && surfResp.revision === expectedRev, `${caseId}: surface_sources revision mismatch`);
  const patch = surfResp.evidence?.nodes?.[part]?.source?.patches?.ink;
  assert(patch?.shape?.kind === 'points' && isObj(patch.shape.points) && isObj(patch.material), `${caseId}: missing ink patch ${part}`);
  return { points: patch.shape.points, material: patch.material };
}

// Spatial hash grid (cell size = ADAPT_RADIUS) for O(1) amortized core-distance checks.
function makeCoreLookup(positions) {
  const cells = new Map();
  for (const p of positions) {
    const k = `${cellOf(p[0])},${cellOf(p[1])},${cellOf(p[2])}`, b = cells.get(k);
    if (b) b.push(p); else cells.set(k, [p]);
  }
  return (pos, maxDist) => {
    const cx = cellOf(pos[0]), cy = cellOf(pos[1]), cz = cellOf(pos[2]);
    let best = Infinity;
    for (let dx = -1; dx <= 1; dx += 1) for (let dy = -1; dy <= 1; dy += 1) for (let dz = -1; dz <= 1; dz += 1)
      for (const c of cells.get(`${cx + dx},${cy + dy},${cz + dz}`) ?? []) best = Math.min(best, Math.hypot(pos[0] - c[0], pos[1] - c[1], pos[2] - c[2]));
    return best <= maxDist ? best : Infinity;
  };
}

function verifySurfaceUnchanged(surfData, rev, allParts, beforeByPart, caseId, label) {
  for (const part of allParts) {
    const bPts = beforeByPart.get(part).points, aPts = extractInkPatch(surfData, rev, part, caseId).points, ids = Object.keys(bPts);
    assert(Object.keys(aPts).length === ids.length, `${caseId}: ${label} point count mismatch on ${part}`);
    for (const id of ids) assert(id in aPts && eq(aPts[id], bPts[id]), `${caseId}: ${label} mismatch on ${part}/${id}`);
  }
}

function verifyDraftAndLineage(draftResp, rev, candRev, target, targetTable, siblingIds, beforePts, afterPts, as, caseId) {
  const mig = draftResp.data?.evidence?.identity_migration;
  assert(draftResp.data?.entity_id === caseId && draftResp.data?.revision === rev && isObj(mig) && mig.entity_id === caseId
    && mig.base_revision === rev && mig.candidate_revision === candRev && mig.part === targetTable.part && mig.surface === targetTable.surface
    && isStr(mig.transition_id) && mig.trial?.eligible === true && Array.isArray(mig.issues) && mig.issues.length === 0
    && isObj(mig.next_table) && mig.next_table.revision === candRev, `${caseId}: adapt draft proof invalid`);
  const ink = mig.patches?.ink, collapses = ink?.collapses ?? [];
  assert(isObj(ink) && ink.replaced === 0 && ink.unconfirmed === 0 && Array.isArray(ink.derivations) && Array.isArray(collapses)
    && ink.derivations.length === as.split_points + as.repaired_gaps && collapses.length === as.merged_points, `${caseId}: draft ink counts mismatch`);

  let prevDerivOp = -1, prevColOp = -1;
  const latestDerivIdx = new Map(), events = [];
  for (let i = 0; i < ink.derivations.length; i += 1) {
    const d = ink.derivations[i];
    assert(isObj(d) && isUInt(d.operation) && d.operation >= prevDerivOp && isStr(d.child)
      && Array.isArray(d.parents) && d.parents.length === 2 && d.parents.every(isStr), `${caseId}: bad derivation[${i}]`);
    prevDerivOp = d.operation; latestDerivIdx.set(d.child, i); events.push({ kind: 'derive', op: d.operation, idx: i, d });
  }
  for (let i = 0; i < collapses.length; i += 1) {
    const col = collapses[i];
    assert(isObj(col) && isUInt(col.operation) && col.operation >= prevColOp && isStr(col.removed) && isStr(col.kept) && col.removed !== col.kept, `${caseId}: bad collapse[${i}]`);
    prevColOp = col.operation; events.push({ kind: 'collapse', op: col.operation, idx: i, col });
  }
  events.sort((a, b) => a.op - b.op);

  // Replay ownership propagation in operation order; child inherits only when all contributors share owner.
  const owner = new Map();
  for (const grp of targetTable.links.groups) for (const p of grp.particles) if (p.kind === 'point' && p.patch === 'ink') owner.set(p.point_id, grp.id);
  const expectedInher = new Array(ink.derivations.length), collapsedToKept = new Map(), collapsedTargetIds = new Set();
  for (const ev of events) if (ev.kind === 'derive') {
    const { d, idx } = ev; owner.delete(d.child);
    const contribs = d.witnesses ? [...d.parents, ...d.witnesses] : d.parents;
    const defined = contribs.map((id) => owner.get(id)).filter((o) => o !== undefined), uniq = new Set(defined);
    if (defined.length === contribs.length && uniq.size === 1) { owner.set(d.child, defined[0]); expectedInher[idx] = { kind: 'inherited', group: defined[0] }; }
    else expectedInher[idx] = uniq.size > 1 ? { kind: 'different_groups' } : { kind: 'unbound' };
  } else {
    const { removed, kept } = ev.col; assert(!siblingIds.has(removed), `${caseId}: pinned sibling ${removed} collapsed`);
    const remOwner = owner.get(removed);
    if (remOwner !== undefined) { assert(owner.get(kept) === remOwner, `${caseId}: collapse ${removed}->${kept} crossed ownership`); if (remOwner === target.group && removed in beforePts) collapsedTargetIds.add(removed); }
    owner.delete(removed); collapsedToKept.set(removed, kept);
  }
  const derivationsByChild = new Map(), inheritedTargetIds = new Set();
  let inheritedCount = 0, unboundCount = 0, diffGroupCount = 0, supersededCount = 0;
  for (let i = 0; i < ink.derivations.length; i += 1) {
    const d = ink.derivations[i], exp = latestDerivIdx.get(d.child) === i && (d.child in afterPts) ? expectedInher[i] : { kind: 'superseded' };
    assert(eq(d.inheritance, exp), `${caseId}: derivation ${d.child} inheritance mismatch`);
    if (exp.kind === 'inherited') { assert(exp.group === target.group, `${caseId}: wrong group ${exp.group} inherited ${d.child}`); inheritedCount += 1; inheritedTargetIds.add(d.child); }
    else if (exp.kind === 'unbound') unboundCount += 1; else if (exp.kind === 'different_groups') diffGroupCount += 1; else supersededCount += 1;
    if (latestDerivIdx.get(d.child) === i) derivationsByChild.set(d.child, d);
  }
  return { mig, ink, derivationsByChild, collapsedToKept, collapsedTargetIds, inheritedTargetIds, inheritedCount, unboundCount, diffGroupCount, supersededCount };
}

function runSurfaceAdapt(ctx) {
  const { c, edit, query, draftQuery, target, targetTable, targetGroup, allParts, beforeByPart, confirmedBindings, siblings, baseRev, confirmedGen, confirmedId } = ctx;
  let { rev, gen } = ctx;
  const targetIds = new Set(targetGroup.particles.map((p) => { assert(p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id), `${c.id}: non-ink target`); return p.point_id; }));
  const siblingIds = new Set();
  for (const grp of targetTable.links.groups) if (grp.id !== target.group) for (const p of grp.particles) if (p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id)) siblingIds.add(p.point_id);

  const trial = edit('07-surface-adapt-trial', {
    operation_id: 'surface-adapt-trial', base_revision: rev, mode: 'identity_trial', base_generation: gen, identity_id: confirmedId, target,
    edit: { kind: 'adapt', surface: { delta: ADAPT_DELTA, radius: ADAPT_RADIUS, spacing: ADAPT_SPACING, repair_gaps: ADAPT_REPAIR_GAPS } },
  });
  const candRev = trial.data.entry?.candidate_revision, summary = trial.data.identity_summary, as = summary?.adapt?.surface;
  assert(trial.data.entry?.state === 'draft' && trial.data.entry.eligible === true && isStr(candRev) && candRev !== rev
    && isObj(summary) && summary.edit?.kind === 'adapt' && summary.edit?.surface?.passes === MAX_PASSES && summary.identity_id === confirmedId && summary.changed_cells === 0
    && isUInt(summary.changed_particles) && summary.surface_scope === 'shared' && Array.isArray(summary.also_affected) && summary.also_affected.length === 0
    && isObj(as) && summary.adapt.drawing === undefined && isUInt(as.passes) && as.passes >= 1 && as.passes <= MAX_PASSES
    && isUInt(as.moved_points) && isUInt(as.followers) && isUInt(as.split_points) && isUInt(as.merged_points)
    && as.repaired_gaps === 0 && isUInt(as.points_before) && isUInt(as.points_after) && typeof as.stable === 'boolean'
    && as.moved_points === targetIds.size + as.followers && summary.changed_particles >= as.moved_points
    && summary.changed_particles <= as.moved_points + as.merged_points
    && as.points_after === as.points_before + as.split_points + as.repaired_gaps - as.merged_points, `${c.id}: adapt trial/summary invalid`);
  if (as.passes < MAX_PASSES || (as.split_points === 0 && as.merged_points === 0)) assert(as.stable === true, `${c.id}: expected stable=true`);

  const draftResp = draftQuery('08-surface-adapt-draft', 'surface-adapt-trial', { op: 'identity_draft', base_revision: rev, candidate_revision: candRev, scope: { kind: 'bindings', table: targetTable } });
  const acc = edit('09-surface-adapt-accept', { operation_id: 'surface-adapt-trial', base_revision: rev, mode: 'accept', candidate_revision: candRev });
  assert(acc.data.entry?.state === 'accepted' && acc.data.active_revision === candRev && acc.data.active_generation === gen + 1, `${c.id}: accept pin mismatch`);
  rev = acc.data.active_revision; gen = acc.data.active_generation;
  const afterSurf = query('10-surface-after', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  const beforeTarget = beforeByPart.get(target.name), afterTarget = extractInkPatch(afterSurf.data, rev, target.name, c.id);
  const lineage = verifyDraftAndLineage(draftResp, baseRev, candRev, target, targetTable, siblingIds, beforeTarget.points, afterTarget.points, as, c.id);
  const { mig, ink, derivationsByChild, collapsedToKept, collapsedTargetIds, inheritedTargetIds } = lineage;

  // Verify stored bindings, unchanged drawing cells, draft next_table == accepted target table, and siblings.
  const expectedTargetParticles = targetGroup.particles.length + inheritedTargetIds.size - collapsedTargetIds.size;
  const reopen = query('11-reopen-catalog', { op: 'identity_catalog', target }).data, afterBindings = query('12-reopen-bindings', { op: 'identity_bindings' }).data;
  assert(reopen.revision === rev && reopen.generation === gen && isStr(reopen.identity_id) && reopen.targets?.length === 1
    && reopen.targets[0].cell_count === targetGroup.cells.length && reopen.targets[0].particle_count === expectedTargetParticles
    && afterBindings.revision === rev && afterBindings.generation === gen && afterBindings.identity_id === reopen.identity_id
    && isObj(afterBindings.bindings?.tables) && Object.keys(afterBindings.bindings?.pending ?? {}).length === 0
    && Object.keys(afterBindings.bindings.tables).length === allParts.length && eq(afterBindings.bindings.tables[target.name], mig.next_table), `${c.id}: accepted bindings mismatch`);
  for (const [partName, preTable] of Object.entries(confirmedBindings.bindings.tables)) if (partName !== target.name) {
    const mt = afterBindings.bindings.tables[partName];
    assert(mt && mt.entity_id === c.id && mt.revision === rev && eq(mt.links, preTable.links), `${c.id}: non-target table ${partName} changed`);
  }
  const afterGroupById = new Map(afterBindings.bindings.tables[target.name].links.groups.map((g) => [g.id, g]));
  for (const grp of targetTable.links.groups) {
    const ag = afterGroupById.get(grp.id); assert(ag && eq(ag.cells, grp.cells), `${c.id}: drawing cells changed for ${grp.id}`);
    if (grp.id !== target.group) assert(eq(ag.particles, grp.particles), `${c.id}: sibling ${grp.id} particles changed`);
    else {
      const actualIds = new Set(ag.particles.map((p) => p.point_id));
      assert(ag.particles.length === expectedTargetParticles && actualIds.size === ag.particles.length, `${c.id}: target particle set invalid`);
      for (const id of targetIds) assert(actualIds.has(id) === !collapsedTargetIds.has(id), `${c.id}: target ${id} membership mismatch`);
      for (const id of inheritedTargetIds) assert(actualIds.has(id), `${c.id}: inherited ${id} missing`);
    }
  }
  for (let i = 0; i < siblings.length; i += 1) {
    const s = siblings[i], id = query(`13-sibling-after-${i}`, { op: 'identity', table: afterBindings.bindings.tables[s.part], from: { kind: 'group', id: s.group } }).data.evidence?.identity;
    assert(id && JSON.stringify([id.rgba, id.materials]) === s.before, `${c.id}: sibling ${s.part}/${s.group} changed`);
  }

  // Verify raw before/after surface_sources geometry in O(n).
  const beforePts = beforeTarget.points, afterPts = afterTarget.points, beforeIds = Object.keys(beforePts), afterIds = Object.keys(afterPts);
  assert(as.points_before === beforeIds.length && as.points_after === afterIds.length, `${c.id}: summary point count mismatch`);
  const minCoreDist = makeCoreLookup([...targetIds].map((id) => { assert(isVec3(beforePts[id]?.pos), `${c.id}: missing core pos ${id}`); return beforePts[id].pos; }));
  let coreMoved = 0, followersObserved = 0, pinnedChecked = 0, otherPartChecked = 0, collapsedUnbound = 0, observedRemoved = 0;
  let maxCoreError = 0, maxPinnedError = 0, maxFollowerDist = 0, maxBirthMidpointError = 0;
  for (const part of allParts) if (part !== target.name) {
    const bPts = beforeByPart.get(part).points, aPts = extractInkPatch(afterSurf.data, rev, part, c.id).points, ids = Object.keys(bPts);
    assert(Object.keys(aPts).length === ids.length, `${c.id}: non-target part ${part} count changed`);
    for (const id of ids) { assert(id in aPts && eq(aPts[id], bPts[id]), `${c.id}: non-target ${part}/${id} changed`); otherPartChecked += 1; }
  }
  for (const id of beforeIds) {
    if (!(id in afterPts)) { observedRemoved += 1; assert(collapsedToKept.has(id) && !siblingIds.has(id), `${c.id}: bad removal ${id}`); if (!targetIds.has(id)) collapsedUnbound += 1; continue; }
    const b = beforePts[id].pos, a = afterPts[id].pos; assert(isVec3(b) && isVec3(a), `${c.id}: missing pos ${id}`);
    const dx = a[0] - b[0], dy = a[1] - b[1], dz = a[2] - b[2];
    if (targetIds.has(id)) {
      const err = maxDiff3([dx, dy, dz], ADAPT_DELTA); if (err > maxCoreError) maxCoreError = err;
      assert(err <= POS_TOL, `${c.id}: core ${id} displacement error ${err}`); coreMoved += 1;
    } else if (siblingIds.has(id)) {
      const err = maxDiff3(a, b); if (err > maxPinnedError) maxPinnedError = err;
      assert(err === 0 && eq(afterPts[id], beforePts[id]), `${c.id}: pinned sibling ${id} changed`); pinnedChecked += 1;
    } else if (dx !== 0 || dy !== 0 || dz !== 0) {
      followersObserved += 1;
      const proj = dx * DELTA_UNIT[0] + dy * DELTA_UNIT[1] + dz * DELTA_UNIT[2];
      const perp = Math.hypot(dx - proj * DELTA_UNIT[0], dy - proj * DELTA_UNIT[1], dz - proj * DELTA_UNIT[2]);
      const dist = minCoreDist(b, ADAPT_RADIUS + POS_TOL);
      assert(perp <= POS_TOL && proj > 0 && proj <= DELTA_LEN + POS_TOL && Number.isFinite(dist), `${c.id}: follower ${id} out of bounds`);
      if (dist > maxFollowerDist) maxFollowerDist = dist;
    } else assert(eq(afterPts[id], beforePts[id]), `${c.id}: stationary unbound ${id} changed`);
  }
  assert(ink.removed === observedRemoved && ink.retained === beforeIds.length - observedRemoved && coreMoved + collapsedTargetIds.size === targetIds.size
    && pinnedChecked === siblingIds.size && followersObserved <= as.followers && as.followers <= followersObserved + collapsedUnbound, `${c.id}: raw point accounting mismatch`);

  // Memoized O(n) resolvers for chained derivations and optional collapsed parents.
  const posMemo = new Map(), matMemo = new Map();
  const resolvePos = (id) => posMemo.get(id) ?? (() => {
    const res = id in afterPts ? { pos: afterPts[id].pos, exact: true } : id in beforePts ? { pos: beforePts[id].pos, exact: false } : (() => {
      const d = derivationsByChild.get(id); assert(d, `${c.id}: unresolvable parent pos ${id}`);
      const p0 = resolvePos(d.parents[0]), p1 = resolvePos(d.parents[1]);
      return { pos: mid3(p0.pos, p1.pos), exact: p0.exact && p1.exact };
    })();
    posMemo.set(id, res); return res;
  })();
  const resolveMat = (id) => matMemo.get(id) ?? (() => {
    const mat = id in afterPts ? (afterPts[id].material ?? afterTarget.material) : id in beforePts ? (beforePts[id].material ?? beforeTarget.material) : resolveMat(derivationsByChild.get(id)?.parents[0]);
    assert(isObj(mat), `${c.id}: unresolvable material ${id}`); matMemo.set(id, mat); return mat;
  })();

  let observedAdded = 0;
  for (const id of afterIds) {
    if (id in beforePts) continue;
    observedAdded += 1;
    const d = derivationsByChild.get(id); assert(d, `${c.id}: born point ${id} missing from draft derivations`);
    const a = afterPts[id].pos, p0 = resolvePos(d.parents[0]), p1 = resolvePos(d.parents[1]);
    assert(isVec3(a) && isVec3(p0.pos) && isVec3(p1.pos), `${c.id}: missing birth/parent pos ${id}`);
    const err = maxDiff3(a, mid3(p0.pos, p1.pos)), tol = p0.exact && p1.exact ? POS_TOL : DELTA_LEN + POS_TOL;
    if (err > maxBirthMidpointError) maxBirthMidpointError = err;
    assert(err <= tol, `${c.id}: born point ${id} midpoint error ${err} > ${tol}`);
    const m0 = resolveMat(d.parents[0]), m1 = resolveMat(d.parents[1]), mc = afterPts[id].material ?? afterTarget.material;
    assert(eq(m0, m1) && eq(mc, m0), `${c.id}: cross-material birth ${id}`);
  }
  assert(ink.added === observedAdded, `${c.id}: ink.added (${ink.added}) != observed (${observedAdded})`);

  // Restore history to pre-adapt confirmed snapshot and verify exact original revision, bindings, and raw geometry.
  const restored = edit('14-surface-adapt-restore', { operation_id: 'restore-after-surface-adapt', base_revision: rev, base_generation: gen, mode: 'restore_history', generation: confirmedGen, revision: baseRev });
  assert(restored.data.entry?.state === 'restored' && restored.data.active_revision === baseRev && restored.data.active_generation === gen + 1, `${c.id}: restore pin mismatch`);
  rev = restored.data.active_revision; gen = restored.data.active_generation;
  const restoredCat = query('15-restored-catalog', { op: 'identity_catalog' }).data, restoredBindings = query('16-restored-bindings', { op: 'identity_bindings' }).data;
  assert(restoredCat.revision === baseRev && restoredCat.generation === gen && restoredCat.identity_id === confirmedId
    && restoredBindings.revision === baseRev && restoredBindings.generation === gen && eq(restoredBindings.bindings, confirmedBindings.bindings), `${c.id}: restored state mismatch`);
  verifySurfaceUnchanged(query('17-restored-sources', { op: 'surface_sources', rep: 'dots', revision: baseRev, parts: allParts }).data, baseRev, allParts, beforeByPart, c.id, 'adapt_restore');

  const result = {
    status: 'accepted', part: target.name, group: target.group, after_revision: candRev, passes: as.passes, stable: as.stable,
    points_before: as.points_before, points_after: as.points_after, moved_points: as.moved_points, followers: as.followers, observed_followers: followersObserved,
    core_moved: coreMoved, changed_particles: summary.changed_particles, split_points: as.split_points, merged_points: as.merged_points, repaired_gaps: as.repaired_gaps,
    observed_added: observedAdded, observed_removed: observedRemoved, inherited_children: lineage.inheritedCount, unbound_children: lineage.unboundCount,
    different_group_children: lineage.diffGroupCount, superseded_children: lineage.supersededCount, pinned_checked: pinnedChecked, other_part_checked: otherPartChecked,
    siblings_checked: siblings.length, max_core_error: Number(maxCoreError.toExponential(3)), max_pinned_error: maxPinnedError, max_follower_dist: Number(maxFollowerDist.toFixed(6)),
    max_birth_midpoint_error: Number(maxBirthMidpointError.toExponential(3)), draft_proof: { verified: true, transition_id: mig.transition_id },
    restore: { restored: true, target_generation: confirmedGen, active_generation: gen, revision: rev, identity_id: restoredCat.identity_id },
  };
  return { elapsedMs: Number((trial.elapsedMs + acc.elapsedMs).toFixed(3)), restoreMs: restored.elapsedMs, result };
}

function runCase(voxletBin, c, sourcePaths, runDir) {
  const caseDir = path.join(runDir, c.id), projectDir = path.join(caseDir, 'project'), reqDir = path.join(caseDir, 'requests');
  mkdirSync(reqDir, { recursive: true });
  const edit = (n, b) => runEntity(voxletBin, 'edit', projectDir, reqDir, n, b), query = (n, b) => runEntity(voxletBin, 'query', projectDir, reqDir, n, b), draftQuery = (n, id, b) => runEntityDraft(voxletBin, projectDir, reqDir, n, id, b);
  const regions = c.labels.map((l) => (l.rect === undefined ? { part: l.part, group: l.group } : { part: l.part, group: l.group, rect: l.rect }));
  const input = c.max_edge == null ? { kind: 'layers', layers: sourcePaths } : { kind: 'layers', layers: sourcePaths, max_edge: c.max_edge };
  const imp = edit('01-import', { mode: 'identity_import', entity_id: c.id, license: c.license ?? '', input, regions, ...(c.paint != null ? { policy: { visual_review: false } } : {}) });
  const report = imp.data.identity_import, baseRev = imp.data.revision, importScore = scoreImport(report, c.labels), baseCat = query('02-baseline-catalog', { op: 'identity_catalog' }).data;
  assert(isStr(baseRev) && report?.basis === 'sampled_ink' && report.confirmed === false && baseCat.revision === baseRev && baseCat.generation === 1 && baseCat.identity_id === null
    && Array.isArray(baseCat.targets) && baseCat.targets.length === 0 && Object.keys(baseCat.pending ?? {}).length === 0, `${c.id}: invalid import or non-empty baseline catalog`);
  const timing = { import: imp.elapsedMs, confirm: null, surface_adapt: null, surface_restore: null };
  if (c.paint == null) return { id: c.id, case_dir: caseDir, negative_import: true, skipped: true, skip_reason: 'no_paint_label', revision: baseRev, import_score: importScore, timing_ms: timing, storage_bytes_delta: null, surface_adapt: null };
  assert(importScore.exact, `${c.id}: positive paint case import mismatch`);
  const caps = query('02b-capabilities', { op: 'history' }).data.capabilities?.identity_trial;
  assert(Array.isArray(caps) && caps.includes('adapt'), `${c.id}: adapt capability missing`);
  const tables = report.tables ?? []; assert(tables.length > 0, `${c.id}: exact import produced no tables`);
  const bytesBefore = dirBytes(projectDir);
  let rev = baseRev, gen = baseCat.generation, confirmMs = 0;
  for (let i = 0; i < tables.length; i += 1) {
    const table = tables[i]; assert(table.entity_id === c.id && table.revision === rev, `${c.id}: table pin mismatch`);
    const saved = edit(`03-confirm-${i}`, { operation_id: `confirm-${i}-${table.part}`, base_revision: rev, mode: 'save_identity', base_generation: gen, name: table.part, table });
    assert(saved.data.active_revision === rev && saved.data.active_generation === gen + 1, `${c.id}: confirm pin mismatch`);
    gen = saved.data.active_generation; confirmMs += saved.elapsedMs;
  }
  timing.confirm = Number(confirmMs.toFixed(3));
  const storageDelta = dirBytes(projectDir) - bytesBefore, confirmedGen = gen;
  const confirmedCat = query('04-confirmed-catalog', { op: 'identity_catalog' }).data, confirmedBindings = query('04b-confirmed-bindings', { op: 'identity_bindings' }).data;
  assert(confirmedCat.revision === rev && confirmedCat.generation === confirmedGen && isStr(confirmedCat.identity_id) && confirmedBindings.revision === rev
    && confirmedBindings.generation === confirmedGen && confirmedBindings.identity_id === confirmedCat.identity_id && Object.keys(confirmedBindings.bindings?.pending ?? {}).length === 0, `${c.id}: confirmed pins mismatch`);
  const confirmedId = confirmedCat.identity_id, target = { name: c.paint.part, group: c.paint.group }, targetTable = confirmedBindings.bindings.tables[target.name];
  const targetGroup = targetTable?.links?.kind === 'groups' ? targetTable.links.groups.find((g) => g.id === target.group) : null;
  assert(targetGroup && targetGroup.cells.length > 0 && targetGroup.particles.length > 0, `${c.id}: missing confirmed target group`);

  const allParts = tables.map((t) => t.part), beforeSurf = query('05-surface-before', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  const beforeByPart = new Map(allParts.map((part) => [part, extractInkPatch(beforeSurf.data, rev, part, c.id)])), siblings = [];
  for (const [partName, table] of Object.entries(confirmedBindings.bindings.tables)) for (const grp of table.links?.groups ?? []) if (!(partName === target.name && grp.id === target.group)) {
    const id = query(`06-sibling-before-${siblings.length}`, { op: 'identity', table, from: { kind: 'group', id: grp.id } }).data.evidence?.identity;
    assert(id && Array.isArray(id.rgba) && Array.isArray(id.materials), `${c.id}: missing sibling evidence`);
    siblings.push({ part: partName, group: grp.id, before: JSON.stringify([id.rgba, id.materials]) });
  }
  const adaptRun = runSurfaceAdapt({ c, edit, query, draftQuery, target, targetTable, targetGroup, allParts, beforeByPart, confirmedBindings, siblings, baseRev, confirmedGen, confirmedId, rev, gen });
  timing.surface_adapt = adaptRun.elapsedMs; timing.surface_restore = adaptRun.restoreMs;
  return { id: c.id, case_dir: caseDir, negative_import: false, skipped: false, skip_reason: null, revision: baseRev, import_score: importScore, timing_ms: timing, storage_bytes_delta: storageDelta, surface_adapt: adaptRun.result };
}

try {
  const { voxletBin, manifestPath, validated, runDir, summaryPath } = prepareRun(process.argv.slice(2), 'usage: node evaluate-adapt.mjs <voxlet> <manifest.json> <existing-.context-folder>', 'adapt-eval-');
  const cases = validated.map(({ c, sourcePaths }) => runCase(voxletBin, c, sourcePaths, runDir));
  const positive = cases.filter((r) => !r.skipped), skipped = cases.filter((r) => r.skipped), ok = positive.filter((r) => r.surface_adapt?.status === 'accepted');
  const sum = (fn) => ok.reduce((n, r) => n + fn(r.surface_adapt), 0);
  const summary = {
    cases: cases.length, attempted: positive.length, skipped: skipped.length, negative_imports: skipped.length, exact_imports: cases.filter((r) => r.import_score.exact).length,
    wrong_import_samples: cases.reduce((n, r) => n + r.import_score.wrong, 0), missed_import_samples: cases.reduce((n, r) => n + r.import_score.missed, 0),
    surface_adapt: {
      attempted: positive.length, succeeded: ok.length, restored: ok.filter((r) => r.surface_adapt.restore?.restored).length,
      draft_proofs_verified: ok.filter((r) => r.surface_adapt.draft_proof?.verified).length, cases_with_births: ok.filter((r) => r.surface_adapt.observed_added > 0).length,
      cases_with_merges: ok.filter((r) => r.surface_adapt.merged_points > 0).length, stable_cases: ok.filter((r) => r.surface_adapt.stable).length,
      total_moved_points: sum((a) => a.moved_points), total_followers: sum((a) => a.followers), total_split_points: sum((a) => a.split_points),
      total_merged_points: sum((a) => a.merged_points), total_repaired_gaps: sum((a) => a.repaired_gaps), total_observed_added: sum((a) => a.observed_added),
      total_observed_removed: sum((a) => a.observed_removed), total_inherited_children: sum((a) => a.inherited_children), total_unbound_children: sum((a) => a.unbound_children),
      total_different_group_children: sum((a) => a.different_group_children), total_pinned_checked: sum((a) => a.pinned_checked), total_siblings_checked: sum((a) => a.siblings_checked),
      max_core_error: ok.length ? Math.max(...ok.map((r) => r.surface_adapt.max_core_error)) : null,
      max_pinned_error: ok.length ? Math.max(...ok.map((r) => r.surface_adapt.max_pinned_error)) : null,
      max_birth_midpoint_error: ok.length ? Math.max(...ok.map((r) => r.surface_adapt.max_birth_midpoint_error)) : null,
    },
  };
  const payload = `${JSON.stringify({ run_dir: runDir, summary_path: summaryPath, manifest: manifestPath, cases, summary }, null, 2)}\n`;
  writeFileSync(summaryPath, payload); process.stdout.write(payload);
  if (summary.wrong_import_samples > 0 || summary.missed_import_samples > 0 || summary.surface_adapt.succeeded !== summary.surface_adapt.attempted
    || summary.surface_adapt.restored !== summary.surface_adapt.succeeded || summary.surface_adapt.draft_proofs_verified !== summary.surface_adapt.succeeded) process.exitCode = 1;
} catch (err) { process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`); process.exit(1); }
