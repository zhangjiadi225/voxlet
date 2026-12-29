// Compare two local dev CLIs. Each step starts a fresh process. The fixture
// stays read-only and every run gets its own project and revision history.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { performance } from 'node:perf_hooks';
import { sha256 } from '../../packages/distribution/release.cjs';

const [base, candidate, config, out, repetitions = '3'] = process.argv.slice(2);
if (!out || !Number.isInteger(+repetitions) || +repetitions < 1) {
  throw new Error('Usage: node scripts/authoring/profile.mjs BASE CLI CASE.json OUT [rounds]');
}
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const spec = read(config);
const sourcePath = path.resolve(path.dirname(config), spec.source);
const source = read(sourcePath);
const binaries = { base, candidate };
const identities = Object.fromEntries(Object.entries(binaries).map(([label, file]) =>
  [label, fs.existsSync(file) ? sha256(file) : null]));
if (!identities.base || !identities.candidate) {
  console.warn('Pass paths to both executables to record their SHA-256 digests.');
} else if (identities.base === identities.candidate) {
  console.warn('Identical executables. Treat this run as a repeatability check. Use separate build directories for a version comparison.');
}
const sourceSha256 = sha256(sourcePath);
const caseSha256 = sha256(config);
const timer = '/usr/bin/time';
const mac = process.platform === 'darwin';
const measure = fs.existsSync(timer) && (mac || (process.platform === 'linux' &&
  spawnSync(timer, ['-f', '%M', 'true']).status === 0));
fs.mkdirSync(out, { recursive: true });
const workspace = fs.mkdtempSync(path.join(out, 'profile-'));
console.log(workspace);

function bytes(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).reduce((sum, child) => {
    const file = path.join(dir, child.name);
    return sum + (child.isDirectory() ? bytes(file) : fs.statSync(file).size);
  }, 0);
}

function run(label, round) {
  const folder = path.join(workspace, label + '-' + round);
  fs.mkdirSync(folder);
  const project = path.join(folder, 'project');
  const steps = [];
  function request(name, command, input) {
    const payload = JSON.stringify(input);
    const file = path.join(folder, name + '.json');
    fs.writeFileSync(file, payload);
    const profile = path.join(folder, name + '.rss');
    const args = [binaries[label], 'entity', command, project, '--request', file];
    if (measure) {
      const flags = mac ? ['-l'] : ['-f', '%M %U %S'];
      args.unshift(timer, ...flags, '-o', profile);
    }
    const start = performance.now();
    const child = spawnSync(args[0], args.slice(1), {
      env: { ...process.env, LC_ALL: 'C' }, maxBuffer: 64 * 1024 * 1024,
    });
    const ms = performance.now() - start;
    if (child.status !== 0) throw new Error(name + ' failed: ' + (child.error || child.stderr));
    const result = JSON.parse(child.stdout);
    let peakBytes = null;
    let cpuMs = null;
    if (measure) {
      const rss = fs.readFileSync(profile, 'utf8').trim();
      const [peak, user, system] = mac
        ? [/(\d+)\s+maximum resident set size/.exec(rss)[1],
          /([\d.]+) user/.exec(rss)[1], /([\d.]+) sys/.exec(rss)[1]]
        : rss.split(/\s+/);
      peakBytes = Number(peak) * (mac ? 1 : 1024);
      cpuMs = Math.round((Number(user) + Number(system)) * 1000);
      assert(peakBytes > 0 && Number.isFinite(cpuMs));
    }
    steps.push({
      name, ms, cpuMs, peakBytes, requestBytes: Buffer.byteLength(payload), responseBytes: child.stdout.length,
      revision: result.revision ?? result.active_revision, eligible: result.entry?.eligible,
      candidate: result.entry?.candidate_revision, work: result.work,
    });
    return result;
  }
  const created = request('create', 'edit', { mode: 'create', source, policy: spec.policy });
  const revision = created.revision;
  assert(revision);
  function describe(name, expected) {
    const model = request(name, 'query', { op: 'describe' });
    assert.equal(model.revision, expected);
    assert.equal(model.evidence.representations[spec.rep].particles, spec.particles);
  }
  function trial(id, changes, pass) {
    const result = request(id, 'edit', {
      mode: 'trial', operation_id: id, base_revision: revision, changes,
    });
    assert.equal(result.active_revision, revision);
    assert.equal(result.entry.eligible, pass);
    assert(result.entry.candidate_revision && result.entry.candidate_revision !== revision);
    return result.entry.candidate_revision;
  }
  const start = performance.now();
  describe('open', revision);
  trial('edit', spec.edit, true);
  trial('fail', spec.fail, false);
  const accepted = trial('retry', spec.retry, true);
  const commit = request('accept', 'edit', {
    mode: 'accept', operation_id: 'retry', base_revision: revision, candidate_revision: accepted,
  });
  assert.equal(commit.active_revision, accepted);
  describe('reopen', accepted);
  const totalMs = performance.now() - start;
  const index = read(path.join(project, 'entity-build.json'));
  const asset = index.representations[spec.rep].asset;
  assert.equal(asset.revision, accepted);
  assert(asset.artifact);
  const peak = steps.slice(1).map(s => s.peakBytes);
  const result = {
    label, round, revision, accepted, artifact: asset.artifact, totalMs,
    binarySha256: identities[label], sourceSha256, caseSha256,
    peakBytes: peak.includes(null) ? null : Math.max(...peak),
    sourceBytes: bytes(path.join(project, 'sources')), steps,
  };
  fs.writeFileSync(path.join(folder, 'trace.json'), JSON.stringify(result, null, 2));
  console.log(label, round, Math.round(totalMs), result.peakBytes, result.sourceBytes, accepted);
  return result;
}

const traces = [];
for (let round = 1; round <= +repetitions; round++) {
  const order = round % 2 ? ['base', 'candidate'] : ['candidate', 'base'];
  for (const label of order) {
    const trace = run(label, round);
    const previous = traces.find(t => t.label === label);
    if (previous) assert.equal(trace.artifact, previous.artifact);
    if (traces.length) {
      const outcomes = t => t.steps.map(s => [s.name, s.revision, s.candidate, s.eligible]);
      assert.deepEqual(outcomes(trace), outcomes(traces[0]));
    }
    traces.push(trace);
  }
}
fs.writeFileSync(path.join(workspace, 'traces.json'), JSON.stringify(traces, null, 2));
