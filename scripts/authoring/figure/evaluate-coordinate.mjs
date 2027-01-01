#!/usr/bin/env node
// Real-asset opt-in identity_trial surface coordinate and restore_history evaluation CLI.
// Usage: node evaluate-coordinate.mjs <voxlet-bin> <manifest> <existing-.context-root>
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { isDeepStrictEqual as eq } from 'node:util';
import { scoreImport } from './identity-evidence.mjs';
import { assert, dirBytes, isObj, isStr, isUInt, ms, prepareRun, runEntity } from './identity-experiment.mjs';

const COORD_DELTA = [0, -0.06, 0], COORD_RADIUS = 3, COORD_SPACING = 1, COORD_MAX_STRAIN = 0.2;
const POS_TOL = 1e-4, FLOAT_TOL = 1e-6, MAX_BUF = 64 * 1024 * 1024;
const DELTA_LEN = Math.hypot(...COORD_DELTA), DELTA_UNIT = COORD_DELTA.map((v) => v / DELTA_LEN);
const POINT_RE = /^p(0|[1-9]\d*)_(0|[1-9]\d*)$/;

const isVec3 = (v) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);
const mid3 = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
const maxDiff3 = (a, b) => Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]), Math.abs(a[2] - b[2]));
const cellOf = (v) => Math.floor(v / COORD_RADIUS);
const isInkGroup = (g) => isObj(g) && isStr(g.id) && Array.isArray(g.cells) && g.cells.length > 0
  && Array.isArray(g.particles) && g.particles.length > 0
  && g.particles.every((p) => isObj(p) && p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id));
const sameContext = (a, b) => a.part === b.part && a.pixels === b.pixels && a.surface === b.surface && a.action === b.action && a.beat === b.beat;
const sameTarget = (a, b) => a.name === b.name && a.group === b.group;

function runEntityDraft(voxletBin, projectDir, reqDir, name, draftOpId, payload) {
  const reqFile = path.join(reqDir, `${name}.json`);
  writeFileSync(reqFile, JSON.stringify(payload));
  const t0 = performance.now();
  return {
    data: JSON.parse(execFileSync(voxletBin, ['entity', 'query', projectDir, '--draft', draftOpId, '--request', reqFile], { encoding: 'utf8', maxBuffer: MAX_BUF })),
    elapsedMs: ms(t0),
  };
}

function extractInkPatch(surfResp, expectedRev, part, caseId) {
  assert(isObj(surfResp) && surfResp.revision === expectedRev, `${caseId}: surface_sources revision mismatch`);
  const patch = surfResp.evidence?.nodes?.[part]?.source?.patches?.ink;
  assert(patch?.shape?.kind === 'points' && isObj(patch.shape.points) && isObj(patch.material), `${caseId}: missing ink patch ${part}`);
  return { points: patch.shape.points, material: patch.material };
}

function disjointGroups(a, b) {
  const cells = new Set(a.cells.map(([x, y]) => `${x},${y}`));
  if (b.cells.some(([x, y]) => cells.has(`${x},${y}`))) return false;
  const pts = new Set(a.particles.map((p) => p.point_id));
  return !b.particles.some((p) => pts.has(p.point_id));
}

function registeredPairs(group, origin, caseId) {
  if (!Array.isArray(origin) || origin.length !== 2 || !origin.every(isUInt) || group.cells.length !== group.particles.length) return null;
  const [ox, oy] = origin, pairs = [], seenCells = new Set(), seenPts = new Set();
  for (let i = 0; i < group.cells.length; i += 1) {
    const cell = group.cells[i], particle = group.particles[i];
    if (!Array.isArray(cell) || cell.length !== 2 || !cell.every(isUInt)) return null;
    if (!isObj(particle) || particle.kind !== 'point' || particle.patch !== 'ink' || !isStr(particle.point_id)) return null;
    const m = POINT_RE.exec(particle.point_id);
    if (!m) return null;
    const px = Number(m[1]), py = Number(m[2]);
    assert(cell[0] + ox === px && cell[1] + oy === py, `${caseId}: cell/point registration mismatch for ${particle.point_id}`);
    const ck = `${cell[0]},${cell[1]}`;
    assert(!seenCells.has(ck) && !seenPts.has(particle.point_id), `${caseId}: duplicate cell/point in ${group.id}`);
    seenCells.add(ck);
    seenPts.add(particle.point_id);
    pairs.push({ cell, particle, px, py });
  }
  return pairs;
}

