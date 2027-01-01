// Real CLI verification of cross-action identity matching, linking, relay, and restore on Airmail.
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual as sameJson } from 'node:util';
import { assert, isStr, ms, runEntity } from './identity-experiment.mjs';

const USAGE = 'usage: node scripts/authoring/figure/evaluate-actions.mjs <voxlet-bin> <context-dir>';
const HIGHLIGHT_Y = 5;
const HIGHLIGHT_XS = Array.from({ length: 9 }, (_, i) => 17 + i);
const HIGHLIGHT_HEX = '#ff9b36';
const RELAY_RGB = [48, 212, 184];

function hexToRgb(hex) {
  assert(typeof hex === 'string' && /^#[0-9a-f]{6}$/i.test(hex), `invalid hex color: ${hex}`);
  return [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16));
}

function buildAirmailSource(rawEntity) {
  const source = structuredClone(rawEntity);
  const front = source.representations?.front;
  assert(front?.kind === 'pixels', 'airmail entity missing pixels representation "front"');
  const scarf = front.layers.find((layer) => layer.part === 'scarf');
  assert(scarf && Array.isArray(scarf.frames) && scarf.frames.length === 3, 'airmail scarf missing 3 authored frames');
  assert(front.palette?.h?.toLowerCase() === HIGHLIGHT_HEX, `expected palette.h to be ${HIGHLIGHT_HEX}`);

  for (let frameIdx = 0; frameIdx < scarf.frames.length; frameIdx += 1) {
    const row = scarf.frames[frameIdx][HIGHLIGHT_Y];
    for (const x of HIGHLIGHT_XS) {
      assert(row?.[x] === 'h', `expected scarf frame ${frameIdx} cell [${x},${HIGHLIGHT_Y}] to be 'h'`);
    }
  }

  const points = {};
  const frame0 = scarf.frames[0];
  for (let y = 0; y < frame0.length; y += 1) {
    const row = frame0[y];
    for (let x = 0; x < row.length; x += 1) {
      const ch = row[x];
      if (ch === '.') continue;
      const hex = front.palette[ch];
      assert(hex, `missing palette entry for scarf glyph '${ch}'`);
      points[`p${x}_${y}`] = {
        pos: [x, -y, 0],
        normal: [0, 0, 1],
        radius: 0.5,
        material: { rgb: hexToRgb(hex) },
      };
    }
  }

  const nodes = {};
  for (const partId of Object.keys(source.parts)) {
    nodes[partId] = partId === 'scarf'
      ? {
        patches: {
          ink: {
            material: { rgb: hexToRgb(HIGHLIGHT_HEX) },
            shape: { kind: 'points', points },
          },
        },
      }
      : {};
  }

  source.representations.solid = { kind: 'surface', spacing: 1, nodes };
  return { source, scarf };
}

function makeTable(entityId, revision, action, beat, groupId, cells) {
  return {
    entity_id: entityId,
    revision,
    part: 'scarf',
    pixels: 'front',
    surface: 'solid',
    action,
    beat,
    links: {
      kind: 'groups',
      groups: [{
        id: groupId,
        cells,
        particles: cells.map(([x, y]) => ({ kind: 'point', patch: 'ink', point_id: `p${x}_${y}` })),
      }],
    },
  };
}

function expectEntityFail(voxletBin, sub, projectDir, reqDir, name, payload) {
  const reqFile = path.join(reqDir, `${name}.json`);
  writeFileSync(reqFile, JSON.stringify(payload));
  const t0 = performance.now();
  try {
    execFileSync(voxletBin, ['entity', sub, projectDir, '--request', reqFile], {
      encoding: 'utf8',
      stdio: 'pipe',
      maxBuffer: 64 * 1024 * 1024,
    });
  } catch (err) {
    if (err?.signal) {
      throw new Error(`entity ${sub} (${name}) terminated by signal ${err.signal}`);
    }
    if (!Number.isInteger(err?.status) || err.status === 0) {
      throw err;
    }
    const detail = String(err.stderr || err.stdout || '').trim();
    return { elapsedMs: ms(t0), error: detail.split('\n')[0] || 'rejected' };
  }
  throw new Error(`expected entity ${sub} (${name}) to fail`);
}

