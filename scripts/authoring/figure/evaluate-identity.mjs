#!/usr/bin/env node
// Real-asset identity import, named-edit, multi-view, and restore_history evaluation CLI.
// Usage: node scripts/authoring/figure/evaluate-identity.mjs <voxlet-bin> <manifest.json> <existing-.context-dir>
// Manifest `{ cases: [{ id, license?, sources: [{ path, sha256 }], max_edge?, labels: [{ part, group, rect?, expected }],
// paint?, manual_relabels?, views?: [{ view_deg, visible }] }] }`. Omit `rect` for full layer (explicit null disallowed).
// Views probe CPU orthographic projected particle discs (`rep: "dots"`, `details: true`, geometry visibility only).
// Full-scene observation is authoritative; when full-scene has hits without target IDs and detail is present, an isolated
// `part`/`patch: "ink"` control probe distinguishes `'occluded'` from `'not_observed'` or `'unknown_ambiguous'`.
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { scoreImport, scoreViews } from './identity-evidence.mjs';
import { assert, dirBytes, isObj, isStr, isUInt, prepareRun, runEntity } from './identity-experiment.mjs';

const rgbEq = (a, b) => Array.isArray(a) && a.length === 3 && a.every((v, i) => v === b[i]);

function inspectProbe(probe, rev, part, targetIds, caseId) {
  assert(isObj(probe) && probe.revision === rev, `${caseId}: probe_region revision mismatch`);
  const ev = probe.evidence;
  assert(
    isObj(ev) && ev.method === 'projected_particle_discs' && Array.isArray(ev.groups)
      && isUInt(ev.selected_pixels) && isUInt(ev.hit_pixels)
      && isUInt(ev.missed_pixels) && isUInt(ev.ambiguous_pixels)
      && ev.selected_pixels > 0
      && ev.hit_pixels + ev.missed_pixels + ev.ambiguous_pixels === ev.selected_pixels
      && (ev.hit_pixels > 0) === (ev.groups.length > 0),
    `${caseId}: malformed probe_region evidence`,
  );
  const matched = new Set();
  let missingDetail = false;
  for (const g of ev.groups) {
    assert(
      isObj(g) && isStr(g.part) && isStr(g.patch) && isUInt(g.count) && g.revision === rev && g.rep === 'dots',
      `${caseId}: malformed probe_region group`,
    );
    if (g.part !== part || g.patch !== 'ink') continue;
    if (!Array.isArray(g.ids) || !g.ids.every(isStr) || g.ids.length !== g.count) {
      missingDetail = true;
      continue;
    }
    for (const id of g.ids) {
      if (targetIds.has(id)) matched.add(id);
    }
  }
  return {
    matchedIds: [...matched].sort(),
    missingDetail,
    pixels: { hit: ev.hit_pixels, missed: ev.missed_pixels, ambiguous: ev.ambiguous_pixels },
  };
}

