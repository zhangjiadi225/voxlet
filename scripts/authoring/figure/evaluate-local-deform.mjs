#!/usr/bin/env node
// Real-asset identity_partition, surface-only identity_trial deform, and restore_history evaluation CLI.
// Usage: node scripts/authoring/figure/evaluate-local-deform.mjs <voxlet-bin> <manifest.json> <existing-.context-dir>
// Manifest matches evaluate-identity.mjs: `{ cases: [{ id, license?, sources: [{ path, sha256 }], max_edge?,
// labels: [{ part, group, rect?, expected }], paint?, manual_relabels?, views? }] }`.
// Verifies actual raw patch-local 3D point positions via `surface_sources` (no projected guesses).
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { scoreImport } from './identity-evidence.mjs';
import { assert, dirBytes, isObj, isStr, isUInt, prepareRun, runEntity } from './identity-experiment.mjs';

const DEFORM_DELTA = [0, -0.5, 0];
const DEFORM_SHEAR_X = 0.25;
const POS_TOL = 1e-4;

const isVec3 = (v) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);

function extractInkPoints(surfResp, expectedRev, part, caseId) {
  assert(isObj(surfResp) && surfResp.revision === expectedRev, `${caseId}: surface_sources revision mismatch`);
  const patch = surfResp.evidence?.nodes?.[part]?.source?.patches?.ink;
  assert(patch?.shape?.kind === 'points' && isObj(patch.shape.points), `${caseId}: missing raw ink points for ${part}`);
  return patch.shape.points;
}

function planPartition(report, tables, targetPart, paintGroup, caseId) {
  const targetTable = tables.find((t) => t.part === targetPart);
  assert(targetTable && targetTable.links?.kind === 'groups' && Array.isArray(targetTable.links.groups), `${caseId}: missing target table ${targetPart}`);
  const origGroups = targetTable.links.groups;
  if (origGroups.length >= 2) {
    const parentId = `${targetPart}__union`;
    const parentGroup = {
      id: parentId,
      cells: origGroups.flatMap((g) => g.cells),
      particles: origGroups.flatMap((g) => g.particles),
    };
    const saveTables = tables.map((t) => (t.part === targetPart
      ? { ...t, links: { kind: 'groups', groups: [parentGroup] } }
      : t));
    assert(origGroups.some((g) => g.id === paintGroup), `${caseId}: paint group ${paintGroup} missing from ${targetPart}`);
    return {
      mode: 'union_to_original',
      targetTable,
      saveTables,
      partitionTarget: { name: targetPart, group: parentId },
      partitionGroups: origGroups,
      deformGroupId: paintGroup,
    };
  }
  const sole = origGroups[0];
  assert(sole && Array.isArray(sole.cells) && Array.isArray(sole.particles), `${caseId}: malformed single group on ${targetPart}`);
  if (sole.cells.length < 2) return null;
  const layer = report.layers.find((l) => l.part === targetPart);
  assert(layer && Array.isArray(layer.origin) && layer.origin.length === 2, `${caseId}: missing layer origin for ${targetPart}`);
  const [ox, oy] = layer.origin;
  const byPointId = new Map();
  for (const p of sole.particles) {
    assert(isObj(p) && p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id), `${caseId}: non-ink particle in ${targetPart}/${sole.id}`);
    byPointId.set(p.point_id, p);
  }
  const matchParticle = ([cx, cy]) => {
    const pid = `p${cx + ox}_${cy + oy}`;
    const p = byPointId.get(pid);
    assert(p, `${caseId}: missing proven ink particle ${pid} for cell [${cx},${cy}]`);
    return p;
  };
  const firstCells = [sole.cells[0]];
  const restCells = sole.cells.slice(1);
  const firstGroup = { id: `${sole.id}_first`, cells: firstCells, particles: firstCells.map(matchParticle) };
  const restGroup = { id: `${sole.id}_rest`, cells: restCells, particles: restCells.map(matchParticle) };
  assert(firstGroup.particles.length + restGroup.particles.length === sole.particles.length, `${caseId}: split particle count mismatch`);
  return {
    mode: 'split_first_vs_remaining',
    targetTable,
    saveTables: tables,
    partitionTarget: { name: targetPart, group: sole.id },
    partitionGroups: [firstGroup, restGroup],
    deformGroupId: restGroup.id,
  };
}

