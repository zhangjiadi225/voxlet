// Local author-side measurement and draft search. Keep imports usable for
// multi-asset studies that share one CPU model process.
import { realpathSync } from 'node:fs';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { flat } from './figure/flat/index.mjs';
import { solid } from './figure/solid/index.mjs';
import { withVision } from './figure/vision/index.mjs';

export { withVision };

export async function study(opts, readView) {
  const { file, heads, eyes, measureOnly, resolution, rep } = opts;
  const type = extname(file).toLowerCase();
  if (!['.png', '.glb', '.json'].includes(type)) throw Error('Use one PNG, GLB or layered source JSON');
  if (type === '.json') {
    if (heads !== undefined || (!measureOnly && eyes === undefined) ||
        (eyes !== undefined && (!Number.isFinite(eyes) || eyes < .85 || eyes > 1.15)))
      throw Error('Use --measure-only or --iris-scale 0.85..1.15 for a layered portrait');
  } else if (eyes !== undefined || rep !== undefined ||
             (!measureOnly && heads === undefined) ||
             (heads !== undefined && (!Number.isFinite(heads) || heads <= 1))) {
    throw Error('Use --measure-only or --heads greater than one for a full body');
  }
  if (resolution !== undefined && type !== '.glb') throw Error('Resolution applies to mesh import only');
  if (type === '.glb') return solid(opts, readView);
  return flat({ ...opts, layered: type === '.json' }, readView);
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: {
    python: { type: 'string', default: 'python3' }, models: { type: 'string' },
    'measure-only': { type: 'boolean' }, render: { type: 'boolean' },
    heads: { type: 'string' }, 'iris-scale': { type: 'string' },
    rep: { type: 'string' }, resolution: { type: 'string' },
  } });
  if (positionals.length !== 3 || !values.models)
    throw Error('auto-figure.mjs <voxlet> <input.png|glb|json> <fresh-dir> --models <dir> [--python exe] (--measure-only | --heads 2.3 | --iris-scale 1.08) [--rep front] [--resolution 56] [--render]');
  const [cli, file, dir] = positionals.map(p => resolve(p));
  const number = key => values[key] === undefined ? undefined : Number(values[key]);
  const summary = await withVision(values, readView => study({ cli, file, dir,
    measureOnly: values['measure-only'], render: values.render, heads: number('heads'),
    eyes: number('iris-scale'), rep: values.rep, resolution: number('resolution') }, readView));
  if (summary.status === 'error') process.exitCode = 1;
  console.log(JSON.stringify({ output: join(dir, 'summary.json'), status: summary.status,
    heads: summary.measurement?.heads, requested_heads: summary.goal?.heads ?? summary.requested_heads,
    step_heads: summary.goal?.step_heads, limited: summary.goal?.clipped,
    winner: summary.winner, risks: summary.risks,
    review_required: summary.review_required,
    reasons: summary.reasons, error: summary.error }));
}