function runPositive(voxletBin, runDir, source, scarf) {
  const projectDir = path.join(runDir, 'airmail');
  const reqDir = path.join(runDir, 'req-positive');
  mkdirSync(reqDir, { recursive: true });
  const timings = {};

  const created = runEntity(voxletBin, 'edit', projectDir, reqDir, 'create', { mode: 'create', source });
  timings.create = created.elapsedMs;
  assert(created.data.capabilities?.identity_action_match === true, 'expected capabilities.identity_action_match === true');
  const baseRevision = created.data.revision;
  assert(isStr(baseRevision), 'create returned invalid revision');

  const groupId = 'scarf_highlight';
  const seedName = 'idle_0';
  const highlightCells = HIGHLIGHT_XS.map((x) => [x, HIGHLIGHT_Y]);
  const highlightParticles = highlightCells.map(([x, y]) => ({ kind: 'point', patch: 'ink', point_id: `p${x}_${y}` }));
  const seedTarget = { name: seedName, group: groupId };

  const saved = runEntity(voxletBin, 'edit', projectDir, reqDir, 'save-seed', {
    operation_id: 'save-seed',
    base_revision: baseRevision,
    mode: 'save_identity',
    base_generation: 1,
    name: seedName,
    table: makeTable(source.entity_id, baseRevision, 'idle', 0, groupId, highlightCells),
  });
  timings.save_seed = saved.elapsedMs;
  assert(saved.data.entry?.state === 'accepted' && saved.data.active_generation === 2, 'save_identity did not advance to generation 2');

  const seedCatalog = runEntity(voxletBin, 'query', projectDir, reqDir, 'catalog-seed', { op: 'identity_catalog' });
  timings.catalog_seed = seedCatalog.elapsedMs;
  const seedIdentityId = seedCatalog.data.identity_id;
  const seedGeneration = seedCatalog.data.generation;
  assert(isStr(seedIdentityId) && seedGeneration === 2, 'unexpected seed identity_catalog state');

  const destinations = [];
  const expectedMethods = new Map();
  for (const actionName of ['idle', 'express']) {
    const action = source.actions[actionName];
    const keys = scarf.keys[actionName];
    const lastBeat = action.looped ? action.beats_ms.length - 1 : action.beats_ms.length;
    for (let beat = 0; beat < lastBeat; beat += 1) {
      if (actionName === 'idle' && beat === 0) continue;
      const name = `${actionName}_${beat}`;
      destinations.push({ name, action: actionName, beat });
      expectedMethods.set(name, (keys[beat]?.frame ?? 0) === 0 ? 'shared_frame' : 'unique_patch');
    }
  }
  assert(destinations.length === 18, `expected 18 distinct effective destination beats, got ${destinations.length}`);

  const matching = { identity_id: seedIdentityId, target: seedTarget, destinations };
  const matched = runEntity(voxletBin, 'query', projectDir, reqDir, 'match', {
    op: 'identity_match',
    revision: baseRevision,
    matching,
  });
  timings.identity_match = matched.elapsedMs;
  const report = matched.data;
  assert(report.entity_id === source.entity_id && report.revision === baseRevision, 'match report header mismatch');
  assert(report.identity_id === seedIdentityId && report.generation === seedGeneration, 'match report pin mismatch');
  assert(report.ready === true && isStr(report.match_id), 'expected ready identity_match report');
  assert(Array.isArray(report.matches) && report.matches.length === destinations.length, 'unexpected matches length');

  let sharedFrameCount = 0;
  let uniquePatchCount = 0;
  for (let i = 0; i < destinations.length; i += 1) {
    const dest = destinations[i];
    const item = report.matches[i];
    const expectedMethod = expectedMethods.get(dest.name);
    assert(item.name === dest.name && item.action === dest.action && item.beat === dest.beat && item.group === groupId,
      `match[${i}] target mismatch`);
    assert(item.method === expectedMethod, `match[${dest.name}] expected method ${expectedMethod}, got ${item.method}`);
    assert(sameJson(item.offset, [0, 0]), `match[${dest.name}] expected offset [0,0], got ${JSON.stringify(item.offset)}`);
    if (expectedMethod === 'shared_frame') sharedFrameCount += 1;
    else uniquePatchCount += 1;
  }
  assert(Array.isArray(report.members) && report.members.length === destinations.length, 'unexpected relay members count');
  assert(sameJson(report.members, destinations.map((d) => ({ name: d.name, group: groupId }))), 'members mismatch');

  const beforeLink = runEntity(voxletBin, 'query', projectDir, reqDir, 'bindings-before-link', { op: 'identity_bindings' });
  timings.bindings_before_link = beforeLink.elapsedMs;
  assert(beforeLink.data.generation === seedGeneration && beforeLink.data.identity_id === seedIdentityId, 'identity_match mutated metadata');
  assert(Object.keys(beforeLink.data.bindings.tables).length === 1, 'expected only seed binding before identity_link');

  const linked = runEntity(voxletBin, 'edit', projectDir, reqDir, 'link', {
    operation_id: 'link-actions',
    base_revision: baseRevision,
    mode: 'identity_link',
    base_generation: seedGeneration,
    matching,
    match_id: report.match_id,
  });
  timings.identity_link = linked.elapsedMs;
  assert(linked.data.entry?.state === 'accepted' && linked.data.active_revision === baseRevision, 'identity_link failed');
  assert(linked.data.active_generation === seedGeneration + 1, 'identity_link must add exactly one generation');

  const afterLink = runEntity(voxletBin, 'query', projectDir, reqDir, 'bindings-after-link', { op: 'identity_bindings' });
  timings.bindings_after_link = afterLink.elapsedMs;
  const linkedGeneration = afterLink.data.generation;
  const linkedIdentityId = afterLink.data.identity_id;
  assert(linkedGeneration === seedGeneration + 1 && isStr(linkedIdentityId) && linkedIdentityId !== seedIdentityId,
    'unexpected linked bindings header');
  assert(afterLink.data.bindings.previous_id === seedIdentityId, 'linked bindings previous_id mismatch');
  assert(Object.keys(afterLink.data.bindings.tables).length === 1 + destinations.length, 'unexpected linked table count');

  for (const dest of destinations) {
    const tbl = afterLink.data.bindings.tables[dest.name];
    assert(tbl && tbl.entity_id === source.entity_id && tbl.revision === baseRevision, `missing/stale table ${dest.name}`);
    assert(tbl.part === 'scarf' && tbl.pixels === 'front' && tbl.surface === 'solid', `wrong table scope ${dest.name}`);
    assert(tbl.action === dest.action && tbl.beat === dest.beat, `wrong action/beat on ${dest.name}`);
    assert(tbl.links?.kind === 'groups' && tbl.links.groups.length === 1, `expected single group on ${dest.name}`);
    const grp = tbl.links.groups[0];
    assert(grp.id === groupId && sameJson(grp.cells, highlightCells) && sameJson(grp.particles, highlightParticles),
      `group/address mismatch on ${dest.name}`);
  }

  const trial = runEntity(voxletBin, 'edit', projectDir, reqDir, 'relay-trial', {
    operation_id: 'relay-highlight',
    base_revision: baseRevision,
    mode: 'identity_trial',
    base_generation: linkedGeneration,
    identity_id: linkedIdentityId,
    target: seedTarget,
    edit: { kind: 'relay', members: report.members, rgb: RELAY_RGB },
  });
  timings.relay_trial = trial.elapsedMs;
  assert(
    trial.data.entry?.state === 'draft'
      && trial.data.entry?.eligible === true
      && (trial.data.configured === false || trial.data.checks_passed === true),
    'relay trial must produce eligible draft',
  );
  assert(trial.data.identity_summary?.relay?.members?.length === report.members.length, 'relay summary members mismatch');
  const candidateRevision = trial.data.entry.candidate_revision;
  assert(isStr(candidateRevision) && candidateRevision !== baseRevision, 'relay trial did not produce new revision');

  const accepted = runEntity(voxletBin, 'edit', projectDir, reqDir, 'relay-accept', {
    operation_id: 'relay-highlight',
    base_revision: baseRevision,
    mode: 'accept',
    candidate_revision: candidateRevision,
  });
  timings.relay_accept = accepted.elapsedMs;
  const acceptedGeneration = accepted.data.active_generation;
  assert(accepted.data.entry?.state === 'accepted' && accepted.data.active_revision === candidateRevision, 'relay accept failed');
  assert(acceptedGeneration === linkedGeneration + 1, 'relay accept must advance generation by 1');

  const catalogStart = performance.now();
  const postAcceptTargets = [seedTarget, ...report.members];
  for (const target of postAcceptTargets) {
    const inspected = runEntity(voxletBin, 'query', projectDir, reqDir, `catalog-${target.name}`, {
      op: 'identity_catalog',
      target,
    });
    assert(inspected.data.generation === acceptedGeneration && inspected.data.revision === candidateRevision,
      `accepted catalog mismatch for ${target.name}`);
    assert(sameJson(inspected.data.appearance?.pixel_rgb, RELAY_RGB), `pixel_rgb mismatch for ${target.name}`);
    assert(sameJson(inspected.data.appearance?.surface_rgb, RELAY_RGB), `surface_rgb mismatch for ${target.name}`);
  }
  timings.verify_accepted_catalog = ms(catalogStart);

  const restored = runEntity(voxletBin, 'edit', projectDir, reqDir, 'restore-seed', {
    operation_id: 'restore-seed',
    base_revision: candidateRevision,
    mode: 'restore_history',
    base_generation: acceptedGeneration,
    generation: seedGeneration,
    revision: baseRevision,
  });
  timings.restore_seed = restored.elapsedMs;
  const restoredGeneration = restored.data.active_generation;
  assert(restored.data.entry?.state === 'restored' && restored.data.active_revision === baseRevision, 'restore_history failed');
  assert(restoredGeneration === acceptedGeneration + 1, 'restore_history must append one generation');

  const restoredCatalog = runEntity(voxletBin, 'query', projectDir, reqDir, 'catalog-restored', {
    op: 'identity_catalog',
    target: seedTarget,
  });
  timings.catalog_restored = restoredCatalog.elapsedMs;
  assert(restoredCatalog.data.identity_id === seedIdentityId, 'restored identity_id does not match original seed');
  assert(restoredCatalog.data.generation === restoredGeneration && restoredCatalog.data.revision === baseRevision,
    'restored catalog generation/revision mismatch');
  assert(sameJson(restoredCatalog.data.appearance?.pixel_rgb, hexToRgb(HIGHLIGHT_HEX)), 'restored pixel_rgb mismatch');
  assert(sameJson(restoredCatalog.data.appearance?.surface_rgb, hexToRgb(HIGHLIGHT_HEX)), 'restored surface_rgb mismatch');

  return {
    base_revision: baseRevision,
    candidate_revision: candidateRevision,
    seed_generation: seedGeneration,
    linked_generation: linkedGeneration,
    accepted_generation: acceptedGeneration,
    restored_generation: restoredGeneration,
    seed_identity_id: seedIdentityId,
    linked_identity_id: linkedIdentityId,
    coverage_cells: highlightCells.length,
    matched_count: destinations.length,
    shared_frame_count: sharedFrameCount,
    unique_patch_count: uniquePatchCount,
    post_accept_catalogs_checked: postAcceptTargets.length,
    relay_rgb: RELAY_RGB,
    timings_ms: timings,
  };
}