function runCase(voxletBin, c, sourcePaths, runDir) {
  const caseDir = path.join(runDir, c.id);
  const projectDir = path.join(caseDir, 'project');
  const reqDir = path.join(caseDir, 'requests');
  mkdirSync(reqDir, { recursive: true });
  const edit = (n, b) => runEntity(voxletBin, 'edit', projectDir, reqDir, n, b);
  const query = (n, b) => runEntity(voxletBin, 'query', projectDir, reqDir, n, b);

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
    && Array.isArray(baseCat.targets) && baseCat.targets.length === 0 && Object.keys(baseCat.pending ?? {}).length === 0, `${c.id}: baseline catalog not empty`);

  const timing = { import: imp.elapsedMs, confirm: null, partition: null, deform: null, reopen: null, probe: null, restore: null };
  let skipReason = null;
  if (c.paint == null) {
    skipReason = 'no_paint_label';
  } else {
    assert(
      importScore.exact,
      `${c.id}: positive paint case import mismatch (wrong=${importScore.wrong}, missed=${importScore.missed}, unconfirmed=${importScore.unconfirmed}, unknown=${importScore.unknown}, correct=${importScore.correct})`,
    );
  }

  const tables = report.tables ?? [];
  const plan = skipReason === null ? planPartition(report, tables, c.paint.part, c.paint.group, c.id) : null;
  if (skipReason === null && plan === null) skipReason = 'insufficient_cells';

  let storageDelta = null, partitionResult = null, deformResult = null, restoreResult = null;
  if (skipReason === null) {
    assert(tables.length > 0, `${c.id}: exact import produced no tables`);
    const bytesBefore = dirBytes(projectDir);
    let rev = baseRev, gen = baseCat.generation, confirmMs = 0;
    for (let i = 0; i < plan.saveTables.length; i += 1) {
      const table = plan.saveTables[i];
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
    storageDelta = dirBytes(projectDir) - bytesBefore;

    const preCat = query('04-pre-partition-catalog', { op: 'identity_catalog', target: plan.partitionTarget }).data;
    assert(preCat.revision === rev && preCat.generation === gen && isStr(preCat.identity_id), `${c.id}: pre-partition catalog pin mismatch`);
    assert(isObj(preCat.partition) && Array.isArray(preCat.partition.cell_bounds) && preCat.partition.cell_bounds.length === 4
      && preCat.partition.cell_bounds.every(isUInt) && preCat.partition.cell_bounds[2] > 0 && preCat.partition.cell_bounds[3] > 0
      && Array.isArray(preCat.partition.drawing_aliases) && Array.isArray(preCat.partition.surface_aliases),
    `${c.id}: focused identity_catalog missing partition metadata`);
    const prePartitionId = preCat.identity_id;

    const partOp = edit('05-partition', {
      operation_id: `partition-${plan.targetTable.part}`, base_revision: rev, mode: 'identity_partition',
      base_generation: gen, identity_id: prePartitionId, target: plan.partitionTarget, groups: plan.partitionGroups,
    });
    assert(partOp.data.entry?.state === 'accepted' && partOp.data.active_revision === rev && partOp.data.active_generation === gen + 1,
      `${c.id}: identity_partition pin mismatch`);
    timing.partition = partOp.elapsedMs;
    gen = partOp.data.active_generation;
    const partitionedGen = gen;

    const postCat = query('06-post-partition-catalog', { op: 'identity_catalog' }).data;
    assert(postCat.revision === rev && postCat.generation === partitionedGen && isStr(postCat.identity_id)
      && postCat.identity_id !== prePartitionId, `${c.id}: post-partition catalog mismatch`);
    const partitionedId = postCat.identity_id;

    const postBindings = query('07-post-partition-bindings', { op: 'identity_bindings' }).data;
    assert(postBindings.revision === rev && postBindings.generation === partitionedGen && postBindings.identity_id === partitionedId
      && Object.keys(postBindings.bindings?.pending ?? {}).length === 0, `${c.id}: post-partition bindings mismatch`);
    assert(isDeepStrictEqual(postBindings.bindings.tables[plan.targetTable.part]?.links, { kind: 'groups', groups: plan.partitionGroups }),
      `${c.id}: partitioned groups mismatch`);

    const allParts = tables.map((t) => t.part);
    const beforeSurf = query('08-surface-before', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
    const beforeByPart = new Map(allParts.map((part) => [part, extractInkPoints(beforeSurf.data, rev, part, c.id)]));

    const deformGroup = plan.partitionGroups.find((g) => g.id === plan.deformGroupId);
    assert(deformGroup && deformGroup.particles.length > 0, `${c.id}: missing deform child group`);
    const deformIds = new Set(deformGroup.particles.map((p) => {
      assert(p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id), `${c.id}: non-ink deform particle`);
      return p.point_id;
    }));
    const targetBefore = beforeByPart.get(plan.targetTable.part);
    let zMin = Infinity, zMax = -Infinity;
    for (const id of deformIds) {
      const pt = targetBefore[id];
      assert(pt && isVec3(pt.pos), `${c.id}: missing before position for ${id}`);
      if (pt.pos[2] < zMin) zMin = pt.pos[2];
      if (pt.pos[2] > zMax) zMax = pt.pos[2];
    }
    const zSpan = zMax - zMin;
    const rows = new Set(deformGroup.cells.map(([, y]) => y)).size;
    const shearX = (rows > 1 && zSpan > 0) ? DEFORM_SHEAR_X : 0;
    const surfaceEdit = shearX !== 0 ? { delta: DEFORM_DELTA, shear_x: shearX } : { delta: DEFORM_DELTA };

    const siblings = [];
    for (const [partName, table] of Object.entries(postBindings.bindings.tables)) {
      for (const grp of table.links?.groups ?? []) {
        if (partName === plan.targetTable.part && grp.id === plan.deformGroupId) continue;
        const id = query(`09-sibling-before-${siblings.length}`, { op: 'identity', table, from: { kind: 'group', id: grp.id } }).data.evidence?.identity;
        assert(id && Array.isArray(id.rgba) && Array.isArray(id.materials), `${c.id}: missing sibling before evidence`);
        siblings.push({ part: partName, group: grp.id, before: JSON.stringify([id.rgba, id.materials]) });
      }
    }

    const deformTarget = { name: plan.targetTable.part, group: plan.deformGroupId };
    const trial = edit('10-deform-trial', {
      operation_id: 'deform-trial', base_revision: rev, mode: 'identity_trial',
      base_generation: gen, identity_id: partitionedId, target: deformTarget,
      edit: { kind: 'deform', surface: surfaceEdit },
    });
    assert(trial.data.entry?.state === 'draft' && trial.data.entry.eligible === true, `${c.id}: deform identity_trial not eligible`);
    const summary = trial.data.identity_summary;
    assert(isObj(summary) && summary.edit?.kind === 'deform' && summary.identity_id === partitionedId
      && summary.changed_cells === 0 && summary.changed_particles === deformIds.size
      && summary.surface_scope === 'shared' && Array.isArray(summary.also_affected) && summary.also_affected.length === 0,
    `${c.id}: deform identity_summary mismatch`);

    const candRev = trial.data.entry.candidate_revision;
    assert(isStr(candRev) && candRev !== rev, `${c.id}: deform did not produce a new revision`);
    const acc = edit('11-deform-accept', {
      operation_id: 'deform-trial', base_revision: rev, mode: 'accept', candidate_revision: candRev,
    });
    assert(acc.data.entry?.state === 'accepted' && acc.data.active_revision === candRev && acc.data.active_generation === gen + 1,
      `${c.id}: deform accept pin mismatch`);
    timing.deform = Number((trial.elapsedMs + acc.elapsedMs).toFixed(3));
    rev = acc.data.active_revision;
    gen = acc.data.active_generation;

    const reopen = query('12-reopen-target', { op: 'identity_catalog', target: deformTarget });
    timing.reopen = reopen.elapsedMs;
    assert(reopen.data.revision === rev && reopen.data.generation === gen && isStr(reopen.data.identity_id), `${c.id}: reopen catalog pin mismatch`);
    assert(reopen.data.targets?.length === 1 && reopen.data.targets[0].cell_count === deformGroup.cells.length
      && reopen.data.targets[0].particle_count === deformGroup.particles.length, `${c.id}: reopen target counts mismatch`);

    const migrated = query('13-reopen-bindings', { op: 'identity_bindings' }).data;
    assert(migrated.revision === rev && migrated.generation === gen && migrated.identity_id === reopen.data.identity_id, `${c.id}: migrated bindings pin mismatch`);
    assert(isObj(migrated.bindings?.tables) && Object.keys(migrated.bindings?.pending ?? {}).length === 0
      && Object.keys(migrated.bindings.tables).length === tables.length, `${c.id}: migrated bindings malformed or pending`);
    for (const [partName, preTable] of Object.entries(postBindings.bindings.tables)) {
      const mt = migrated.bindings.tables[partName];
      assert(mt && mt.entity_id === c.id && mt.revision === rev && isDeepStrictEqual(mt.links, preTable.links),
        `${c.id}: migrated membership mismatch for ${partName}`);
    }
    for (let i = 0; i < siblings.length; i += 1) {
      const s = siblings[i], table = migrated.bindings.tables[s.part];
      const id = query(`14-sibling-after-${i}`, { op: 'identity', table, from: { kind: 'group', id: s.group } }).data.evidence?.identity;
      assert(id && JSON.stringify([id.rgba, id.materials]) === s.before, `${c.id}: sibling ${s.part}/${s.group} changed`);
    }

    const afterSurf = query('15-surface-after', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
    timing.probe = Number((beforeSurf.elapsedMs + afterSurf.elapsedMs).toFixed(3));
    let movedPoints = 0, controlPointsChecked = 0, maxTargetError = 0, maxControlError = 0;
    for (const part of allParts) {
      const beforePts = beforeByPart.get(part);
      const afterPts = extractInkPoints(afterSurf.data, rev, part, c.id);
      const ids = Object.keys(beforePts);
      assert(Object.keys(afterPts).length === ids.length, `${c.id}: point count changed on ${part}`);
      for (const id of ids) {
        const b = beforePts[id]?.pos, a = afterPts[id]?.pos;
        assert(isVec3(b) && isVec3(a), `${c.id}: missing pos for ${part}/${id}`);
        if (part === plan.targetTable.part && deformIds.has(id)) {
          const t = zSpan > 0 ? (zMax - b[2]) / zSpan : 0;
          const exp = [b[0] + DEFORM_DELTA[0] + shearX * t, b[1] + DEFORM_DELTA[1], b[2] + DEFORM_DELTA[2]];
          const err = Math.max(Math.abs(a[0] - exp[0]), Math.abs(a[1] - exp[1]), Math.abs(a[2] - exp[2]));
          if (err > maxTargetError) maxTargetError = err;
          assert(err <= POS_TOL, `${c.id}: ${part}/${id} pos ${JSON.stringify(a)} != expected ${JSON.stringify(exp)} (err=${err})`);
          const disp = Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
          if (disp > 1e-6) movedPoints += 1;
        } else {
          const err = Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]), Math.abs(a[2] - b[2]));
          if (err > maxControlError) maxControlError = err;
          assert(err === 0, `${c.id}: control point ${part}/${id} moved (${JSON.stringify(b)} -> ${JSON.stringify(a)})`);
          controlPointsChecked += 1;
        }
      }
    }
    assert(movedPoints === deformIds.size, `${c.id}: moved point count ${movedPoints} != ${deformIds.size}`);

    const restored = edit('16-restore', {
      operation_id: 'restore-pre-deform', base_revision: rev, base_generation: gen,
      mode: 'restore_history', generation: partitionedGen, revision: baseRev,
    });
    assert(restored.data.entry?.state === 'restored' && restored.data.active_revision === baseRev
      && restored.data.active_generation === gen + 1, `${c.id}: restore_history pin mismatch`);
    const restoredCat = query('17-restored-catalog', { op: 'identity_catalog' }).data;
    assert(restoredCat.revision === baseRev && restoredCat.generation === gen + 1
      && restoredCat.identity_id === partitionedId, `${c.id}: restored catalog id mismatch`);
    const restoredSurf = query('18-surface-restored', { op: 'surface_sources', rep: 'dots', revision: baseRev, parts: [plan.targetTable.part] });
    const restoredPts = extractInkPoints(restoredSurf.data, baseRev, plan.targetTable.part, c.id);
    for (const id of deformIds) {
      assert(isDeepStrictEqual(restoredPts[id]?.pos, targetBefore[id]?.pos), `${c.id}: restored pos mismatch for ${id}`);
    }
    timing.restore = restored.elapsedMs;

    partitionResult = {
      mode: plan.mode,
      part: plan.targetTable.part,
      replaced_group: plan.partitionTarget.group,
      child_groups: plan.partitionGroups.map((g) => g.id),
      child_counts: plan.partitionGroups.map((g) => g.cells.length),
      before_identity_id: prePartitionId,
      after_identity_id: partitionedId,
      cell_bounds: preCat.partition.cell_bounds,
    };
    deformResult = {
      part: plan.targetTable.part,
      group: plan.deformGroupId,
      delta: DEFORM_DELTA,
      shear_x: shearX,
      rows,
      z_span: Number(zSpan.toFixed(6)),
      after_revision: rev,
      moved_points: movedPoints,
      expected_points: deformIds.size,
      max_target_error: Number(maxTargetError.toExponential(3)),
      control_points_checked: controlPointsChecked,
      max_control_error: maxControlError,
      siblings_checked: siblings.length,
      siblings_unchanged: true,
      links_preserved: true,
    };
    restoreResult = {
      restored: true,
      elapsed_ms: restored.elapsedMs,
      target_generation: partitionedGen,
      active_generation: restoredCat.generation,
      revision: restoredCat.revision,
      identity_id: restoredCat.identity_id,
      positions_restored: true,
    };
  }

  return {
    id: c.id,
    revision: baseRev,
    canvas: imp.data.canvas,
    source_size: report.source_size,
    baseline_empty_catalog: true,
    import_score: importScore,
    skipped: skipReason !== null,
    skip_reason: skipReason,
    timing_ms: timing,
    storage_bytes_delta: storageDelta,
    partition: partitionResult,
    deform: deformResult,
    restore: restoreResult,
  };
}

