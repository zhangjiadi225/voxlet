// Read the runner's elapsed wall time separately. A quick last CLI command
// cannot establish the time of delivery, or that an agent saw the result.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { sha256, treeHash } from '../../../packages/distribution/release.cjs';

const [folder, seconds] = process.argv.slice(2);
if (!folder || (seconds !== undefined && (!seconds.trim() || !Number.isFinite(+seconds) || +seconds < 0))) {
  throw Error('Usage: node report.mjs WORKSPACE [elapsed-seconds]');
}
const dir = join(folder, '.meter');
const read = file => JSON.parse(readFileSync(join(dir, file)));
const budget = read('budget.json');
const entries = readdirSync(dir).filter(name => /^\d+\.json$/.test(name))
  .sort((a, b) => parseInt(a, 10) - parseInt(b, 10)).map(read);
const calls = entries.filter(item => item.status !== 'over_budget');
const incomplete = calls.some(item => typeof item.status !== 'number');
const unsupported = calls.some(item => ['batch', 'mcp'].includes(item.command));
const exceeded = calls.length > budget.calls || entries.length > calls.length || seconds > budget.seconds;
const previousUnchanged = budget.previousSha256
  ? treeHash(join(folder, 'previous')) === budget.previousSha256 : null;
console.log(JSON.stringify({
  budget, seconds: seconds === undefined ? null : +seconds,
  binaryUnchanged: sha256(join(dir, process.platform === 'win32' ? 'voxlet.exe' : 'voxlet')) === budget.binarySha256,
  previousUnchanged,
  calls: calls.length, nonzeroExits: calls.filter(item => typeof item.status === 'number' && item.status !== 0).length,
  accumulatedCliMs: calls.reduce((sum, item) => sum + (item.ms ?? 0), 0),
  incomplete, unsupported,
  withinBudget: exceeded ? false : (seconds === undefined || incomplete || unsupported || !calls.length ? null : true),
  operations: entries,
}, null, 2));