function selectCoordinatePair(confirmedBindings, report, paintTarget, caseId) {
  const tables = confirmedBindings.bindings.tables;
  const targetSlot = paintTarget.part, targetTable = tables[targetSlot];
  const targetGroup = targetTable?.links?.kind === 'groups' ? targetTable.links.groups.find((g) => g.id === paintTarget.group) : null;

  // 1. Prefer an existing confirmed sibling group in the target slot.
  if (targetTable && isInkGroup(targetGroup)) {
    for (const grp of targetTable.links.groups) {
      if (grp.id !== targetGroup.id && isInkGroup(grp) && disjointGroups(targetGroup, grp)) {
        return { mode: 'existing_sibling', primary: { name: targetSlot, group: targetGroup.id }, member: { name: targetSlot, group: grp.id } };
      }
    }
    // 2. Check another confirmed slot on the same part with matching representation context.
    for (const [slotName, slotTable] of Object.entries(tables)) {
      if (slotName === targetSlot || !sameContext(targetTable, slotTable) || slotTable.links?.kind !== 'groups') continue;
      for (const grp of slotTable.links.groups) {
        if (isInkGroup(grp) && disjointGroups(targetGroup, grp)) {
          return { mode: 'cross_slot_same_part', primary: { name: targetSlot, group: targetGroup.id }, member: { name: slotName, group: grp.id } };
        }
      }
    }
    // 3. Partition the confirmed target using its actual registered (cell, pX_Y) pairs.
    const origin = report.layers.find((l) => l.part === targetTable.part)?.origin;
    const pairs = registeredPairs(targetGroup, origin, caseId);
    if (pairs && pairs.length >= 2) {
      pairs.sort((a, b) => (a.px - b.px) || (a.py - b.py));
      const mid = Math.floor(pairs.length / 2), left = pairs.slice(0, mid), right = pairs.slice(mid);
      const used = new Set(targetTable.links.groups.map((g) => g.id));
      const fresh = (base) => {
        let id = base, k = 2;
        while (used.has(id)) { id = `${base}_${k}`; k += 1; }
        used.add(id);
        return id;
      };
      const groupA = { id: fresh(`${targetGroup.id}_a`), cells: left.map((e) => e.cell), particles: left.map((e) => e.particle) };
      const groupB = { id: fresh(`${targetGroup.id}_b`), cells: right.map((e) => e.cell), particles: right.map((e) => e.particle) };
      const partitionedTable = {
        ...targetTable,
        links: { kind: 'groups', groups: targetTable.links.groups.flatMap((g) => (g.id === targetGroup.id ? [groupA, groupB] : [g])) },
      };
      return {
        mode: 'partitioned_target',
        slot: targetSlot,
        target: { name: targetSlot, group: targetGroup.id },
        groups: [groupA, groupB],
        table: partitionedTable,
        primary: { name: targetSlot, group: groupA.id },
        member: { name: targetSlot, group: groupB.id },
      };
    }
  }

  // 4. Fallback: select 2 confirmed disjoint groups in the same part from other slots.
  const buckets = new Map();
  for (const [slotName, slotTable] of Object.entries(tables)) {
    if (slotTable.action !== '__rest' || slotTable.beat !== 0 || slotTable.links?.kind !== 'groups') continue;
    const key = `${slotTable.part}\0${slotTable.pixels}\0${slotTable.surface}`;
    const list = buckets.get(key) ?? [];
    for (const grp of slotTable.links.groups) if (isInkGroup(grp)) list.push({ slotName, group: grp });
    buckets.set(key, list);
  }
  for (const entries of buckets.values()) {
    for (let i = 0; i < entries.length; i += 1) {
      for (let j = i + 1; j < entries.length; j += 1) {
        const a = entries[i], b = entries[j];
        if ((a.slotName !== b.slotName || a.group.id !== b.group.id) && disjointGroups(a.group, b.group)) {
          return { mode: 'other_slot_pair', primary: { name: a.slotName, group: a.group.id }, member: { name: b.slotName, group: b.group.id } };
        }
      }
    }
  }

  return { skip_reason: targetGroup && targetGroup.cells.length < 2 ? 'target_single_point_no_other_pair' : 'no_valid_coordinate_pair' };
}

