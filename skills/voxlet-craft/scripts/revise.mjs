// Independent candidates only. Never accept a draft or change the starting project.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { isDeepStrictEqual as equal } from 'node:util';
import { inventory, recolor } from './revise/palette.mjs';
import { differences, geometry, local, openProject, read, sceneInfo } from './revise/project.mjs';
import { fields } from './revise/scene.mjs';
import { inspectSpace } from './revise/space.mjs';
import { compareFrames, keyFrames, motionEvidence, preview } from './revise/motion.mjs';
import { checkChanges, motionSummary, notes, oldActions } from './revise/report.mjs';

const args = process.argv.slice(2);
const cli = args[0] === '--cli' ? args.splice(0, 2)[1] : 'voxlet';
function run(...command) {
  const invocation = cli.endsWith('.mjs') ? [process.execPath, resolve(cli)] : [cli];
  const [exe, ...prefix] = invocation;
  const output = execFileSync(exe, [...prefix, ...command], {
    encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 64 * 1024 * 1024,
  });
  return JSON.parse(output);
}

function save(path, value) {
  const tmp = path + '.tmp';
  writeFileSync(tmp, JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
  renameSync(tmp, path);
}

function createFolder(path, ...originals) {
  const out = join(realpathSync(dirname(resolve(path))), basename(resolve(path)));
  if (originals.some(dir => dir && out.startsWith(realpathSync(dir) + sep)))
    throw Error('Keep output outside the original');
  mkdirSync(out);
  return out;
}

function inspect(base, scene, space) {
  const { summary, source } = base;
  const art = source.representations[summary.rep];
  const locks = Object.entries(source.parts).filter(([, p]) => p.locked?.length).map(([k, p]) => [k, p.locked]);
  return {
    ...summary, actions: Object.fromEntries(Object.entries(source.actions).map(([k, a]) => [k, a.beats_ms])),
    locks: Object.fromEntries(locks), kind: art.kind,
    ...(art.kind === 'pixels' && !art.live ? inventory(art) : { parts: Object.keys(source.parts) }),
    scene: scene && { id: scene.id, actors: scene.actors, cameras: scene.cast.cameras?.map(c => c.id) },
    space: space === undefined ? undefined : inspectSpace(run, base, scene, space),
  };
}

function handoff(out, before, after, request, originalScene, paint) {
  const path = join(out, 'handoff.json');
  const link = file => relative(out, resolve(file));
  const describe = p => ({ project: link(p.root) || '.', ...p.summary });
  const a = before.summary, b = after.summary;
  if (a.entity !== b.entity || a.revision === b.revision ||
      (b.baseRevision && b.baseRevision !== a.revision)) throw Error('Wrong entity, unchanged or stale candidate');
  if (paint && !equal(paint.result, after.source)) throw Error('Saved source differs from requested edit');
  const report = {
    intent: request.intent, keep: request.keep, base: describe(before), candidate: describe(after),
    changes: paint?.changes, sourceDiff: differences(before.source, after.source),
    policyDiff: differences(before.policy, after.policy), checkDiff: differences(a.checks, b.checks),
    checkChanges: checkChanges(before, after), oldActions: oldActions(before.source, after.source),
    files: [], previews: [], pending: ['File checks', 'Requested captures and comparisons',
      'Visual review and author notes', 'GPU review before shipping', 'Approval'],
  };
  save(path, report);
  const scene = request.scene && sceneInfo(request.scene, after);
  if (scene) {
    report.scene = { id: scene.id, playback: link(scene.file), actors: scene.actors, cast: scene.cast };
    if (originalScene) {
      report.baseScene = { id: originalScene.id, playback: link(originalScene.file), actors: originalScene.actors };
      report.castDiff = differences(originalScene.cast, scene.cast);
    } else report.pending.push('Compare against original cast');
  }
  if (paint) {
    const frames = geometry(before);
    report.geometry = { samples: frames.length, unchanged: equal(frames, geometry(after)) };
  }
  save(join(out, 'checks.json'), { base: before.evidence, candidate: after.evidence });
  const readme = join(out, 'README.md');
  // Leave usable notes even if the process stops during a capture. Once an
  // author changes the note, keep updating only the machine-readable report.
  let generated;
  function checkpoint() {
    save(path, report);
    if (generated !== undefined && readFileSync(readme, 'utf8') !== generated) return;
    const next = notes(report);
    writeFileSync(readme, next, { flag: generated === undefined ? 'wx' : 'w' });
    generated = next;
  }
  checkpoint();
  capture(out, after, request, scene, originalScene, report, checkpoint);
  checkpoint();
  const concerns = Object.entries(b.checks).filter(([, status]) => status !== 'pass');
  const summary = {
    handoff: relative('.', path), readme: relative('.', readme), revision: b.revision, changes: report.changes,
    sourceDiff: report.sourceDiff.slice(0, 12), changedFields: report.sourceDiff.length,
    geometry: report.geometry, policyDiff: report.policyDiff, checkDiff: report.checkDiff,
    checkChanges: report.checkChanges, oldActions: report.oldActions,
    motion: report.motion && motionSummary(report.motion),
    nonPassing: Object.fromEntries(concerns), castDiff: report.castDiff, checked: report.files.length,
    cpuOnly: report.previews.map(p => relative('.', resolve(out, p.image))), pending: report.pending,
  };
  if (report.geometry?.unchanged === false || report.policyDiff.length || summary.motion?.concerns ||
      report.checkChanges.some(c => !c.to || c.from === 'pass' || c.change === 'new failure'))
    process.exitCode = 1;
  return summary;
}

function capture(out, after, request, scene, originalScene, report, checkpoint) {
  const b = after.summary;
  for (const file of [b.playback, b.pack].filter(Boolean).map(f => local(after.root, f)).concat(scene ? [scene.file] : [])) {
    const result = run('check', file, '--json');
    report.files.push({ file: relative(out, file), ok: result.ok, warnings: result.warnings, errors: result.errors });
    checkpoint();
    if (!result.ok) throw Error('File check failed: ' + file);
  }
  report.pending.shift();
  report.requested = [...(request.previews ?? [])];
  if (request.motion !== undefined) {
    report.motion = motionEvidence(run, scene, request.motion, report.oldActions);
    report.requested.push(...keyFrames(report.motion));
  }
  checkpoint();
  for (const sample of report.requested) {
    const root = scene ? request.scene : after.root;
    const query = { ...sample, op: 'preview_cpu', rep: scene ? undefined : b.rep };
    if (scene && sample.actor && !scene.actors.includes(sample.actor)) throw Error('Use a matching actor');
    // Native preview takes an actor only for an explicit action override.
    // Leave the saved action, phase and synchronization intact otherwise.
    if (scene && sample.action == null) delete query.actor;
    if (query.preview) throw Error('Sample the saved revision without an override');
    const { file, frame } = preview(run, root, query, scene?.id ?? b.revision, after.args);
    report.previews.push({ query, image: relative(out, file), result: frame });
    checkpoint();
  }
  if (report.motion) compareFrames(run, out, originalScene, scene, report.motion, report.oldActions, checkpoint);
  report.pending.shift();
}

function main() {
  const mode = args.shift();
  const root = args.shift();
  const project = mode === 'handoff' ? args.shift() : undefined;
  const folder = mode === 'inspect' ? undefined : args.shift();
  const raw = args.shift() ?? '{}';
  if (!root || !['inspect', 'recolor', 'handoff'].includes(mode) || args.length ||
      (mode !== 'inspect' && !folder))
    throw Error('Use [--cli PATH] inspect BASE [JSON] | recolor BASE NEW JSON | handoff BASE CANDIDATE NEW JSON');
  const request = raw.trimStart().startsWith('{') ? JSON.parse(raw) : read(raw);
  const allowed = ['rep', 'baseScene'];
  if (mode === 'inspect') allowed.push('space');
  else allowed.push('revision', 'intent', 'keep', 'previews', ...(project ? ['operation', 'scene', 'motion'] : ['colors']));
  fields(request, allowed);
  const base = openProject(run, root, request.rep);
  const scene = request.baseScene && sceneInfo(request.baseScene, base);
  if (mode === 'inspect') return inspect(base, scene, request.space);
  const { rep, revision, calibration, drafts } = base.summary;
  if (request.revision !== revision) throw Error('Inspect the active revision before editing');
  if (project) {
    if (scene && !request.scene) throw Error('Supply both saved scenes for comparison');
    if (request.motion !== undefined && !request.scene) throw Error('Supply a saved candidate scene for motion');
    if (request.motion?.compare && !scene) throw Error('Supply baseScene for original action comparison');
    if (request.operation && request.scene) throw Error('Draft playback requires a separate scene preview');
    const candidate = openProject(run, project, rep, request.operation);
    return handoff(createFolder(folder, root, scene?.dir), base, candidate, request, scene);
  }
  if (scene || calibration || drafts.length) throw Error('Resolve scene scope, calibration or pending work first');
  const paint = recolor(base.source, rep, request.colors);
  const out = createFolder(folder, root);
  const file = join(out, 'create.json');
  const candidate = join(out, 'project');
  save(file, { mode: 'create', source: paint.result, policy: base.policy });
  run('entity', 'edit', candidate, '--request', file);
  return handoff(out, base, openProject(run, candidate, rep), request, null, paint);
}

try {
  console.log(JSON.stringify(main()));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
