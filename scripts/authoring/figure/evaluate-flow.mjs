#!/usr/bin/env node
// Real-asset opt-in identity_trial flow (3D surface + 2D drawing) and restore_history evaluation CLI.
// Usage: node scripts/authoring/figure/evaluate-flow.mjs <voxlet-bin> <manifest.json> <existing-.context-dir>
// Manifest matches evaluate-identity.mjs / evaluate-local-deform.mjs:
// `{ cases: [{ id, license?, sources: [{ path, sha256 }], max_edge?, labels: [{ part, group, rect?, expected }], paint? }] }`.
// Verifies raw before/after surface_sources, identity_bindings, draft proof, acceptance pins, and restore_history.
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { isDeepStrictEqual } from 'node:util';
import { scoreImport } from './identity-evidence.mjs';
import { assert, dirBytes, isObj, isStr, isUInt, ms, prepareRun, runEntity } from './identity-experiment.mjs';

const SURFACE_DELTA = [0, -0.3, 0];
const SURFACE_RADIUS = 4;
const SURFACE_SPACING = 1;
const DRAWING_DELTA = [1, 0];
const DRAWING_RADIUS = 4;
const POS_TOL = 1e-4;
const MAX_BUF = 64 * 1024 * 1024;

const isVec3 = (v) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);
const cellKey = ([x, y]) => `${x},${y}`;

function runEntityDraft(voxletBin, projectDir, reqDir, name, draftOpId, payload) {
  const reqFile = path.join(reqDir, `${name}.json`);
  writeFileSync(reqFile, JSON.stringify(payload));
  const t0 = performance.now();
  const out = execFileSync(
    voxletBin,
    ['entity', 'query', projectDir, '--draft', draftOpId, '--request', reqFile],
    { encoding: 'utf8', maxBuffer: MAX_BUF },
  );
  return { data: JSON.parse(out), elapsedMs: ms(t0) };
}

function tryEntityEdit(voxletBin, projectDir, reqDir, name, payload) {
  const reqFile = path.join(reqDir, `${name}.json`);
  writeFileSync(reqFile, JSON.stringify(payload));
  const t0 = performance.now();
  try {
    const out = execFileSync(
      voxletBin,
      ['entity', 'edit', projectDir, '--request', reqFile],
      { encoding: 'utf8', maxBuffer: MAX_BUF, stdio: ['ignore', 'pipe', 'pipe'] },
    );
    return { ok: true, data: JSON.parse(out), elapsedMs: ms(t0) };
  } catch (err) {
    if (!err || typeof err.status !== 'number' || err.status === 0 || err.signal) throw err;
    const stderr = typeof err.stderr === 'string' ? err.stderr.trim() : '';
    const stdout = typeof err.stdout === 'string' ? err.stdout.trim() : '';
    const message = stderr || stdout;
    if (!message) throw err;
    return { ok: false, status: err.status, message, elapsedMs: ms(t0) };
  }
}

// Verbatim rejection substrings from crates/voxlet-authoring/src/identity/flow/drawing/{mod,raster}.rs.
// All other drawing flow errors (budget, invariant, or validation failures) remain fatal.
const DRAWING_REJECTION_RULES = [
  ['blocked_boundary', 'drawing flow would cross transparent, pinned, or out-of-bounds pixels'],
  ['no_op', 'drawing flow produced an identical drawing'],
  ['no_op', 'drawing flow moves no pixels'],
  ['no_op', 'drawing flow moves no selected pixels'],
];

function classifyDrawingRejection(message) {
  if (typeof message !== 'string') return null;
  for (const [category, substring] of DRAWING_REJECTION_RULES) {
    if (message.includes(substring)) return category;
  }
  return null;
}

function verifyDraftProof(draftResp, caseId, rev, candRev, targetTable, label) {
  const mig = draftResp.data?.evidence?.identity_migration;
  assert(
    draftResp.data?.entity_id === caseId && draftResp.data?.revision === rev && isObj(mig)
      && mig.entity_id === caseId && mig.base_revision === rev && mig.candidate_revision === candRev
      && mig.part === targetTable.part && mig.surface === targetTable.surface && isStr(mig.transition_id)
      && mig.trial?.eligible === true && Array.isArray(mig.issues) && mig.issues.length === 0
      && isObj(mig.next_table) && mig.next_table.revision === candRev,
    `${caseId}: ${label} draft proof invalid`,
  );
  return mig;
}

function verifyNonTargetTablesUnchanged(afterBindings, confirmedBindings, targetName, caseId, rev, label) {
  for (const [partName, preTable] of Object.entries(confirmedBindings.bindings.tables)) {
    if (partName === targetName) continue;
    const mt = afterBindings.bindings.tables[partName];
    assert(
      mt && mt.entity_id === caseId && mt.revision === rev && isDeepStrictEqual(mt.links, preTable.links),
      `${caseId}: non-target table ${partName} changed during ${label}`,
    );
  }
}

function restoreToConfirmed(ctx, rev, gen, steps, opId, label, checkSurface) {
  const { c, edit, query, allParts, beforeByPart, confirmedBindings, baseRev, confirmedGen, confirmedId } = ctx;
  const restored = edit(steps.restore, {
    operation_id: opId,
    base_revision: rev,
    base_generation: gen,
    mode: 'restore_history',
    generation: confirmedGen,
    revision: baseRev,
  });
  assert(
    restored.data.entry?.state === 'restored' && restored.data.active_revision === baseRev
      && restored.data.active_generation === gen + 1,
    `${c.id}: ${label} restore pin mismatch`,
  );
  const nextRev = restored.data.active_revision;
  const nextGen = restored.data.active_generation;

  const restoredCat = query(steps.catalog, { op: 'identity_catalog' }).data;
  assert(
    restoredCat.revision === baseRev && restoredCat.generation === nextGen
      && restoredCat.identity_id === confirmedId,
    `${c.id}: ${label} restored catalog mismatch`,
  );
  const restoredBindings = query(steps.bindings, { op: 'identity_bindings' }).data;
  assert(
    restoredBindings.revision === baseRev && restoredBindings.generation === nextGen
      && isDeepStrictEqual(restoredBindings.bindings, confirmedBindings.bindings),
    `${c.id}: ${label} restored bindings mismatch`,
  );
  if (checkSurface) {
    const restoredSurf = query(steps.sources, { op: 'surface_sources', rep: 'dots', revision: baseRev, parts: allParts });
    verifySurfaceUnchanged(restoredSurf.data, baseRev, allParts, beforeByPart, c.id, `${label}_restore`);
  }
  return {
    rev: nextRev,
    gen: nextGen,
    elapsedMs: restored.elapsedMs,
    identityId: restoredCat.identity_id,
  };
}