function makeSeedLookup(positions) {
  const cells = new Map();
  for (const p of positions) {
    const k = `${cellOf(p[0])},${cellOf(p[1])},${cellOf(p[2])}`, b = cells.get(k);
    if (b) b.push(p); else cells.set(k, [p]);
  }
  return (pos, maxDist) => {
    const cx = cellOf(pos[0]), cy = cellOf(pos[1]), cz = cellOf(pos[2]);
    let best = Infinity;
    for (let dx = -1; dx <= 1; dx += 1) for (let dy = -1; dy <= 1; dy += 1) for (let dz = -1; dz <= 1; dz += 1) {
      for (const c of cells.get(`${cx + dx},${cy + dy},${cz + dz}`) ?? []) {
        best = Math.min(best, Math.hypot(pos[0] - c[0], pos[1] - c[1], pos[2] - c[2]));
      }
    }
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

function verifyDraftProof(draftResp, baseRev, candRev, slotName, slotTable, activeGroups, beforePts, afterPts, addedPoints, caseId) {
  const mig = draftResp.data?.evidence?.identity_migration;
  assert(draftResp.data?.entity_id === caseId && draftResp.data?.revision === baseRev && isObj(mig) && mig.entity_id === caseId
    && mig.base_revision === baseRev && mig.candidate_revision === candRev && mig.part === slotTable.part && mig.surface === slotTable.surface
    && isStr(mig.transition_id) && mig.trial?.eligible === true && Array.isArray(mig.issues) && mig.issues.length === 0
    && isObj(mig.next_table) && mig.next_table.revision === candRev, `${caseId}: coordinate draft proof invalid for ${slotName}`);

  const ink = mig.patches?.ink, collapses = ink?.collapses ?? [];
  assert(isObj(ink) && ink.retained === Object.keys(beforePts).length && ink.removed === 0 && ink.replaced === 0 && ink.unconfirmed === 0 && collapses.length === 0
    && ink.added === addedPoints && Array.isArray(ink.derivations) && ink.derivations.length === addedPoints,
    `${caseId}: draft ink counts mismatch for ${slotName}`);

  const owner = new Map(), inheritedByGroup = new Map();
  for (const grp of slotTable.links.groups) {
    inheritedByGroup.set(grp.id, new Set());
    for (const p of grp.particles) if (p.kind === 'point' && p.patch === 'ink') owner.set(p.point_id, grp.id);
  }
  const derivationsByChild = new Map();
  let prevOp = -1;
  for (let i = 0; i < ink.derivations.length; i += 1) {
    const d = ink.derivations[i];
    assert(isObj(d) && isUInt(d.operation) && d.operation >= prevOp && isStr(d.child) && !(d.child in beforePts) && (d.child in afterPts)
      && !derivationsByChild.has(d.child) && Array.isArray(d.parents) && d.parents.length === 2 && d.parents.every(isStr),
      `${caseId}: bad derivation[${i}] on ${slotName}`);
    prevOp = d.operation;
    const contribs = d.witnesses ? [...d.parents, ...d.witnesses] : d.parents;
    const defined = contribs.map((id) => owner.get(id)).filter((o) => o !== undefined), uniq = new Set(defined);
    const expected = defined.length === contribs.length && uniq.size === 1
      ? { kind: 'inherited', group: defined[0] }
      : (uniq.size > 1 ? { kind: 'different_groups' } : { kind: 'unbound' });
    assert(eq(d.inheritance, expected), `${caseId}: derivation ${d.child} inheritance mismatch on ${slotName}`);
    if (expected.kind === 'inherited') {
      assert(activeGroups.has(expected.group), `${caseId}: unexpected group ${expected.group} inherited ${d.child}`);
      owner.set(d.child, expected.group);
      inheritedByGroup.get(expected.group).add(d.child);
    }
    derivationsByChild.set(d.child, d);
  }

  // Verify next_table preserves distinct groups with zero identity mixup.
  const nextGroups = mig.next_table.links?.kind === 'groups' ? mig.next_table.links.groups : null;
  assert(Array.isArray(nextGroups) && nextGroups.length === slotTable.links.groups.length, `${caseId}: next_table group count mismatch on ${slotName}`);
  const seenNextPts = new Set();
  for (let i = 0; i < slotTable.links.groups.length; i += 1) {
    const pre = slotTable.links.groups[i], post = nextGroups[i];
    assert(post.id === pre.id && eq(post.cells, pre.cells), `${caseId}: next_table group/cells mismatch for ${slotName}/${pre.id}`);
    const expectedIds = new Set([...pre.particles.map((p) => p.point_id), ...inheritedByGroup.get(pre.id)]);
    const actualIds = new Set(post.particles.map((p) => {
      assert(p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id), `${caseId}: non-ink particle in next_table`);
      assert(!seenNextPts.has(p.point_id), `${caseId}: identity mixup duplicate point ${p.point_id} in ${slotName}`);
      seenNextPts.add(p.point_id);
      return p.point_id;
    }));
    assert(actualIds.size === expectedIds.size && [...expectedIds].every((id) => actualIds.has(id)),
      `${caseId}: next_table particle membership mismatch for ${slotName}/${pre.id}`);
  }
  return { mig, derivationsByChild };
}

function runSurfaceCoordinate(ctx) {
  const { c, edit, query, draftQuery, pair, primaryTable, primaryGroup, memberGroup, allParts, beforeByPart, confirmedBindings, siblings, baseRev, confirmedGen, confirmedId } = ctx;
  const { primary, member } = pair;
  let { rev, gen } = ctx;

  const primaryIds = new Set(primaryGroup.particles.map((p) => p.point_id));
  const memberIds = new Set(memberGroup.particles.map((p) => p.point_id));
  const seedIds = new Set([...primaryIds, ...memberIds]);
  assert(seedIds.size === primaryIds.size + memberIds.size, `${c.id}: overlapping coordinate seeds`);

  const siblingIds = new Set();
  for (const [slotName, table] of Object.entries(confirmedBindings.bindings.tables)) {
    if (table.part !== primaryTable.part || table.surface !== primaryTable.surface) continue;
    for (const grp of table.links?.groups ?? []) {
      const ref = { name: slotName, group: grp.id };
      if (sameTarget(ref, primary) || sameTarget(ref, member)) continue;
      for (const p of grp.particles) if (p.kind === 'point' && p.patch === 'ink' && isStr(p.point_id)) siblingIds.add(p.point_id);
    }
  }

  const trial = edit('07-surface-coordinate-trial', {
    operation_id: 'surface-coordinate-trial',
    base_revision: rev,
    mode: 'identity_trial',
    base_generation: gen,
    identity_id: confirmedId,
    target: primary,
    edit: {
      kind: 'coordinate',
      members: [member],
      surface: { delta: COORD_DELTA, radius: COORD_RADIUS, spacing: COORD_SPACING, max_strain: COORD_MAX_STRAIN },
    },
  });
  const candRev = trial.data.entry?.candidate_revision, summary = trial.data.identity_summary, cs = summary?.coordinate?.surface;
  assert(trial.data.entry?.state === 'draft' && trial.data.entry.eligible === true && isStr(candRev) && candRev !== rev
    && isObj(summary) && summary.edit?.kind === 'coordinate' && eq(summary.edit?.members, [member]) && summary.edit?.drawing === undefined
    && isObj(summary.edit?.surface) && maxDiff3(summary.edit.surface.delta, COORD_DELTA) <= FLOAT_TOL
    && Math.abs(summary.edit.surface.radius - COORD_RADIUS) <= FLOAT_TOL
    && Math.abs(summary.edit.surface.spacing - COORD_SPACING) <= FLOAT_TOL
    && Math.abs(summary.edit.surface.max_strain - COORD_MAX_STRAIN) <= FLOAT_TOL
    && summary.identity_id === confirmedId && summary.changed_cells === 0 && summary.surface_scope === 'shared'
    && eq(summary.also_affected, [member]) && eq(summary.coordinate?.members, [member]) && summary.coordinate?.drawing === undefined
    && isObj(cs) && isUInt(cs.followers) && isUInt(cs.added_points) && isUInt(cs.skipped_material_edges)
    && isUInt(cs.checked_links) && cs.checked_links > 0
    && typeof cs.max_observed_strain === 'number' && Number.isFinite(cs.max_observed_strain)
    && cs.max_observed_strain >= 0 && cs.max_observed_strain <= COORD_MAX_STRAIN + FLOAT_TOL
    && summary.changed_particles === seedIds.size + cs.followers,
    `${c.id}: coordinate trial/summary invalid`);

  const draftSlots = primary.name === member.name ? [primary.name] : [primary.name, member.name];
  const draftResps = new Map(draftSlots.map((slotName, i) => [
    slotName,
    draftQuery(`08-surface-coordinate-draft-${i}`, 'surface-coordinate-trial', {
      op: 'identity_draft',
      base_revision: rev,
      candidate_revision: candRev,
      scope: { kind: 'bindings', table: confirmedBindings.bindings.tables[slotName] },
    }),
  ]));

  const acc = edit('09-surface-coordinate-accept', {
    operation_id: 'surface-coordinate-trial',
    base_revision: rev,
    mode: 'accept',
    candidate_revision: candRev,
  });
  assert(acc.data.entry?.state === 'accepted' && acc.data.active_revision === candRev && acc.data.active_generation === gen + 1, `${c.id}: accept pin mismatch`);
  rev = acc.data.active_revision;
  gen = acc.data.active_generation;

  const afterSurf = query('10-surface-after', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  const beforeTarget = beforeByPart.get(primaryTable.part), afterTarget = extractInkPatch(afterSurf.data, rev, primaryTable.part, c.id);
  const beforePts = beforeTarget.points, afterPts = afterTarget.points;

  const draftProofs = new Map();
  let derivationsByChild = new Map();
  for (const slotName of draftSlots) {
    const activeGroups = new Set([primary, member].filter((t) => t.name === slotName).map((t) => t.group));
    const proof = verifyDraftProof(draftResps.get(slotName), baseRev, candRev, slotName, confirmedBindings.bindings.tables[slotName], activeGroups, beforePts, afterPts, cs.added_points, c.id);
    draftProofs.set(slotName, proof.mig);
    derivationsByChild = proof.derivationsByChild;
  }

  // Reopen catalog & bindings and verify no identity mixup across groups or slots.
  const reopenPrimary = query('11-reopen-primary', { op: 'identity_catalog', target: primary }).data;
  const reopenMember = query('11b-reopen-member', { op: 'identity_catalog', target: member }).data;
  const afterBindings = query('12-reopen-bindings', { op: 'identity_bindings' }).data;
  assert(reopenPrimary.revision === rev && reopenPrimary.generation === gen && isStr(reopenPrimary.identity_id) && reopenPrimary.targets?.length === 1
    && reopenMember.revision === rev && reopenMember.generation === gen && reopenMember.identity_id === reopenPrimary.identity_id && reopenMember.targets?.length === 1
    && afterBindings.revision === rev && afterBindings.generation === gen && afterBindings.identity_id === reopenPrimary.identity_id
    && isObj(afterBindings.bindings?.tables) && Object.keys(afterBindings.bindings?.pending ?? {}).length === 0
    && Object.keys(afterBindings.bindings.tables).length === Object.keys(confirmedBindings.bindings.tables).length,
    `${c.id}: accepted bindings mismatch`);
  for (const [slotName, preTable] of Object.entries(confirmedBindings.bindings.tables)) {
    const postTable = afterBindings.bindings.tables[slotName];
    if (draftProofs.has(slotName)) assert(eq(postTable, draftProofs.get(slotName).next_table), `${c.id}: accepted table != draft next_table for ${slotName}`);
    else assert(postTable && postTable.entity_id === c.id && postTable.revision === rev && eq(postTable.links, preTable.links), `${c.id}: non-target table ${slotName} changed`);
  }
  for (let i = 0; i < siblings.length; i += 1) {
    const s = siblings[i], id = query(`13-sibling-after-${i}`, { op: 'identity', table: afterBindings.bindings.tables[s.slot], from: { kind: 'group', id: s.group } }).data.evidence?.identity;
    assert(id && JSON.stringify([id.rgba, id.materials]) === s.before, `${c.id}: sibling ${s.slot}/${s.group} changed`);
  }

  // Verify raw before/after positions: both coordinated groups moved, sibling pins unchanged, followers bounded, births valid.
  for (const part of allParts) if (part !== primaryTable.part) {
    const bPts = beforeByPart.get(part).points, aPts = extractInkPatch(afterSurf.data, rev, part, c.id).points, ids = Object.keys(bPts);
    assert(Object.keys(aPts).length === ids.length, `${c.id}: non-target part ${part} count changed`);
    for (const id of ids) assert(id in aPts && eq(aPts[id], bPts[id]), `${c.id}: non-target ${part}/${id} changed`);
  }
  const beforeIds = Object.keys(beforePts), afterIds = Object.keys(afterPts);
  assert(afterIds.length === beforeIds.length + cs.added_points, `${c.id}: surface point count mismatch`);
  const minSeedDist = makeSeedLookup([...seedIds].map((id) => { assert(isVec3(beforePts[id]?.pos), `${c.id}: missing seed pos ${id}`); return beforePts[id].pos; }));

  let primaryMoved = 0, memberMoved = 0, followersObserved = 0, pinnedChecked = 0, maxSeedError = 0, maxPinnedError = 0;
  for (const id of beforeIds) {
    assert(id in afterPts, `${c.id}: unexpected point removal ${id}`);
    const b = beforePts[id].pos, a = afterPts[id].pos;
    assert(isVec3(b) && isVec3(a), `${c.id}: missing pos ${id}`);
    const dx = a[0] - b[0], dy = a[1] - b[1], dz = a[2] - b[2];
    if (seedIds.has(id)) {
      const err = maxDiff3([dx, dy, dz], COORD_DELTA);
      if (err > maxSeedError) maxSeedError = err;
      assert(err <= POS_TOL, `${c.id}: seed ${id} displacement error ${err}`);
      if (primaryIds.has(id)) primaryMoved += 1; else memberMoved += 1;
    } else if (siblingIds.has(id)) {
      const err = maxDiff3(a, b);
      if (err > maxPinnedError) maxPinnedError = err;
      assert(err === 0 && eq(afterPts[id], beforePts[id]), `${c.id}: pinned sibling ${id} changed`);
      pinnedChecked += 1;
    } else if (dx !== 0 || dy !== 0 || dz !== 0) {
      followersObserved += 1;
      const proj = dx * DELTA_UNIT[0] + dy * DELTA_UNIT[1] + dz * DELTA_UNIT[2];
      const perp = Math.hypot(dx - proj * DELTA_UNIT[0], dy - proj * DELTA_UNIT[1], dz - proj * DELTA_UNIT[2]);
      assert(perp <= POS_TOL && proj > 0 && proj <= DELTA_LEN + POS_TOL && Number.isFinite(minSeedDist(b, COORD_RADIUS + POS_TOL)), `${c.id}: follower ${id} out of bounds`);
    } else {
      assert(eq(afterPts[id], beforePts[id]), `${c.id}: stationary unbound ${id} changed`);
    }
  }
  assert(primaryMoved === primaryIds.size && memberMoved === memberIds.size && pinnedChecked === siblingIds.size && followersObserved === cs.followers,
    `${c.id}: raw point accounting mismatch`);

  let observedAdded = 0;
  for (const id of afterIds) {
    if (id in beforePts) continue;
    observedAdded += 1;
    const d = derivationsByChild.get(id);
    assert(d, `${c.id}: born point ${id} missing from draft derivations`);
    assert(!siblingIds.has(d.parents[0]) && !siblingIds.has(d.parents[1]), `${c.id}: refined edge used protected sibling endpoint (${d.parents[0]}, ${d.parents[1]})`);
    const p0 = afterPts[d.parents[0]], p1 = afterPts[d.parents[1]];
    assert(isVec3(afterPts[id].pos) && isVec3(p0?.pos) && isVec3(p1?.pos), `${c.id}: missing birth/parent pos ${id}`);
    assert(maxDiff3(afterPts[id].pos, mid3(p0.pos, p1.pos)) <= POS_TOL, `${c.id}: born point ${id} midpoint error`);
    const m0 = p0.material ?? afterTarget.material, m1 = p1.material ?? afterTarget.material, mc = afterPts[id].material ?? afterTarget.material;
    assert(eq(m0, m1) && eq(mc, m0), `${c.id}: cross-material birth ${id}`);
  }
  assert(observedAdded === cs.added_points, `${c.id}: observed added points mismatch`);

  // Restore history to the pre-coordinate confirmed snapshot and verify exact original revision, bindings, and geometry.
  const restored = edit('14-surface-coordinate-restore', {
    operation_id: 'restore-after-surface-coordinate',
    base_revision: rev,
    base_generation: gen,
    mode: 'restore_history',
    generation: confirmedGen,
    revision: baseRev,
  });
  assert(restored.data.entry?.state === 'restored' && restored.data.active_revision === baseRev && restored.data.active_generation === gen + 1, `${c.id}: restore pin mismatch`);
  rev = restored.data.active_revision;
  gen = restored.data.active_generation;
  const restoredCat = query('15-restored-catalog', { op: 'identity_catalog' }).data;
  const restoredBindings = query('16-restored-bindings', { op: 'identity_bindings' }).data;
  assert(restoredCat.revision === baseRev && restoredCat.generation === gen && restoredCat.identity_id === confirmedId
    && restoredBindings.revision === baseRev && restoredBindings.generation === gen && eq(restoredBindings.bindings, confirmedBindings.bindings),
    `${c.id}: restored state mismatch`);
  verifySurfaceUnchanged(query('17-restored-sources', { op: 'surface_sources', rep: 'dots', revision: baseRev, parts: allParts }).data, baseRev, allParts, beforeByPart, c.id, 'coordinate_restore');

  return {
    elapsedMs: Number((trial.elapsedMs + acc.elapsedMs).toFixed(3)),
    restoreMs: restored.elapsedMs,
    result: {
      status: 'accepted',
      pair_mode: pair.mode,
      part: primaryTable.part,
      primary,
      member,
      after_revision: candRev,
      checked_links: cs.checked_links,
      max_observed_strain: Number(cs.max_observed_strain.toFixed(6)),
      primary_moved: primaryMoved,
      member_moved: memberMoved,
      followers: cs.followers,
      added_points: cs.added_points,
      pinned_checked: pinnedChecked,
      siblings_checked: siblings.length,
      max_seed_error: Number(maxSeedError.toExponential(3)),
      max_pinned_error: maxPinnedError,
      draft_proof: { verified: true, transition_id: draftProofs.get(primary.name).transition_id },
      restore: { restored: true, target_generation: confirmedGen, active_generation: gen, revision: rev, identity_id: restoredCat.identity_id },
    },
  };
}

function runCase(voxletBin, c, sourcePaths, runDir) {
  const caseDir = path.join(runDir, c.id), projectDir = path.join(caseDir, 'project'), reqDir = path.join(caseDir, 'requests');
  mkdirSync(reqDir, { recursive: true });
  const edit = (n, b) => runEntity(voxletBin, 'edit', projectDir, reqDir, n, b);
  const query = (n, b) => runEntity(voxletBin, 'query', projectDir, reqDir, n, b);
  const draftQuery = (n, id, b) => runEntityDraft(voxletBin, projectDir, reqDir, n, id, b);

  const regions = c.labels.map((l) => (l.rect === undefined ? { part: l.part, group: l.group } : { part: l.part, group: l.group, rect: l.rect }));
  const input = c.max_edge == null ? { kind: 'layers', layers: sourcePaths } : { kind: 'layers', layers: sourcePaths, max_edge: c.max_edge };
  const imp = edit('01-import', { mode: 'identity_import', entity_id: c.id, license: c.license ?? '', input, regions, ...(c.paint != null ? { policy: { visual_review: false } } : {}) });
  const report = imp.data.identity_import, baseRev = imp.data.revision, importScore = scoreImport(report, c.labels);
  const baseCat = query('02-baseline-catalog', { op: 'identity_catalog' }).data;
  assert(isStr(baseRev) && report?.basis === 'sampled_ink' && report.confirmed === false && baseCat.revision === baseRev && baseCat.generation === 1 && baseCat.identity_id === null
    && Array.isArray(baseCat.targets) && baseCat.targets.length === 0 && Object.keys(baseCat.pending ?? {}).length === 0, `${c.id}: invalid import or non-empty baseline catalog`);

  const timing = { import: imp.elapsedMs, confirm: null, coordinate: null, restore: null };
  if (c.paint == null) {
    return { id: c.id, case_dir: caseDir, negative_import: true, skipped: true, skip_reason: 'no_paint_label', revision: baseRev, import_score: importScore, timing_ms: timing, coordinate: null };
  }
  assert(importScore.exact, `${c.id}: positive case import mismatch`);
  const caps = query('02b-capabilities', { op: 'history' }).data.capabilities?.identity_trial;
  assert(Array.isArray(caps) && caps.includes('coordinate'), `${c.id}: coordinate capability missing`);

  const tables = report.tables ?? [];
  assert(tables.length > 0, `${c.id}: exact import produced no tables`);
  const bytesBefore = dirBytes(projectDir);
  let rev = baseRev, gen = baseCat.generation, confirmMs = 0;
  for (let i = 0; i < tables.length; i += 1) {
    const table = tables[i];
    assert(table.entity_id === c.id && table.revision === rev, `${c.id}: table pin mismatch`);
    const saved = edit(`03-confirm-${i}`, { operation_id: `confirm-${i}-${table.part}`, base_revision: rev, mode: 'save_identity', base_generation: gen, name: table.part, table });
    assert(saved.data.active_revision === rev && saved.data.active_generation === gen + 1, `${c.id}: confirm pin mismatch`);
    gen = saved.data.active_generation;
    confirmMs += saved.elapsedMs;
  }

  let confirmedCat = query('04-confirmed-catalog', { op: 'identity_catalog' }).data;
  let confirmedBindings = query('04b-confirmed-bindings', { op: 'identity_bindings' }).data;
  assert(confirmedCat.revision === rev && confirmedCat.generation === gen && isStr(confirmedCat.identity_id) && confirmedBindings.revision === rev
    && confirmedBindings.generation === gen && confirmedBindings.identity_id === confirmedCat.identity_id && Object.keys(confirmedBindings.bindings?.pending ?? {}).length === 0,
    `${c.id}: confirmed pins mismatch`);

  const pair = selectCoordinatePair(confirmedBindings, report, c.paint, c.id);
  if (pair.skip_reason) {
    timing.confirm = Number(confirmMs.toFixed(3));
    return { id: c.id, case_dir: caseDir, negative_import: false, skipped: true, skip_reason: pair.skip_reason, revision: baseRev, import_score: importScore, timing_ms: timing, coordinate: null };
  }
  if (pair.mode === 'partitioned_target') {
    const prePartitionId = confirmedCat.identity_id;
    const preTables = confirmedBindings.bindings.tables;
    const partitioned = edit('04c-partition-target', {
      operation_id: `partition-${pair.slot}`,
      base_revision: rev,
      mode: 'identity_partition',
      base_generation: gen,
      identity_id: prePartitionId,
      target: pair.target,
      groups: pair.groups,
    });
    assert(partitioned.data.entry?.state === 'accepted' && partitioned.data.active_revision === rev && partitioned.data.active_generation === gen + 1,
      `${c.id}: identity_partition pin mismatch`);
    gen = partitioned.data.active_generation;
    confirmMs += partitioned.elapsedMs;
    confirmedCat = query('04d-partitioned-catalog', { op: 'identity_catalog' }).data;
    confirmedBindings = query('04e-partitioned-bindings', { op: 'identity_bindings' }).data;
    assert(confirmedCat.revision === rev && confirmedCat.generation === gen && isStr(confirmedCat.identity_id) && confirmedCat.identity_id !== prePartitionId
      && confirmedBindings.revision === rev && confirmedBindings.generation === gen && confirmedBindings.identity_id === confirmedCat.identity_id
      && Object.keys(confirmedBindings.bindings?.pending ?? {}).length === 0
      && eq(confirmedBindings.bindings?.tables, { ...preTables, [pair.slot]: pair.table }),
      `${c.id}: partitioned pins or table mismatch`);
  }
  timing.confirm = Number(confirmMs.toFixed(3));

  const confirmedGen = gen, confirmedId = confirmedCat.identity_id;
  const primaryTable = confirmedBindings.bindings.tables[pair.primary.name], memberTable = confirmedBindings.bindings.tables[pair.member.name];
  const primaryGroup = primaryTable.links.groups.find((g) => g.id === pair.primary.group);
  const memberGroup = memberTable.links.groups.find((g) => g.id === pair.member.group);
  assert(primaryGroup && memberGroup, `${c.id}: missing resolved coordinate pair`);

  const allParts = [...new Set(Object.values(confirmedBindings.bindings.tables).map((t) => t.part))];
  const beforeSurf = query('05-surface-before', { op: 'surface_sources', rep: 'dots', revision: rev, parts: allParts });
  const beforeByPart = new Map(allParts.map((part) => [part, extractInkPatch(beforeSurf.data, rev, part, c.id)]));
  const siblings = [];
  for (const [slotName, table] of Object.entries(confirmedBindings.bindings.tables)) {
    for (const grp of table.links?.groups ?? []) {
      const ref = { name: slotName, group: grp.id };
      if (sameTarget(ref, pair.primary) || sameTarget(ref, pair.member)) continue;
      const id = query(`06-sibling-before-${siblings.length}`, { op: 'identity', table, from: { kind: 'group', id: grp.id } }).data.evidence?.identity;
      assert(id && Array.isArray(id.rgba) && Array.isArray(id.materials), `${c.id}: missing sibling evidence`);
      siblings.push({ slot: slotName, group: grp.id, before: JSON.stringify([id.rgba, id.materials]) });
    }
  }

  const coordRun = runSurfaceCoordinate({
    c, edit, query, draftQuery, pair, primaryTable, primaryGroup, memberGroup,
    allParts, beforeByPart, confirmedBindings, siblings, baseRev, confirmedGen, confirmedId, rev, gen,
  });
  timing.coordinate = coordRun.elapsedMs;
  timing.restore = coordRun.restoreMs;
  return {
    id: c.id,
    case_dir: caseDir,
    negative_import: false,
    skipped: false,
    skip_reason: null,
    revision: baseRev,
    import_score: importScore,
    timing_ms: timing,
    storage_bytes_delta: dirBytes(projectDir) - bytesBefore,
    coordinate: coordRun.result,
  };
}

try {
  const { voxletBin, manifestPath, validated, runDir, summaryPath } = prepareRun(
    process.argv.slice(2),
    'usage: node evaluate-coordinate.mjs <voxlet-bin> <manifest> <existing-.context-root>',
    'coordinate-eval-',
  );
  const cases = validated.map(({ c, sourcePaths }) => runCase(voxletBin, c, sourcePaths, runDir));
  const attempted = cases.filter((r) => !r.skipped), skipped = cases.filter((r) => r.skipped), ok = attempted.filter((r) => r.coordinate?.status === 'accepted');
  const summary = {
    cases: cases.length,
    attempted: attempted.length,
    succeeded: ok.length,
    restored: ok.filter((r) => r.coordinate.restore?.restored).length,
    draft_proofs_verified: ok.filter((r) => r.coordinate.draft_proof?.verified).length,
    skipped: skipped.length,
    skips: skipped.map((r) => ({ id: r.id, reason: r.skip_reason })),
    negative_imports: cases.filter((r) => r.negative_import).length,
    exact_imports: cases.filter((r) => r.import_score.exact).length,
    wrong_import_samples: cases.reduce((n, r) => n + r.import_score.wrong, 0),
    missed_import_samples: cases.reduce((n, r) => n + r.import_score.missed, 0),
    total_checked_links: ok.reduce((n, r) => n + r.coordinate.checked_links, 0),
    total_followers: ok.reduce((n, r) => n + r.coordinate.followers, 0),
    total_added_points: ok.reduce((n, r) => n + r.coordinate.added_points, 0),
    max_observed_strain: ok.length ? Math.max(...ok.map((r) => r.coordinate.max_observed_strain)) : null,
  };
  const payload = `${JSON.stringify({ run_dir: runDir, summary_path: summaryPath, manifest: manifestPath, cases, summary }, null, 2)}\n`;
  writeFileSync(summaryPath, payload);
  process.stdout.write(payload);
  if (summary.attempted === 0 || summary.wrong_import_samples > 0 || summary.missed_import_samples > 0
    || summary.succeeded !== summary.attempted || summary.restored !== summary.succeeded || summary.draft_proofs_verified !== summary.succeeded) {
    process.exitCode = 1;
  }
} catch (err) {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
  process.exit(1);
}
