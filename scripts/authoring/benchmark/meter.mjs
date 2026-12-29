// Copied into each isolated workspace as voxlet.mjs. Count process starts,
// including discovery and failed calls. Never log arguments or file contents.
import fs from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('./.meter/', import.meta.url));
const { calls } = JSON.parse(fs.readFileSync(join(dir, 'budget.json')));
const args = process.argv.slice(2);
const command = args[0] === 'entity' ? args.slice(0, 2).join(' ') : args[0];
const start = Date.now();
let entry;
for (let i = 1; i <= calls + 1; i++) {
  entry = join(dir, i + '.json');
  try {
    fs.writeFileSync(entry, JSON.stringify({ start, command, status: 'pending' }), { flag: 'wx' });
  } catch (error) {
    if (error.code !== 'EEXIST') throw error;
    if (i <= calls) continue;
  }
  if (i > calls) {
    fs.writeFileSync(entry, JSON.stringify({ start, status: 'over_budget' }));
    console.error('Voxlet call budget exhausted');
    process.exit(1);
  }
  break;
}
const result = spawnSync(join(dir, process.platform === 'win32' ? 'voxlet.exe' : 'voxlet'), args, {
  stdio: ['inherit', 'inherit', 'inherit'],
});
fs.writeFileSync(entry, JSON.stringify({
  command, start, ms: Date.now() - start, status: result.status ?? 'interrupted',
}));
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