function extractInkPoints(surfResp, expectedRev, part, caseId) {
  assert(isObj(surfResp) && surfResp.revision === expectedRev, `${caseId}: surface_sources revision mismatch`);
  const patch = surfResp.evidence?.nodes?.[part]?.source?.patches?.ink;
  assert(patch?.shape?.kind === 'points' && isObj(patch.shape.points), `${caseId}: missing raw ink points for ${part}`);
  return patch.shape.points;
}

function verifySiblingsUnchanged(query, prefix, siblings, bindingsTables, caseId) {
  for (let i = 0; i < siblings.length; i += 1) {
    const s = siblings[i];
    const table = bindingsTables[s.part];
    assert(isObj(table), `${caseId}: missing bindings table for sibling part ${s.part}`);
    const id = query(`${prefix}-${i}`, { op: 'identity', table, from: { kind: 'group', id: s.group } }).data.evidence?.identity;
    assert(id && JSON.stringify([id.rgba, id.materials]) === s.before, `${caseId}: sibling ${s.part}/${s.group} changed`);
  }
}

function verifySurfaceUnchanged(afterSurfData, rev, allParts, beforeByPart, caseId, label) {
  for (const part of allParts) {
    const beforePts = beforeByPart.get(part);
    const afterPts = extractInkPoints(afterSurfData, rev, part, caseId);
    const ids = Object.keys(beforePts);
    assert(Object.keys(afterPts).length === ids.length, `${caseId}: ${label} point count mismatch on ${part}`);
    for (const id of ids) {
      assert(id in afterPts, `${caseId}: ${label} missing point ${part}/${id}`);
      assert(isDeepStrictEqual(afterPts[id]?.pos, beforePts[id]?.pos), `${caseId}: ${label} pos mismatch for ${part}/${id}`);
      assert(isDeepStrictEqual(afterPts[id], beforePts[id]), `${caseId}: ${label} record mismatch for ${part}/${id}`);
    }
  }
}

function minDistToCore(pos, corePositions) {
  let best = Infinity;
  for (const c of corePositions) {
    const d = Math.hypot(pos[0] - c[0], pos[1] - c[1], pos[2] - c[2]);
    if (d < best) best = d;
  }
  return best;
}