try {
  const { voxletBin, manifestPath, validated, runDir, summaryPath } = prepareRun(
    process.argv.slice(2),
    'usage: node evaluate-local-deform.mjs <voxlet> <manifest.json> <existing-.context-folder>',
    'local-deform-eval-',
  );
  const cases = validated.map(({ c, sourcePaths }) => runCase(voxletBin, c, sourcePaths, runDir));

  const skipReasons = {};
  for (const r of cases) {
    if (r.skip_reason) skipReasons[r.skip_reason] = (skipReasons[r.skip_reason] ?? 0) + 1;
  }
  const deformedCases = cases.filter((r) => r.deform !== null);
  const summary = {
    cases: cases.length,
    evaluated: deformedCases.length,
    skipped: cases.filter((r) => r.skipped).length,
    skip_reasons: skipReasons,
    exact_imports: cases.filter((r) => r.import_score.exact).length,
    wrong_import_samples: cases.reduce((n, r) => n + r.import_score.wrong, 0),
    missed_import_samples: cases.reduce((n, r) => n + r.import_score.missed, 0),
    unconfirmed_import_groups: cases.reduce((n, r) => n + r.import_score.unconfirmed, 0),
    unknown_import_groups: cases.reduce((n, r) => n + r.import_score.unknown, 0),
    partitioned: cases.filter((r) => r.partition !== null).length,
    deformed: deformedCases.length,
    restored: cases.filter((r) => r.restore?.restored === true).length,
    total_moved_points: deformedCases.reduce((n, r) => n + r.deform.moved_points, 0),
    total_control_points_checked: deformedCases.reduce((n, r) => n + r.deform.control_points_checked, 0),
    max_target_error: deformedCases.length > 0 ? Math.max(...deformedCases.map((r) => r.deform.max_target_error)) : null,
    max_control_error: deformedCases.length > 0 ? Math.max(...deformedCases.map((r) => r.deform.max_control_error)) : null,
  };
  const payload = `${JSON.stringify({ run_dir: runDir, summary_path: summaryPath, manifest: manifestPath, cases, summary }, null, 2)}\n`;
  writeFileSync(summaryPath, payload);
  process.stdout.write(payload);
  if (summary.wrong_import_samples > 0 || summary.missed_import_samples > 0) {
    process.exitCode = 1;
  }
} catch (err) {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
  process.exit(1);
}
