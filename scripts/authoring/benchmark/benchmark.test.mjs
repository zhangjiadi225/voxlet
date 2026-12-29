import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, existsSync, readFileSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

const script = name => fileURLToPath(new URL(name + '.mjs', import.meta.url));
test('fresh handoff hides future requests and keeps errors, unknowns and overruns', t => {
  const out = mkdtempSync(join(tmpdir(), 'authoring-'));
  t.after(() => rmSync(out, { recursive: true, force: true }));
  const run = (name, ...args) => execFileSync(process.execPath, [script(name), ...args], { encoding: 'utf8' }).trim();
  const prepare = (...args) => run('prepare', process.execPath, out, 'witch-2d', ...args);
  const source = prepare('create');
  const example = file => JSON.parse(readFileSync(join(source, 'examples/authoring/inspector', file), 'utf8'));
  const wrist = example('check-wrist.json').inspection;
  const cast = example('duet-solid.json').cast;
  assert.ok(cast.actors[wrist.probes.wrist.first.actor]);
  assert.ok(wrist.views.every(id => cast.cameras.some(camera => camera.id === id)));
  const brief = folder => readFileSync(join(folder, 'brief.txt'), 'utf8');
  assert.doesNotMatch(brief(source), /蓝色|喷嚏/);
  writeFileSync(join(source, 'delivery', 'source.json'), '{}');
  writeFileSync(join(source, 'private.txt'), 'original conversation');
  const wrong = spawnSync(process.execPath, [script('prepare'), process.execPath, out, 'witch-2d', 'edit', source]);
  assert.notEqual(wrong.status, 0);
  assert.match(wrong.stderr.toString(), /never the whole workspace/);
  const folder = prepare('edit', join(source, 'delivery'));
  assert.match(brief(folder), /蓝色/);
  assert.doesNotMatch(brief(folder), /喷嚏/);
  assert.ok(existsSync(join(folder, 'previous', 'source.json')));
  assert.ok(!existsSync(join(folder, 'previous', 'private.txt')));
  const report = (...args) => JSON.parse(run('report', folder, ...args));
  const metered = (...args) => spawnSync(process.execPath, ['voxlet.mjs', ...args], { cwd: folder });
  const limit = join(folder, '.meter', 'budget.json');
  writeFileSync(limit, JSON.stringify({ ...report().budget, calls: 2 }));
  assert.equal(report('40').withinBudget, null);
  assert.equal(report().previousUnchanged, true);
  writeFileSync(join(folder, 'previous', 'source.json'), '{"modified":true}');
  assert.equal(report().previousUnchanged, false);
  assert.equal(readFileSync(join(source, 'delivery', 'source.json'), 'utf8'), '{}');
  assert.equal(metered('--version').status, 0);
  assert.equal(metered('-e', 'process.exit(7)').status, 7);
  assert.equal(report().withinBudget, null);
  assert.equal(report('480').withinBudget, true);
  assert.equal(report('481').withinBudget, false);
  assert.equal(report('25').nonzeroExits, 1);
  assert.notEqual(metered('--version').status, 0);
  assert.equal(report('30').withinBudget, false);
  assert.equal(report('30').calls, 2);
});

test('interrupted commands and unmetered subcommands leave the budget unresolved', t => {
  const folder = mkdtempSync(join(tmpdir(), 'authoring-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const workspace = execFileSync(process.execPath,
    [script('prepare'), process.execPath, folder, 'repair-3d', 'create'], { encoding: 'utf8' }).trim();
  for (const step of [{ command: 'entity query', status: 'pending' }, { command: 'batch', status: 0 }]) {
    writeFileSync(join(workspace, '.meter', '1.json'), JSON.stringify(step));
    const report = JSON.parse(execFileSync(process.execPath, [script('report'), workspace, '100']));
    assert.equal(report.withinBudget, null);
    assert.equal(report.incomplete, step.status === 'pending');
    assert.equal(report.unsupported, step.command === 'batch');
  }
});
