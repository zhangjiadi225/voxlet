// Build, policy-check, discover, validate, and compose all Authoring v5 catalog assets.
// Usage: node examples/authoring/verify-catalog.mjs [voxlet-bin] [output-parent] [--render]
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const [exe = 'voxlet', parent = tmpdir(), option] = process.argv.slice(2);
if (option && option !== '--render') {
  throw new Error('Use verify-catalog.mjs [voxlet-bin] [output-parent] [--render]');
}
const render = option === '--render';
const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, '../..');
mkdirSync(parent, { recursive: true });
const work = mkdtempSync(join(resolve(parent), 'catalog-'));
const lib = join(work, 'library');
mkdirSync(lib, { recursive: true });

const run = (...args) =>
  execFileSync(exe, args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });

const CATALOG = [
  { key: 'inspector', rel: 'examples/authoring/inspector' },
  { key: 'shanhai__baize', rel: 'examples/authoring/shanhai/baize' },
  { key: 'shanhai__bifang', rel: 'examples/authoring/shanhai/bifang' },
  { key: 'shanhai__danfeng', rel: 'examples/authoring/shanhai/danfeng' },
  { key: 'shanhai__dijiang', rel: 'examples/authoring/shanhai/dijiang' },
  { key: 'shanhai__feifei', rel: 'examples/authoring/shanhai/feifei' },
  { key: 'shanhai__feiyi', rel: 'examples/authoring/shanhai/feiyi' },
  { key: 'shanhai__huodou', rel: 'examples/authoring/shanhai/huodou' },
  { key: 'shanhai__jiuwei', rel: 'examples/authoring/shanhai/jiuwei' },
  { key: 'shanhai__kun', rel: 'examples/authoring/shanhai/kun' },
  { key: 'shanhai__yinglong', rel: 'examples/authoring/shanhai/yinglong' },
  { key: 'deepseek-whale', rel: 'showcase/authoring/deepseek-whale' },
];

let totalChecks = 0;
let totalReps = 0;
const summary = [];

for (const { key, rel } of CATALOG) {
  const srcDir = join(repoRoot, rel);
  const source = join(srcDir, 'entity.json');
  const policy = join(srcDir, 'checks.json');
  assert(existsSync(source) && existsSync(policy), `missing entity.json/checks.json in ${rel}`);
  const out = join(lib, key);
  run('entity', 'build', source, '--out', out, '--checks', policy);

  const report = JSON.parse(run('entity', 'query', out, '--request', '{"op":"checks"}'));
  const checks = report.evidence.checks;
  const entries = Object.entries(checks);
  const failed = entries.filter(([, v]) => v.status !== 'pass').map(([k, v]) => `${k}:${v.status}`);
  assert.deepEqual(failed, [], `${rel} failed policy checks: ${failed.join(', ')}`);
  totalChecks += entries.length;

  const build = JSON.parse(readFileSync(join(out, 'entity-build.json'), 'utf8'));
  for (const [rep, item] of Object.entries(build.representations)) {
    const vxc = join(out, item.vxc_path);
    const pack = join(out, item.asset.pack_path);
    run('check', vxc);
    run('check', pack);
    totalReps += 1;
    if (render && (key === 'inspector' || key === 'shanhai__jiuwei' || key === 'deepseek-whale')) {
      const qaDir = join(work, 'qa', `${key}_${rep}`);
      const qaArgs = ['render-qa', vxc, '--out', qaDir, '--width', '512', '--height', '512', '--upscale', '1', '--gif-frames', '0'];
      qaArgs.push(item.kind === 'surface' ? '--diag-views' : '--sprite-qa');
      run(...qaArgs);
    }
  }
  summary.push({ asset: rel, entity_id: report.entity_id, reps: Object.keys(build.representations), checks: entries.length });
}

// Verify portable catalog discovery across all built entities in the shared library.
const find = filter => {
  const res = JSON.parse(run('entity', 'query', lib, '--request', JSON.stringify({ op: 'find', filter })));
  assert.deepEqual(res.issues, [], `unexpected library scan issues: ${JSON.stringify(res.issues)}`);
  return res.matches;
};

assert.equal(find({ tags: ['shanhai-dex'], part: { role: 'aura', side: 'right' } }).length, 10);
assert.equal(find({ tags: ['inspection'], part: { role: 'gripper', side: 'right' }, actions: ['wave.r'], representations: ['front', 'solid'] }).length, 1);
assert.equal(find({ tags: ['non-commercial'], actions: ['coding', 'pout'] }).length, 1);

// Verify cross-entity pinned scene composition (Inspector + ShanHai Jiuwei sharing one stage).
const composeReq = {
  mode: 'compose',
  output: 'scenes/mit-duo',
  cast: {
    id: 'mit-duo',
    assets: {
      inspector: { directory: 'inspector', rep: 'front' },
      jiuwei: { directory: 'shanhai__jiuwei', rep: 'front' },
    },
    actors: {
      scout: { asset: 'inspector', position: [-20, 0, 0] },
      fox: { asset: 'jiuwei', position: [20, 0, 0] },
    },
    cameras: [
      {
        id: 'front',
        name: 'Front Duo',
        target: [0, 0, 16],
        yaw_rad: 0,
        pitch_rad: 0.08,
        ortho_height_voxels: 54,
      },
    ],
  },
  perform: {
    selection: { by: 'leftmost', camera: 'front' },
    action: 'wave.r',
  },
};
const composePath = join(work, 'compose-duo.json');
writeFileSync(composePath, JSON.stringify(composeReq, null, 2));
const composed = JSON.parse(run('entity', 'edit', lib, '--request', composePath));
assert.equal(composed.output, 'scenes/mit-duo');
assert.equal(composed.selected, 'scout');
const duoVxc = join(lib, composed.output, 'scene.vxc');
run('check', duoVxc);
if (render) {
  run('render-qa', duoVxc, '--out', join(work, 'qa/mit-duo'), '--clip', 'wave.r', '--width', '640', '--height', '480', '--upscale', '1', '--gif-frames', '0');
}

const outSummary = { work, assets: CATALOG.length, representations: totalReps, checks_passed: totalChecks, summary };
writeFileSync(join(work, 'catalog-report.json'), JSON.stringify(outSummary, null, 2));
console.log(JSON.stringify({ work, assets: CATALOG.length, representations: totalReps, checks_passed: totalChecks }));
