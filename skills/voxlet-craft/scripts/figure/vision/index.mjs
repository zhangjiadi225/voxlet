// The heavy, optional detector runs once per batch, outside Voxlet. Accept
// only one request at a time so a reply cannot be bound to the wrong image.
import { spawn } from 'node:child_process';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

export async function withVision({ python, models }, work) {
  if (!python || !models) throw Error('Supply --python and --models for local measurement');
  const child = spawn(python, ['-B', join(import.meta.dirname, 'worker.py'), resolve(models)],
    { stdio: ['pipe', 'pipe', 'inherit'] });
  let fault, busy = false;
  child.stdin.on('error', e => { fault = e; });
  child.on('error', e => { fault = e; });
  const closed = new Promise(done => child.once('close', done));
  const stream = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function readView(file, rep, sampleDigest) {
    if (busy) throw Error('Measure one view at a time');
    busy = true;
    try {
      if (fault) throw fault;
      child.stdin.write(JSON.stringify({ path: resolve(file), rep, sample_digest: sampleDigest }) + '\n');
      const { done, value } = await stream.next();
      if (done) throw fault ?? Error('Vision process stopped before measurement');
      const result = JSON.parse(value);
      if (!result.ok) throw Error(result.error);
      return result.measurement;
    } finally {
      busy = false;
    }
  }
  let result;
  try {
    result = await work(readView);
  } finally {
    child.stdin.end();
    await closed;
  }
  // Preserve the task's error if the child died during this request.
  if (fault || child.exitCode !== 0) throw fault ?? Error('Vision process failed. Check pinned weights and Python environment');
  return result;
}