function observeView(query, rev, part, targetIds, caseId, view, index) {
  const probeReq = {
    op: 'probe_region', rep: 'dots', action: '__rest', time_ms: 0, size: [256, 256],
    region: { kind: 'rect', rect: [0, 0, 256, 256] }, revision: rev, view_deg: view.view_deg, details: true,
  };
  const full = inspectProbe(query(`11-view-${index}`, probeReq).data, rev, part, targetIds, caseId);
  const base = {
    view_deg: view.view_deg, visible: view.visible, pixels: full.pixels, matched_ids: full.matchedIds,
  };
  if (full.matchedIds.length > 0) return { ...base, observed: true, status: 'visible' };
  if (full.missingDetail) return { ...base, observed: null, status: 'unknown_missing_detail' };
  if (full.pixels.hit === 0) {
    return full.pixels.ambiguous > 0
      ? { ...base, observed: null, status: 'unknown_ambiguous' }
      : { ...base, observed: false, status: 'missed' };
  }
  const iso = inspectProbe(
    query(`11-view-${index}-isolated`, { ...probeReq, part, patch: 'ink' }).data,
    rev, part, targetIds, caseId,
  );
  const isolatedControl = {
    part, patch: 'ink', pixels: iso.pixels, matched_ids: iso.matchedIds,
    ...(iso.missingDetail ? { missing_detail: true } : {}),
  };
  if (iso.matchedIds.length > 0) {
    return { ...base, observed: false, status: 'occluded', isolated_control: isolatedControl };
  }
  if (iso.missingDetail) {
    return { ...base, observed: null, status: 'unknown_missing_detail', isolated_control: isolatedControl };
  }
  if (full.pixels.ambiguous > 0 || iso.pixels.ambiguous > 0) {
    return { ...base, observed: null, status: 'unknown_ambiguous', isolated_control: isolatedControl };
  }
  return { ...base, observed: false, status: 'not_observed', isolated_control: isolatedControl };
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
  const importReq = { mode: 'identity_import', entity_id: c.id, license: c.license ?? '', input, regions, ...(c.paint != null ? { policy: { visual_review: false } } : {}) };
  const imp = edit('01-import', importReq);
  const report = imp.data.identity_import;
  assert(isStr(imp.data.revision) && report?.basis === 'sampled_ink' && report.confirmed === false, `${c.id}: invalid identity_import response`);
  const baseRev = imp.data.revision;
  const importScore = scoreImport(report, c.labels);
  const baseCat = query('02-baseline-catalog', { op: 'identity_catalog' }).data;
  assert(baseCat.revision === baseRev && baseCat.generation === 1 && baseCat.identity_id === null
    && Array.isArray(baseCat.targets) && baseCat.targets.length === 0 && Object.keys(baseCat.pending ?? {}).length === 0, `${c.id}: baseline catalog not empty`);
  const timing = { import: imp.elapsedMs, confirm: null, edit: null, reopen: null, restore: null };
  let storageDelta = null, paintResult = null, viewsResult = null, restoreResult = null;

  if (importScore.exact && c.paint != null) {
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
    timing.confirm = Number(confirmMs.toFixed(3));
    storageDelta = dirBytes(projectDir) - bytesBefore;
    const confirmedGen = gen;
    const cat = query('04-confirmed-catalog', { op: 'identity_catalog' }).data;
    assert(cat.revision === rev && cat.generation === confirmedGen && isStr(cat.identity_id), `${c.id}: confirmed catalog pin mismatch`);
    const confirmedId = cat.identity_id;
    const siblings = [];
    let targetIds = null;
    for (const table of tables) {
      for (const grp of table.links?.groups ?? []) {
        if (table.part === c.paint.part && grp.id === c.paint.group) {
          targetIds = new Set(grp.particles.filter((p) => p.kind === 'point' && p.patch === 'ink').map((p) => p.point_id));
        } else {
          const id = query(`05-before-${siblings.length}`, { op: 'identity', table, from: { kind: 'group', id: grp.id } }).data.evidence?.identity;
          assert(id && Array.isArray(id.rgba) && Array.isArray(id.materials), `${c.id}: missing source identity evidence`);
          siblings.push({ part: table.part, group: grp.id, before: JSON.stringify([id.rgba, id.materials]) });
        }
      }
    }
    assert(targetIds && targetIds.size > 0, `${c.id}: missing target ink point IDs`);
    const target = { name: c.paint.part, group: c.paint.group };
    const trial = edit('06-trial', {
      operation_id: 'paint-trial', base_revision: rev, mode: 'identity_trial',
      base_generation: gen, identity_id: confirmedId, target, edit: { kind: 'paint', rgb: c.paint.rgb },
    });
    assert(trial.data.entry?.state === 'draft' && trial.data.entry.eligible === true, `${c.id}: identity_trial not eligible`);
    const candRev = trial.data.entry.candidate_revision;
    const acc = edit('07-accept', { operation_id: 'paint-trial', base_revision: rev, mode: 'accept', candidate_revision: candRev });
    assert(acc.data.entry?.state === 'accepted' && acc.data.active_revision === candRev && acc.data.active_generation === gen + 1, `${c.id}: accept pin mismatch`);
    timing.edit = Number((trial.elapsedMs + acc.elapsedMs).toFixed(3));
    rev = acc.data.active_revision;
    gen = acc.data.active_generation;
    const reopen = query('08-reopen-target', { op: 'identity_catalog', target });
    timing.reopen = reopen.elapsedMs;
    assert(reopen.data.revision === rev && reopen.data.generation === gen && isStr(reopen.data.identity_id), `${c.id}: reopen pin mismatch`);
    assert(rgbEq(reopen.data.appearance?.pixel_rgb, c.paint.rgb) && rgbEq(reopen.data.appearance?.surface_rgb, c.paint.rgb), `${c.id}: target RGB mismatch`);
    const migrated = query('09-reopen-bindings', { op: 'identity_bindings' }).data;
    assert(migrated.revision === rev && migrated.generation === gen && migrated.identity_id === reopen.data.identity_id, `${c.id}: migrated bindings pin mismatch`);
    assert(isObj(migrated.bindings?.tables) && Object.keys(migrated.bindings?.pending ?? {}).length === 0, `${c.id}: migrated bindings malformed or pending`);
    assert(Object.keys(migrated.bindings.tables).length === tables.length, `${c.id}: migrated table count mismatch`);
    for (const pre of tables) {
      const mt = migrated.bindings.tables[pre.part];
      assert(mt && mt.entity_id === c.id && mt.revision === rev && isDeepStrictEqual(mt.links, pre.links), `${c.id}: migrated links mismatch for ${pre.part}`);
    }
    for (let i = 0; i < siblings.length; i += 1) {
      const s = siblings[i], table = migrated.bindings.tables[s.part];
      const id = query(`10-after-${i}`, { op: 'identity', table, from: { kind: 'group', id: s.group } }).data.evidence?.identity;
      assert(id && JSON.stringify([id.rgba, id.materials]) === s.before, `${c.id}: sibling ${s.part}/${s.group} changed`);
    }
    paintResult = {
      part: c.paint.part, group: c.paint.group, rgb: c.paint.rgb, after_revision: rev,
      target_rgb_verified: true, links_preserved: true, siblings_checked: siblings.length, siblings_unchanged: true,
    };
    if (Array.isArray(c.views) && c.views.length > 0) {
      const observations = c.views.map((v, i) => observeView(query, rev, c.paint.part, targetIds, c.id, v, i));
      const score = scoreViews(observations);
      const first = observations[0];
      const last = observations.at(-1);
      if (score.returned === true && first.observed === true && last.observed === true
        && !isDeepStrictEqual(first.matched_ids, last.matched_ids)) {
        score.returned = false;
      }
      viewsResult = { observations, score };
    }
    const restored = edit('12-restore', {
      operation_id: 'restore-pre-paint', base_revision: rev, base_generation: gen,
      mode: 'restore_history', generation: confirmedGen, revision: baseRev,
    });
    assert(restored.data.entry?.state === 'restored' && restored.data.active_revision === baseRev && restored.data.active_generation === gen + 1, `${c.id}: restore_history pin mismatch`);
    const restoredCat = query('13-restored-catalog', { op: 'identity_catalog' }).data;
    assert(restoredCat.revision === baseRev && restoredCat.generation === gen + 1 && restoredCat.identity_id === confirmedId, `${c.id}: restored catalog mismatch`);
    timing.restore = restored.elapsedMs;
    restoreResult = {
      restored: true, elapsed_ms: restored.elapsedMs, target_generation: confirmedGen,
      active_generation: restoredCat.generation, revision: restoredCat.revision, identity_id: restoredCat.identity_id,
    };
  }

  return {
    id: c.id, revision: baseRev, canvas: imp.data.canvas, source_size: report.source_size,
    baseline_empty_catalog: true, import_score: importScore, manual_relabels: c.manual_relabels ?? null,
    timing_ms: timing, storage_bytes_delta: storageDelta, paint: paintResult, views: viewsResult, restore: restoreResult,
  };
}

