#!/usr/bin/env node
import { spawn } from 'node:child_process';
import { resolveVoxletBinary } from '../scripts/resolve-binary.mjs';

let binaryPath;
try {
  binaryPath = resolveVoxletBinary();
} catch (err) {
  console.error(`[voxlet] ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
}

const child = spawn(binaryPath, process.argv.slice(2), {
  stdio: 'inherit',
  windowsHide: false,
});

child.on('error', (err) => {
  console.error(`[voxlet] Failed to launch "${binaryPath}": ${err.message}`);
  process.exit(1);
});

for (const sig of ['SIGINT', 'SIGTERM']) {
  process.on(sig, () => {
    if (!child.killed) {
      child.kill(sig);
    }
  });
}

child.on('exit', (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 1);
});
