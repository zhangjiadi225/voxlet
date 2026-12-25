import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

export const root = fileURLToPath(new URL('.', import.meta.url));
export const read = path => JSON.parse(readFileSync(path, 'utf8'));

// Each request uses a fresh process. Both examples use the same QA gate
// and leave their drafts in isolated directories for another reviewer.
export function openSession(name) {
  const [exe = 'voxlet', parent = tmpdir(), option] = process.argv.slice(2);
  if (option && option !== '--render') throw new Error('Use <script> <voxlet> <output-parent> [--render]');
  const render = option === '--render';
  mkdirSync(parent, { recursive: true });
  const work = mkdtempSync(join(resolve(parent), name + '-'));
  const save = (name, data) => writeFileSync(join(work, name), JSON.stringify(data, null, 2) + '\n');
  const operations = [];
  console.log('Workspace', work);

  function run(args, input) {
    const begin = performance.now();
    const text = execFileSync(exe, args, {
      encoding: 'utf8', input, maxBuffer: 32 * 1024 * 1024, stdio: 'pipe',
    });
    operations.push({ operation: args[0] === 'entity' ? args[1] : args[0], ms: Math.round(performance.now() - begin) });
    return text;
  }

  function cli(path, request, draft) {
    return JSON.parse(run(['entity', request.mode ? 'edit' : 'query', path, '--request', JSON.stringify(request),
      ...(draft ? ['--draft', draft] : [])]));
  }

  function mcp(path, request, draft, expectedError) {
    const name = request.mode ? 'voxlet_entity_edit' : 'voxlet_entity_query';
    const rpc = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: { path, request, draft } } };
    const response = JSON.parse(run(['mcp'], JSON.stringify(rpc) + '\n')).result;
    const text = response.content[0].text;
    if (expectedError) {
      assert.equal(response.isError, true);
      assert.match(text, expectedError);
      return;
    }
    assert.equal(response.isError, false, text);
    return JSON.parse(text);
  }

  function qa(path, name, args) {
    run(['check', path]);
    if (render) run(['render-qa', path, '--out', join(work, 'qa', name), '--seek-ms', '300',
      '--width', '768', '--height', '440', '--upscale', '1', '--gif-frames', '0', ...args]);
  }

  return { work, render, operations, run, cli, mcp, qa, save };
}