function runSurfaceFlow(ctx) {
  const { c, edit, query, draftQuery, target, targetTable, targetGroup, allParts, beforeByPart, confirmedBindings, siblings } = ctx;
  const { confirmedGen, confirmedId } = ctx;
  let { rev, gen } = ctx;

  const targetIds = new Set(targetGroup.particles.map((p) => {
    assert(p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id), `${c.id}: non-ink target particle`);
    return p.point_id;
  }));
  const siblingIdsOnTargetPart = new Set();
  for (const grp of targetTable.links?.groups ?? []) {
    if (grp.id === target.group) continue;
    for (const p of grp.particles ?? []) {
      if (p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id)) siblingIdsOnTargetPart.add(p.point_id);
    }
  }

  const trial = edit('07-surface-flow-trial', {
    operation_id: 'surface-flow-trial',
    base_revision: rev,
    mode: 'identity_trial',
    base_generation: gen,
    identity_id: confirmedId,
    target,
    edit: {
      kind: 'flow',
      surface: { delta: SURFACE_DELTA, radius: SURFACE_RADIUS, spacing: SURFACE_SPACING },
    },
  });
  assert(trial.data.entry?.state === 'draft' && trial.data.entry.eligible === true, `${c.id}: surface flow trial not eligible`);
  const candRev = trial.data.entry.candidate_revision;
  assert(isStr(candRev) && candRev !== rev, `${c.id}: surface flow did not produce a new revision`);

  const summary = trial.data.identity_summary;
  assert(
    isObj(summary) && summary.edit?.kind === 'flow' && summary.identity_id === confirmedId
      && summary.changed_cells === 0 && isUInt(summary.changed_particles)
      && summary.surface_scope === 'shared'
      && Array.isArray(summary.also_affected) && summary.also_affected.length === 0
      && isObj(summary.flow) && isObj(summary.flow.surface) && summary.flow.drawing === undefined,
    `${c.id}: surface flow identity_summary mismatch`,
  );
  const fs = summary.flow.surface;
  assert(isUInt(fs.followers) && isUInt(fs.added_points) && isUInt(fs.skipped_material_edges),
    `${c.id}: malformed identity_summary.flow.surface`);
  assert(summary.changed_particles === targetIds.size + fs.followers,
    `${c.id}: changed_particles (${summary.changed_particles}) != core (${targetIds.size}) + followers (${fs.followers})`);

  // Verify draft proof before acceptance.
  const draftResp = draftQuery('08-surface-flow-draft', 'surface-flow-trial', {
    op: 'identity_draft',
    base_revision: rev,
    candidate_revision: candRev,
    scope: { kind: 'bindings', table: targetTable },
  });
  const mig = verifyDraftProof(draftResp, c.id, rev, candRev, targetTable, 'surface flow');
  const inkPatch = mig.patches?.ink;
  assert(
    isObj(inkPatch) && inkPatch.removed === 0 && inkPatch.replaced === 0 && inkPatch.unconfirmed === 0
      && inkPatch.added === fs.added_points && Array.isArray(inkPatch.derivations)
      && inkPatch.derivations.length === fs.added_points,
    `${c.id}: surface flow draft proof ink patch mismatch`,
  );

  const inheritedChildren = [];
  const unboundChildren = [];
  const derivationsByChild = new Map();
  for (const d of inkPatch.derivations) {
    assert(isObj(d) && isStr(d.child) && Array.isArray(d.parents) && d.parents.length === 2
      && d.parents.every(isStr) && !derivationsByChild.has(d.child),
    `${c.id}: malformed surface derivation`);
    const [p0, p1] = d.parents;
    assert(!siblingIdsOnTargetPart.has(p0) && !siblingIdsOnTargetPart.has(p1),
      `${c.id}: refined edge used protected sibling endpoint (${p0}, ${p1})`);
    if (targetIds.has(p0) && targetIds.has(p1)) {
      assert(d.inheritance?.kind === 'inherited' && d.inheritance.group === target.group,
        `${c.id}: core-core child ${d.child} did not inherit ${target.group}`);
      inheritedChildren.push(d.child);
    } else {
      assert(d.inheritance?.kind === 'unbound', `${c.id}: non-core child ${d.child} must stay unbound`);
      unboundChildren.push(d.child);
    }
    derivationsByChild.set(d.child, d);
  }
  assert(inheritedChildren.length + unboundChildren.length === fs.added_points,
    `${c.id}: child inheritance count mismatch`);

  // Accept candidate and verify pins + migrated bindings.
  const acc = edit('09-surface-flow-accept', {
    operation_id: 'surface-flow-trial',
    base_revision: rev,
    mode: 'accept',
    candidate_revision: candRev,
  });
  assert(acc.data.entry?.state === 'accepted' && acc.data.active_revision === candRev
    && acc.data.active_generation === gen + 1, `${c.id}: surface flow accept pin mismatch`);
  rev = acc.data.active_revision;
  gen = acc.data.active_generation;

  const reopen = query('10-surface-reopen-catalog', { op: 'identity_catalog', target });
  assert(reopen.data.revision === rev && reopen.data.generation === gen && isStr(reopen.data.identity_id)
    && reopen.data.targets?.length === 1 && reopen.data.targets[0].cell_count === targetGroup.cells.length
    && reopen.data.targets[0].particle_count === targetGroup.particles.length + inheritedChildren.length,
  `${c.id}: surface flow reopen catalog mismatch`);

  const afterBindings = query('11-surface-reopen-bindings', { op: 'identity_bindings' }).data;
  assert(afterBindings.revision === rev && afterBindings.generation === gen
    && afterBindings.identity_id === reopen.data.identity_id
    && isObj(afterBindings.bindings?.tables) && Object.keys(afterBindings.bindings?.pending ?? {}).length === 0
    && Object.keys(afterBindings.bindings.tables).length === allParts.length,
  `${c.id}: surface flow migrated bindings pin mismatch`);
  assert(isDeepStrictEqual(afterBindings.bindings.tables[target.name], mig.next_table),
    `${c.id}: accepted target table disagrees with draft proof next_table`);
  verifyNonTargetTablesUnchanged(afterBindings, confirmedBindings, target.name, c.id, rev, 'surface flow');
  const afterTargetGroup = afterBindings.bindings.tables[target.name].links.groups.find((g) => g.id === target.group);
  assert(afterTargetGroup && isDeepStrictEqual(afterTargetGroup.cells, targetGroup.cells)
    && afterTargetGroup.particles.length === targetGroup.particles.length + inheritedChildren.length,
  `${c.id}: surface flow target group membership mismatch`);
  verifySiblingsUnchanged(query, '12-surface-sibling-after', siblings, afterBindings.bindings.tables, c.id);

  // Verify raw before/after surface_sources geometry.
  const afterSurf = query('13-surface-after', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  const targetBefore = beforeByPart.get(target.name);
  const coreBeforePositions = [...targetIds].map((id) => {
    const pos = targetBefore[id]?.pos;
    assert(isVec3(pos), `${c.id}: missing core before pos for ${id}`);
    return pos;
  });
  const deltaLen = Math.hypot(...SURFACE_DELTA);
  const deltaUnit = SURFACE_DELTA.map((v) => v / deltaLen);

  let coreMoved = 0, followersObserved = 0, observedAddedPoints = 0;
  let pinnedChecked = 0, otherPartChecked = 0, stationaryUnbound = 0, originalPointsTotal = 0;
  let maxCoreError = 0, maxPinnedError = 0, maxFollowerDist = 0, maxChildMidpointError = 0;
  for (const part of allParts) {
    const beforePts = beforeByPart.get(part);
    const afterPts = extractInkPoints(afterSurf.data, rev, part, c.id);
    const beforeIds = Object.keys(beforePts);
    originalPointsTotal += beforeIds.length;
    if (part !== target.name) {
      assert(Object.keys(afterPts).length === beforeIds.length, `${c.id}: non-target part ${part} point count changed`);
      for (const id of beforeIds) {
        const b = beforePts[id]?.pos, a = afterPts[id]?.pos;
        assert(isVec3(b) && isVec3(a), `${c.id}: missing pos for ${part}/${id}`);
        const err = Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]), Math.abs(a[2] - b[2]));
        if (err > maxPinnedError) maxPinnedError = err;
        assert(err === 0, `${c.id}: non-target point ${part}/${id} moved`);
        assert(isDeepStrictEqual(afterPts[id], beforePts[id]), `${c.id}: non-target point record ${part}/${id} changed`);
        otherPartChecked += 1;
      }
      continue;
    }

    const addedIds = Object.keys(afterPts).filter((id) => !(id in beforePts));
    observedAddedPoints = addedIds.length;
    assert(observedAddedPoints === fs.added_points, `${c.id}: raw added points (${observedAddedPoints}) != summary (${fs.added_points})`);
    for (const id of beforeIds) {
      const b = beforePts[id]?.pos, a = afterPts[id]?.pos;
      assert(isVec3(b) && isVec3(a), `${c.id}: missing pos for ${part}/${id}`);
      const dx = a[0] - b[0], dy = a[1] - b[1], dz = a[2] - b[2];
      if (targetIds.has(id)) {
        const exp = [b[0] + SURFACE_DELTA[0], b[1] + SURFACE_DELTA[1], b[2] + SURFACE_DELTA[2]];
        const err = Math.max(Math.abs(a[0] - exp[0]), Math.abs(a[1] - exp[1]), Math.abs(a[2] - exp[2]));
        if (err > maxCoreError) maxCoreError = err;
        assert(err <= POS_TOL, `${c.id}: core ${id} pos ${JSON.stringify(a)} != ${JSON.stringify(exp)} (err=${err})`);
        if (Math.hypot(dx, dy, dz) > 1e-6) coreMoved += 1;
      } else if (siblingIdsOnTargetPart.has(id)) {
        const err = Math.max(Math.abs(dx), Math.abs(dy), Math.abs(dz));
        if (err > maxPinnedError) maxPinnedError = err;
        assert(err === 0, `${c.id}: sibling confirmed point ${id} moved (${JSON.stringify(b)} -> ${JSON.stringify(a)})`);
        assert(isDeepStrictEqual(afterPts[id], beforePts[id]), `${c.id}: sibling confirmed point record ${part}/${id} changed`);
        pinnedChecked += 1;
      } else if (dx !== 0 || dy !== 0 || dz !== 0) {
        followersObserved += 1;
        const proj = dx * deltaUnit[0] + dy * deltaUnit[1] + dz * deltaUnit[2];
        const perp = Math.hypot(dx - proj * deltaUnit[0], dy - proj * deltaUnit[1], dz - proj * deltaUnit[2]);
        assert(perp <= POS_TOL && proj > 0 && proj <= deltaLen + POS_TOL,
          `${c.id}: follower ${id} displacement [${dx},${dy},${dz}] violates axis/magnitude bounds`);
        const dist = minDistToCore(b, coreBeforePositions);
        if (dist > maxFollowerDist) maxFollowerDist = dist;
        assert(dist < SURFACE_RADIUS + POS_TOL,
          `${c.id}: follower ${id} distance ${dist} exceeds radius ${SURFACE_RADIUS}`);
      } else {
        assert(isDeepStrictEqual(afterPts[id], beforePts[id]), `${c.id}: stationary unbound point record ${part}/${id} changed`);
        stationaryUnbound += 1;
      }
    }

    for (const id of addedIds) {
      const d = derivationsByChild.get(id);
      assert(d, `${c.id}: added point ${id} missing from draft proof derivations`);
      const a = afterPts[id]?.pos;
      const p0 = afterPts[d.parents[0]]?.pos;
      const p1 = afterPts[d.parents[1]]?.pos;
      assert(isVec3(a) && isVec3(p0) && isVec3(p1), `${c.id}: missing child/parent pos for ${id}`);
      const mid = [(p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2, (p0[2] + p1[2]) / 2];
      const err = Math.max(Math.abs(a[0] - mid[0]), Math.abs(a[1] - mid[1]), Math.abs(a[2] - mid[2]));
      if (err > maxChildMidpointError) maxChildMidpointError = err;
      assert(err <= POS_TOL, `${c.id}: child ${id} pos ${JSON.stringify(a)} != deformed midpoint ${JSON.stringify(mid)} (err=${err})`);
    }
  }
  assert(coreMoved === targetIds.size, `${c.id}: moved core count ${coreMoved} != ${targetIds.size}`);
  assert(followersObserved === fs.followers, `${c.id}: observed followers ${followersObserved} != summary ${fs.followers}`);
  assert(pinnedChecked === siblingIdsOnTargetPart.size,
    `${c.id}: pinned sibling count ${pinnedChecked} != ${siblingIdsOnTargetPart.size}`);
  const accountedOriginalPoints = coreMoved + followersObserved + pinnedChecked + otherPartChecked + stationaryUnbound;
  assert(accountedOriginalPoints === originalPointsTotal,
    `${c.id}: accounted original points (${accountedOriginalPoints}) != total (${originalPointsTotal})`);

  // Restore to pre-flow confirmed snapshot.
  const restored = restoreToConfirmed(
    ctx,
    rev,
    gen,
    {
      restore: '14-surface-flow-restore',
      catalog: '15-surface-restored-catalog',
      bindings: '16-surface-restored-bindings',
      sources: '17-surface-restored-sources',
    },
    'restore-after-surface-flow',
    'surface flow',
    true,
  );
  rev = restored.rev;
  gen = restored.gen;

  return {
    rev,
    gen,
    elapsedMs: Number((trial.elapsedMs + acc.elapsedMs).toFixed(3)),
    draftMs: draftResp.elapsedMs,
    restoreMs: restored.elapsedMs,
    result: {
      status: 'accepted',
      part: target.name,
      group: target.group,
      delta: SURFACE_DELTA,
      radius: SURFACE_RADIUS,
      spacing: SURFACE_SPACING,
      after_revision: candRev,
      core_moved: coreMoved,
      expected_core: targetIds.size,
      followers: fs.followers,
      observed_followers: followersObserved,
      changed_particles: summary.changed_particles,
      added_points: fs.added_points,
      observed_added_points: observedAddedPoints,
      inherited_children: inheritedChildren.length,
      unbound_children: unboundChildren.length,
      skipped_material_edges: fs.skipped_material_edges,
      pinned_checked: pinnedChecked,
      other_part_checked: otherPartChecked,
      stationary_unbound: stationaryUnbound,
      siblings_checked: siblings.length,
      siblings_unchanged: true,
      max_core_error: Number(maxCoreError.toExponential(3)),
      max_pinned_error: maxPinnedError,
      max_follower_dist: Number(maxFollowerDist.toFixed(6)),
      max_child_midpoint_error: Number(maxChildMidpointError.toExponential(3)),
      draft_proof: { verified: true, transition_id: mig.transition_id },
      restore: {
        restored: true,
        target_generation: confirmedGen,
        active_generation: gen,
        revision: rev,
        identity_id: restored.identityId,
      },
    },
  };
}