try {
  const { voxletBin, manifestPath, validated, runDir, summaryPath } = prepareRun(
    process.argv.slice(2),
    'usage: node evaluate-identity.mjs <voxlet> <manifest.json> <existing-.context-folder>',
    'identity-eval-',
  );
  const cases = validated.map(({ c, sourcePaths }) => runCase(voxletBin, c, sourcePaths, runDir));
  const summary = {
    cases: cases.length,
    exact_imports: cases.filter((r) => r.import_score.exact).length,
    wrong_import_samples: cases.reduce((n, r) => n + r.import_score.wrong, 0),
    missed_import_samples: cases.reduce((n, r) => n + r.import_score.missed, 0),
    unconfirmed_import_groups: cases.reduce((n, r) => n + r.import_score.unconfirmed, 0),
    unknown_import_groups: cases.reduce((n, r) => n + r.import_score.unknown, 0),
    painted: cases.filter((r) => r.paint !== null).length,
    restored: cases.filter((r) => r.restore?.restored === true).length,
    views_scored: cases.filter((r) => r.views !== null).length,
    wrong_views: cases.reduce((n, r) => n + (r.views?.score.wrong ?? 0), 0),
    unknown_views: cases.reduce((n, r) => n + (r.views?.score.unknown ?? 0), 0),
    failed_returns: cases.filter((r) => r.views?.score.returned === false).length,
  };
  const payload = `${JSON.stringify({ run_dir: runDir, summary_path: summaryPath, manifest: manifestPath, cases, summary }, null, 2)}\n`;
  writeFileSync(summaryPath, payload);
  process.stdout.write(payload);
  if (summary.wrong_import_samples > 0 || summary.missed_import_samples > 0 || summary.wrong_views > 0 || summary.failed_returns > 0) {
    process.exitCode = 1;
  }
} catch (err) {
  process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
  process.exit(1);
}