function runNegativeAmbiguous(voxletBin, runDir, source) {
  const projectDir = path.join(runDir, 'airmail-ambiguous');
  const reqDir = path.join(runDir, 'req-negative');
  mkdirSync(reqDir, { recursive: true });
  const timings = {};

  const created = runEntity(voxletBin, 'edit', projectDir, reqDir, 'create', { mode: 'create', source });
  timings.create = created.elapsedMs;
  const baseRevision = created.data.revision;

  const groupId = 'stripe_center';
  const saved = runEntity(voxletBin, 'edit', projectDir, reqDir, 'save-center', {
    operation_id: 'save-center',
    base_revision: baseRevision,
    mode: 'save_identity',
    base_generation: 1,
    name: 'idle_0',
    table: makeTable(source.entity_id, baseRevision, 'idle', 0, groupId, [[20, HIGHLIGHT_Y]]),
  });
  timings.save_seed = saved.elapsedMs;
  assert(saved.data.entry?.state === 'accepted' && saved.data.active_generation === 2, 'negative seed save failed');

  const seedCatalog = runEntity(voxletBin, 'query', projectDir, reqDir, 'catalog-seed', { op: 'identity_catalog' });
  timings.catalog_seed = seedCatalog.elapsedMs;
  const seedIdentityId = seedCatalog.data.identity_id;
  const seedGeneration = seedCatalog.data.generation;

  const matching = {
    identity_id: seedIdentityId,
    target: { name: 'idle_0', group: groupId },
    destinations: [{ name: 'express_1', action: 'express', beat: 1 }],
  };
  const matched = runEntity(voxletBin, 'query', projectDir, reqDir, 'match-ambiguous', {
    op: 'identity_match',
    revision: baseRevision,
    matching,
  });
  timings.identity_match = matched.elapsedMs;
  const report = matched.data;
  assert(report.ready === false && report.generation === seedGeneration, 'expected ambiguous match to return ready:false');
  assert(Array.isArray(report.members) && report.members.length === 0, 'unready match must return empty members');
  assert(report.matches?.length === 1 && report.matches[0].reason === 'ambiguous',
    `expected reason "ambiguous", got ${JSON.stringify(report.matches)}`);

  const rejected = expectEntityFail(voxletBin, 'edit', projectDir, reqDir, 'link-ambiguous', {
    operation_id: 'link-ambiguous',
    base_revision: baseRevision,
    mode: 'identity_link',
    base_generation: seedGeneration,
    matching,
    match_id: report.match_id,
  });
  assert(
    rejected.error.toLowerCase().includes('not ready'),
    `expected rejected identity_link error to mention "not ready", got: ${rejected.error}`,
  );
  timings.rejected_link = rejected.elapsedMs;

  const after = runEntity(voxletBin, 'query', projectDir, reqDir, 'bindings-after-reject', { op: 'identity_bindings' });
  timings.bindings_after_reject = after.elapsedMs;
  assert(after.data.generation === seedGeneration && after.data.identity_id === seedIdentityId,
    'rejected identity_link must leave generations and identity_id unchanged');
  assert(Object.keys(after.data.bindings.tables).length === 1, 'rejected identity_link must not add bindings');

  return {
    seed_generation: seedGeneration,
    after_generation: after.data.generation,
    ready: report.ready,
    reason: report.matches[0].reason,
    link_rejected: true,
    error: rejected.error,
    timings_ms: timings,
  };
}