function runDrawingFlow(ctx) {
  const { c, edit, tryEdit, query, draftQuery, target, targetTable, targetGroup, allParts, beforeByPart, confirmedBindings, siblings } = ctx;
  const { confirmedGen, confirmedId } = ctx;
  let { rev, gen } = ctx;

  const trial = tryEdit('18-drawing-flow-trial', {
    operation_id: 'drawing-flow-trial',
    base_revision: rev,
    mode: 'identity_trial',
    base_generation: gen,
    identity_id: confirmedId,
    target,
    edit: {
      kind: 'flow',
      drawing: { delta: DRAWING_DELTA, radius: DRAWING_RADIUS },
    },
  });

  if (!trial.ok) {
    const category = classifyDrawingRejection(trial.message);
    assert(category !== null, `${c.id}: unexpected drawing flow rejection: ${trial.message}`);
    const rejCat = query('19-drawing-rejected-catalog', { op: 'identity_catalog' }).data;
    assert(rejCat.revision === rev && rejCat.generation === gen && rejCat.identity_id === confirmedId,
      `${c.id}: rejected drawing flow altered catalog`);
    const rejBindings = query('20-drawing-rejected-bindings', { op: 'identity_bindings' }).data;
    assert(rejBindings.revision === rev && rejBindings.generation === gen
      && isDeepStrictEqual(rejBindings.bindings, confirmedBindings.bindings),
    `${c.id}: rejected drawing flow altered bindings`);
    const rejHist = query('21-drawing-rejected-history', { op: 'history' }).data;
    assert(rejHist.active_revision === rev && rejHist.generation === gen
      && !('drawing-flow-trial' in (rejHist.operations ?? {})),
    `${c.id}: rejected drawing flow recorded an operation`);
    return {
      rev,
      gen,
      elapsedMs: trial.elapsedMs,
      draftMs: null,
      restoreMs: null,
      result: {
        status: 'rejected',
        rejection_category: category,
        rejection_message: trial.message,
        state_unchanged: true,
        part: target.name,
        group: target.group,
        delta: DRAWING_DELTA,
        radius: DRAWING_RADIUS,
      },
    };
  }

  assert(trial.data.entry?.state === 'draft' && trial.data.entry.eligible === true, `${c.id}: drawing flow trial not eligible`);
  const candRev = trial.data.entry.candidate_revision;
  assert(isStr(candRev) && candRev !== rev, `${c.id}: drawing flow did not produce a new revision`);

  const summary = trial.data.identity_summary;
  assert(
    isObj(summary) && summary.edit?.kind === 'flow' && summary.identity_id === confirmedId
      && isUInt(summary.changed_cells) && summary.changed_cells > 0
      && summary.changed_particles === 0 && summary.surface_scope === 'unchanged'
      && Array.isArray(summary.also_affected) && summary.also_affected.length === 0
      && isObj(summary.flow) && isObj(summary.flow.drawing) && summary.flow.surface === undefined,
    `${c.id}: drawing flow identity_summary mismatch`,
  );
  const fd = summary.flow.drawing;
  assert(isUInt(fd.followers) && isUInt(fd.resampled_cells) && isUInt(fd.target_cells_after)
    && fd.target_cells_after >= targetGroup.cells.length,
  `${c.id}: malformed identity_summary.flow.drawing`);

  const draftResp = draftQuery('19-drawing-flow-draft', 'drawing-flow-trial', {
    op: 'identity_draft',
    base_revision: rev,
    candidate_revision: candRev,
    scope: { kind: 'bindings', table: targetTable },
  });
  const mig = verifyDraftProof(draftResp, c.id, rev, candRev, targetTable, 'drawing flow');
  assert(
    mig.patches?.ink?.added === 0 && mig.patches?.ink?.removed === 0
      && mig.patches?.ink?.replaced === 0 && mig.patches?.ink?.unconfirmed === 0
      && Array.isArray(mig.patches?.ink?.derivations) && mig.patches.ink.derivations.length === 0,
    `${c.id}: drawing flow draft proof ink patch mismatch`,
  );

  const acc = edit('20-drawing-flow-accept', {
    operation_id: 'drawing-flow-trial',
    base_revision: rev,
    mode: 'accept',
    candidate_revision: candRev,
  });
  assert(acc.data.entry?.state === 'accepted' && acc.data.active_revision === candRev
    && acc.data.active_generation === gen + 1, `${c.id}: drawing flow accept pin mismatch`);
  rev = acc.data.active_revision;
  gen = acc.data.active_generation;

  const reopen = query('21-drawing-reopen-catalog', { op: 'identity_catalog', target });
  assert(reopen.data.revision === rev && reopen.data.generation === gen && isStr(reopen.data.identity_id)
    && reopen.data.targets?.length === 1 && reopen.data.targets[0].cell_count === fd.target_cells_after
    && reopen.data.targets[0].particle_count === targetGroup.particles.length,
  `${c.id}: drawing flow reopen catalog mismatch`);

  const afterBindings = query('22-drawing-reopen-bindings', { op: 'identity_bindings' }).data;
  assert(afterBindings.revision === rev && afterBindings.generation === gen
    && afterBindings.identity_id === reopen.data.identity_id
    && isObj(afterBindings.bindings?.tables) && Object.keys(afterBindings.bindings?.pending ?? {}).length === 0
    && Object.keys(afterBindings.bindings.tables).length === allParts.length,
  `${c.id}: drawing flow migrated bindings pin mismatch`);
  assert(isDeepStrictEqual(afterBindings.bindings.tables[target.name], mig.next_table),
    `${c.id}: drawing accepted table disagrees with draft proof next_table`);

  // Verify confirmed target cell remap and sibling membership/evidence unchanged.
  const afterTargetGroup = afterBindings.bindings.tables[target.name].links.groups.find((g) => g.id === target.group);
  assert(afterTargetGroup && afterTargetGroup.cells.length === fd.target_cells_after
    && isDeepStrictEqual(afterTargetGroup.particles, targetGroup.particles),
  `${c.id}: drawing flow target group mismatch`);
  const afterCellSet = new Set(afterTargetGroup.cells.map(cellKey));
  assert(afterCellSet.size === afterTargetGroup.cells.length, `${c.id}: duplicate cells in remapped target group`);
  for (const [cx, cy] of targetGroup.cells) {
    assert(afterCellSet.has(cellKey([cx + DRAWING_DELTA[0], cy + DRAWING_DELTA[1]])),
      `${c.id}: missing remapped target cell [${cx + DRAWING_DELTA[0]},${cy + DRAWING_DELTA[1]}]`);
  }
  for (const grp of targetTable.links.groups) {
    if (grp.id === target.group) continue;
    const afterGrp = afterBindings.bindings.tables[target.name].links.groups.find((g) => g.id === grp.id);
    assert(afterGrp && isDeepStrictEqual(afterGrp, grp), `${c.id}: sibling group ${grp.id} membership changed in drawing flow`);
  }
  verifyNonTargetTablesUnchanged(afterBindings, confirmedBindings, target.name, c.id, rev, 'drawing flow');
  verifySiblingsUnchanged(query, '23-drawing-sibling-after', siblings, afterBindings.bindings.tables, c.id);
  const afterSurf = query('24-drawing-surface-unchanged', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  verifySurfaceUnchanged(afterSurf.data, rev, allParts, beforeByPart, c.id, 'drawing_flow');

  const restored = restoreToConfirmed(
    ctx,
    rev,
    gen,
    {
      restore: '25-drawing-flow-restore',
      catalog: '26-drawing-restored-catalog',
      bindings: '27-drawing-restored-bindings',
    },
    'restore-after-drawing-flow',
    'drawing flow',
    false,
  );
  rev = restored.rev;
  gen = restored.gen;

  return {
    rev,
    gen,
    elapsedMs: Number((trial.elapsedMs + acc.elapsedMs).toFixed(3)),
    draftMs: draftResp.elapsedMs,
    restoreMs: restored.elapsedMs,
    result: {
      status: 'accepted',
      part: target.name,
      group: target.group,
      delta: DRAWING_DELTA,
      radius: DRAWING_RADIUS,
      after_revision: candRev,
      changed_cells: summary.changed_cells,
      followers: fd.followers,
      resampled_cells: fd.resampled_cells,
      target_cells_before: targetGroup.cells.length,
      target_cells_after: fd.target_cells_after,
      siblings_checked: siblings.length,
      siblings_unchanged: true,
      draft_proof: { verified: true, transition_id: mig.transition_id },
      restore: {
        restored: true,
        target_generation: confirmedGen,
        active_generation: gen,
        revision: rev,
        identity_id: restored.identityId,
      },
    },
  };
}

function runCase(voxletBin, c, sourcePaths, runDir) {
  const caseDir = path.join(runDir, c.id);
  const projectDir = path.join(caseDir, 'project');
  const reqDir = path.join(caseDir, 'requests');
  mkdirSync(reqDir, { recursive: true });
  const edit = (n, b) => runEntity(voxletBin, 'edit', projectDir, reqDir, n, b);
  const tryEdit = (n, b) => tryEntityEdit(voxletBin, projectDir, reqDir, n, b);
  const query = (n, b) => runEntity(voxletBin, 'query', projectDir, reqDir, n, b);
  const draftQuery = (n, id, b) => runEntityDraft(voxletBin, projectDir, reqDir, n, id, b);

  const regions = c.labels.map((l) => (l.rect === undefined ? { part: l.part, group: l.group } : { part: l.part, group: l.group, rect: l.rect }));
  const input = c.max_edge == null ? { kind: 'layers', layers: sourcePaths } : { kind: 'layers', layers: sourcePaths, max_edge: c.max_edge };
  const importReq = {
    mode: 'identity_import', entity_id: c.id, license: c.license ?? '', input, regions,
    ...(c.paint != null ? { policy: { visual_review: false } } : {}),
  };
  const imp = edit('01-import', importReq);
  const report = imp.data.identity_import;
  assert(isStr(imp.data.revision) && report?.basis === 'sampled_ink' && report.confirmed === false, `${c.id}: invalid identity_import response`);
  const baseRev = imp.data.revision;
  const importScore = scoreImport(report, c.labels);
  const baseCat = query('02-baseline-catalog', { op: 'identity_catalog' }).data;
  assert(baseCat.revision === baseRev && baseCat.generation === 1 && baseCat.identity_id === null
    && Array.isArray(baseCat.targets) && baseCat.targets.length === 0 && Object.keys(baseCat.pending ?? {}).length === 0,
  `${c.id}: baseline catalog not empty`);

  const timing = { import: imp.elapsedMs, confirm: null, surface_flow: null, surface_restore: null, drawing_flow: null, drawing_restore: null };
  if (c.paint == null) {
    return {
      id: c.id,
      case_dir: caseDir,
      negative_import: true,
      skipped: true,
      skip_reason: 'no_paint_label',
      revision: baseRev,
      canvas: imp.data.canvas,
      source_size: report.source_size,
      baseline_empty_catalog: true,
      import_score: importScore,
      timing_ms: timing,
      storage_bytes_delta: null,
      surface_flow: null,
      drawing_flow: null,
    };
  }

  assert(
    importScore.exact,
    `${c.id}: positive paint case import mismatch (wrong=${importScore.wrong}, missed=${importScore.missed}, unconfirmed=${importScore.unconfirmed}, unknown=${importScore.unknown}, correct=${importScore.correct})`,
  );
  const hist = query('02b-capabilities', { op: 'history' }).data;
  assert(Array.isArray(hist.capabilities?.identity_trial) && hist.capabilities.identity_trial.includes('flow'),
    `${c.id}: voxlet binary does not advertise flow capability`);

  const tables = report.tables ?? [];
  assert(tables.length > 0, `${c.id}: exact import produced no tables`);
  const bytesBefore = dirBytes(projectDir);
  let rev = baseRev, gen = baseCat.generation, confirmMs = 0;
  for (let i = 0; i < tables.length; i += 1) {
    const table = tables[i];
    assert(table.entity_id === c.id && table.revision === rev, `${c.id}: table pin mismatch`);
    const saved = edit(`03-confirm-${i}`, {
      operation_id: `confirm-${i}-${table.part}`, base_revision: rev, mode: 'save_identity',
      base_generation: gen, name: table.part, table,
    });
    assert(saved.data.active_revision === rev && saved.data.active_generation === gen + 1, `${c.id}: confirm pin mismatch`);
    gen = saved.data.active_generation;
    confirmMs += saved.elapsedMs;
  }
  timing.confirm = Number(confirmMs.toFixed(3));
  const storageDelta = dirBytes(projectDir) - bytesBefore;
  const confirmedGen = gen;

  const confirmedCat = query('04-confirmed-catalog', { op: 'identity_catalog' }).data;
  assert(confirmedCat.revision === rev && confirmedCat.generation === confirmedGen && isStr(confirmedCat.identity_id),
    `${c.id}: confirmed catalog pin mismatch`);
  const confirmedId = confirmedCat.identity_id;

  const confirmedBindings = query('04b-confirmed-bindings', { op: 'identity_bindings' }).data;
  assert(confirmedBindings.revision === rev && confirmedBindings.generation === confirmedGen
    && confirmedBindings.identity_id === confirmedId
    && Object.keys(confirmedBindings.bindings?.pending ?? {}).length === 0,
  `${c.id}: confirmed bindings pin mismatch`);

  const target = { name: c.paint.part, group: c.paint.group };
  const targetTable = confirmedBindings.bindings.tables[target.name];
  assert(isObj(targetTable) && targetTable.links?.kind === 'groups' && Array.isArray(targetTable.links.groups),
    `${c.id}: missing confirmed target table ${target.name}`);
  const targetGroup = targetTable.links.groups.find((g) => g.id === target.group);
  assert(targetGroup && targetGroup.cells.length > 0 && targetGroup.particles.length > 0,
    `${c.id}: missing confirmed target group ${target.name}/${target.group}`);

  const allParts = tables.map((t) => t.part);
  const beforeSurf = query('05-surface-before', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  const beforeByPart = new Map(allParts.map((part) => [part, extractInkPoints(beforeSurf.data, rev, part, c.id)]));

  const siblings = [];
  for (const [partName, table] of Object.entries(confirmedBindings.bindings.tables)) {
    for (const grp of table.links?.groups ?? []) {
      if (partName === target.name && grp.id === target.group) continue;
      const id = query(`06-sibling-before-${siblings.length}`, { op: 'identity', table, from: { kind: 'group', id: grp.id } }).data.evidence?.identity;
      assert(id && Array.isArray(id.rgba) && Array.isArray(id.materials), `${c.id}: missing sibling before evidence`);
      siblings.push({ part: partName, group: grp.id, before: JSON.stringify([id.rgba, id.materials]) });
    }
  }

  const shared = {
    c, edit, tryEdit, query, draftQuery, target, targetTable, targetGroup,
    allParts, beforeByPart, confirmedBindings, siblings, baseRev, confirmedGen, confirmedId,
  };
  const surfRun = runSurfaceFlow({ ...shared, rev, gen });
  timing.surface_flow = surfRun.elapsedMs;
  timing.surface_restore = surfRun.restoreMs;

  const drawRun = runDrawingFlow({ ...shared, rev: surfRun.rev, gen: surfRun.gen });
  timing.drawing_flow = drawRun.elapsedMs;
  timing.drawing_restore = drawRun.restoreMs;

  return {
    id: c.id,
    case_dir: caseDir,
    negative_import: false,
    skipped: false,
    skip_reason: null,
    revision: baseRev,
    canvas: imp.data.canvas,
    source_size: report.source_size,
    baseline_empty_catalog: true,
    import_score: importScore,
    timing_ms: timing,
    storage_bytes_delta: storageDelta,
    surface_flow: surfRun.result,
    drawing_flow: drawRun.result,
  };
}

try {
  const { voxletBin, manifestPath, validated, runDir, summaryPath } = prepareRun(
    process.argv.slice(2),
    'usage: node evaluate-flow.mjs <voxlet> <manifest.json> <existing-.context-folder>',
    'flow-eval-',
  );
  const cases = validated.map(({ c, sourcePaths }) => runCase(voxletBin, c, sourcePaths, runDir));

  const positiveCases = cases.filter((r) => !r.skipped);
  const skippedCases = cases.filter((r) => r.skipped);
  const skipReasons = {};
  for (const r of skippedCases) {
    skipReasons[r.skip_reason] = (skipReasons[r.skip_reason] ?? 0) + 1;
  }
  const surfaceAttempted = positiveCases.filter((r) => r.surface_flow !== null);
  const surfaceOk = surfaceAttempted.filter((r) => r.surface_flow.status === 'accepted');
  const drawingAttempted = positiveCases.filter((r) => r.drawing_flow !== null);
  const drawingOk = drawingAttempted.filter((r) => r.drawing_flow.status === 'accepted');
  const drawingRejected = drawingAttempted.filter((r) => r.drawing_flow.status === 'rejected');
  const drawingBlocked = drawingRejected.filter((r) => r.drawing_flow.rejection_category === 'blocked_boundary');
  const drawingNoOp = drawingRejected.filter((r) => r.drawing_flow.rejection_category === 'no_op');
  const drawingRejectionReasons = {};
  for (const r of drawingRejected) {
    const cat = r.drawing_flow.rejection_category;
    drawingRejectionReasons[cat] = (drawingRejectionReasons[cat] ?? 0) + 1;
  }
  const surfaceSiblingsChecked = surfaceOk.reduce((n, r) => n + r.surface_flow.siblings_checked, 0);
  const drawingSiblingsChecked = drawingOk.reduce((n, r) => n + r.drawing_flow.siblings_checked, 0);

  const summary = {
    cases: cases.length,
    attempted: positiveCases.length,
    skipped: skippedCases.length,
    skip_reasons: skipReasons,
    positive_cases: positiveCases.length,
    negative_imports: skippedCases.length,
    both_attempted: positiveCases.filter((r) => r.surface_flow !== null && r.drawing_flow !== null).length,
    both_succeeded: positiveCases.filter((r) => r.surface_flow?.status === 'accepted' && r.drawing_flow?.status === 'accepted').length,
    total_attempts: surfaceAttempted.length + drawingAttempted.length,
    total_succeeded: surfaceOk.length + drawingOk.length,
    total_blocked: drawingBlocked.length,
    total_no_op: drawingNoOp.length,
    total_siblings_checked: surfaceSiblingsChecked + drawingSiblingsChecked,
    exact_imports: cases.filter((r) => r.import_score.exact).length,
    wrong_import_samples: cases.reduce((n, r) => n + r.import_score.wrong, 0),
    missed_import_samples: cases.reduce((n, r) => n + r.import_score.missed, 0),
    unconfirmed_import_groups: cases.reduce((n, r) => n + r.import_score.unconfirmed, 0),
    unknown_import_groups: cases.reduce((n, r) => n + r.import_score.unknown, 0),
    surface_flow: {
      attempted: surfaceAttempted.length,
      succeeded: surfaceOk.length,
      evaluated: surfaceOk.length,
      blocked: 0,
      no_op: 0,
      skipped: skippedCases.length,
      restored: surfaceOk.filter((r) => r.surface_flow.restore?.restored === true).length,
      draft_proofs_verified: surfaceOk.filter((r) => r.surface_flow.draft_proof?.verified === true).length,
      total_core_moved: surfaceOk.reduce((n, r) => n + r.surface_flow.core_moved, 0),
      total_followers: surfaceOk.reduce((n, r) => n + r.surface_flow.followers, 0),
      total_observed_followers: surfaceOk.reduce((n, r) => n + r.surface_flow.observed_followers, 0),
      total_added_points: surfaceOk.reduce((n, r) => n + r.surface_flow.added_points, 0),
      total_observed_added_points: surfaceOk.reduce((n, r) => n + r.surface_flow.observed_added_points, 0),
      total_inherited_children: surfaceOk.reduce((n, r) => n + r.surface_flow.inherited_children, 0),
      total_unbound_children: surfaceOk.reduce((n, r) => n + r.surface_flow.unbound_children, 0),
      total_skipped_material_edges: surfaceOk.reduce((n, r) => n + r.surface_flow.skipped_material_edges, 0),
      total_pinned_checked: surfaceOk.reduce((n, r) => n + r.surface_flow.pinned_checked, 0),
      total_other_part_checked: surfaceOk.reduce((n, r) => n + r.surface_flow.other_part_checked, 0),
      total_stationary_unbound: surfaceOk.reduce((n, r) => n + r.surface_flow.stationary_unbound, 0),
      total_siblings_checked: surfaceSiblingsChecked,
      siblings_unchanged_cases: surfaceOk.filter((r) => r.surface_flow.siblings_unchanged === true).length,
      max_core_error: surfaceOk.length > 0 ? Math.max(...surfaceOk.map((r) => r.surface_flow.max_core_error)) : null,
      max_pinned_error: surfaceOk.length > 0 ? Math.max(...surfaceOk.map((r) => r.surface_flow.max_pinned_error)) : null,
    },
    drawing_flow: {
      attempted: drawingAttempted.length,
      succeeded: drawingOk.length,
      accepted: drawingOk.length,
      blocked: drawingBlocked.length,
      no_op: drawingNoOp.length,
      rejected: drawingRejected.length,
      skipped: skippedCases.length,
      rejection_reasons: drawingRejectionReasons,
      restored: drawingOk.filter((r) => r.drawing_flow.restore?.restored === true).length,
      draft_proofs_verified: drawingOk.filter((r) => r.drawing_flow.draft_proof?.verified === true).length,
      total_changed_cells: drawingOk.reduce((n, r) => n + r.drawing_flow.changed_cells, 0),
      total_followers: drawingOk.reduce((n, r) => n + r.drawing_flow.followers, 0),
      total_resampled_cells: drawingOk.reduce((n, r) => n + r.drawing_flow.resampled_cells, 0),
      total_target_cells_after: drawingOk.reduce((n, r) => n + r.drawing_flow.target_cells_after, 0),
      total_siblings_checked: drawingSiblingsChecked,
      siblings_unchanged_cases: drawingOk.filter((r) => r.drawing_flow.siblings_unchanged === true).length,
    },
  };

  const payload = `${JSON.stringify({ run_dir: runDir, summary_path: summaryPath, manifest: manifestPath, cases, summary }, null, 2)}\n`;
  writeFileSync(summaryPath, payload);
  process.stdout.write(payload);
  if (
    summary.wrong_import_samples > 0
    || summary.missed_import_samples > 0
    || summary.surface_flow.succeeded !== summary.surface_flow.attempted
    || summary.surface_flow.restored !== summary.surface_flow.succeeded
    || summary.surface_flow.draft_proofs_verified !== summary.surface_flow.succeeded
    || summary.drawing_flow.succeeded + summary.drawing_flow.blocked + summary.drawing_flow.no_op !== summary.drawing_flow.attempted
    || summary.drawing_flow.restored !== summary.drawing_flow.succeeded
    || summary.drawing_flow.draft_proofs_verified !== summary.drawing_flow.succeeded
  ) {
    process.exitCode = 1;
  }
} catch (err) {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
  process.exit(1);
}
