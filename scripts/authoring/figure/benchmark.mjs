// Label-free reruns of the authoring study. Ground truth, artist metadata
// and evaluation live in separate files, never passed to the estimator.
import { createHash } from 'node:crypto';
import { createReadStream, mkdirSync, readdirSync, realpathSync, writeFileSync } from 'node:fs';
import { basename, extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { study, withVision } from '../../../skills/voxlet-craft/scripts/auto-figure.mjs';

async function digest(path) {
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(path)) hash.update(bytes);
  return hash.digest('hex');
}

export function sources(folder) {
  const ids = new Set(),
    files = [];
  for (const item of readdirSync(folder, { withFileTypes: true })) {
    if (!item.isFile() || !/\.(png|glb)$/i.test(item.name)) continue;
    const id = basename(item.name, extname(item.name));
    if (
      !id ||
      id === '.' ||
      id === '..' ||
      ids.has(id.toLowerCase()) ||
      ['runs.json', 'environment.json'].includes(id.toLowerCase())
    )
      throw Error('Use a distinct file stem for each drawing or mesh');
    ids.add(id.toLowerCase());
    files.push({ id, file: join(folder, item.name) });
  }
  if (!files.length) throw Error('No local PNG or GLB files');
  return files.sort((a, b) => (a.id < b.id ? -1 : 1));
}

export async function benchmark({ inputs, dir, ...opts }, log = console.log) {
  const items = sources(inputs);
  if (!Number.isFinite(opts.heads) || opts.heads <= 1) throw Error('Expected a head count greater than one');
  mkdirSync(dir);
  const save = (name, value) =>
    writeFileSync(join(dir, name), JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
  const rows = [];
  const cli_sha256 = await digest(opts.cli);
  const start = performance.now();
  await withVision(opts, async (readView) => {
    for (const { id, file } of items) {
      const sha256 = await digest(file);
      let vision = 0;
      const t = performance.now();
      const run = await study({ ...opts, file, dir: join(dir, id) }, (...args) => {
        vision++;
        return readView(...args);
      });
      const elapsed = Math.round(performance.now() - t);
      if (sha256 !== (await digest(file)) || (run.digest && run.digest !== sha256))
        throw Error('Source changed while measuring ' + id);
      const row = {
        id,
        sha256,
        elapsed,
        vision,
        status: run.status,
        heads: run.measurement?.heads,
        winner: run.winner,
        review: run.review_required || run.status === 'review',
        limited: run.goal?.clipped,
        risks: run.risks,
        reasons: run.reasons,
        error: run.error,
      };
      rows.push(row);
      log(JSON.stringify(row));
    }
  });
  const elapsed = Math.round(performance.now() - start);
  if (cli_sha256 !== (await digest(opts.cli))) throw Error('Executable changed during study');
  save('environment.json', {
    node: process.version,
    cli_sha256,
    heads: opts.heads,
    render: !!opts.render,
    elapsed_ms: elapsed,
    count: rows.length,
    errors: rows.filter((r) => r.status === 'error').length,
  });
  save('runs.json', rows);
  return rows;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      models: { type: 'string' },
      python: { type: 'string', default: 'python3' },
      heads: { type: 'string', default: '2.30' },
      render: { type: 'boolean' },
    },
  });
  if (positionals.length !== 3 || !values.models)
    throw Error(
      'benchmark.mjs <voxlet> <input-dir> <new-dir> --models <dir> [--python exe] [--heads 2.30] [--render]',
    );
  const [cli, inputs, dir] = positionals.map((x) => resolve(x));
  const rows = await benchmark({ ...values, cli, inputs, dir, heads: Number(values.heads) });
  if (rows.some((r) => r.status === 'error')) process.exitCode = 1;
}