function main() {
  const t0 = performance.now();
  const [voxletBin, contextArg, extra] = process.argv.slice(2);
  assert(voxletBin && contextArg && !extra, USAGE);

  const contextDir = realpathSync(contextArg);
  assert(
    statSync(contextDir).isDirectory() && contextDir.split(path.sep).includes('.context'),
    'context folder must exist inside .context',
  );
  const runDir = mkdtempSync(path.join(contextDir, 'airmail-actions-'));
  const summaryPath = path.join(runDir, 'summary.json');

  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
  const airmailPath = path.join(repoRoot, 'examples/authoring/airmail/entity.json');
  const rawEntity = JSON.parse(readFileSync(airmailPath, 'utf8'));
  const { source, scarf } = buildAirmailSource(rawEntity);

  const positive = runPositive(voxletBin, runDir, source, scarf);
  const negative = runNegativeAmbiguous(voxletBin, runDir, source);

  const summary = {
    entity_id: source.entity_id,
    source_path: airmailPath,
    run_dir: runDir,
    summary_path: summaryPath,
    total_ms: ms(t0),
    positive,
    negative,
  };
  writeFileSync(summaryPath, `${JSON.stringify(summary, null, 2)}\n`);
  console.log(JSON.stringify(summary, null, 2));
}

main();
