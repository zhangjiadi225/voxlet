// Static 3D proportion study. Every change is a draft. This command never
// accepts a candidate and never edits the input GLB or its animation tracks.
import { existsSync, mkdirSync, realpathSync, renameSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { engine, read, save } from './engine.mjs';
import { measure, parseHint } from './measure.mjs';
import { front } from './view.mjs';

export function visualHint(view, projection) {
  const { top_px, bottom_px } = projection;
  const fraction = y => (y+.5-top_px)/(bottom_px-top_px);
  const box = view.evidence.detector;
  const reasons = [];
  if (!view.chin || !view.eyes || view.evidence.multiple || !(box?.[4] >= .4) || !Number.isFinite(view.confidence) ||
      view.reasons.some(reason => reason === 'unstable_chin' || reason === 'unverified_face_boundary')) reasons.push('unverified_face');
  if (reasons.length) return { reasons };
  const head_end = fraction(view.chin[1]);
  const eye_line = fraction((view.eyes[0][1]+view.eyes[1][1])/2);
  const gap = view.eye_gap / (bottom_px-top_px);
  if (!(head_end > .2 && head_end < .68 && eye_line > .06 && eye_line < head_end &&
        gap > .055 && gap < .4 && Math.abs(view.eyes[1][1]-view.eyes[0][1]) < .3*view.eye_gap))
    return { reasons: ['unverified_projection'] };
  return { reasons, hint: { head_end, eye_line, confidence: Math.min(box[4],view.confidence) } };
}

export async function solid({ cli, file, dir, heads, resolution, render, measureOnly, resume, hint }, readView) {
  const output = join(dir, 'summary.json');
  const schema = 'solid-study-v1';
  const previous = resume ? read(output) : undefined;
  if (resume && (measureOnly || readView || previous?.schema !== schema || previous?.stage !== 'measure' ||
      !previous.base || existsSync(join(dir, 'measurement.json'))))
    throw Error('Resume requires an intact measurement directory and no new image inference');
  resolution ??= previous?.resolution ?? 56;
  heads ??= previous?.requested_heads;
  if (!Number.isSafeInteger(resolution) || resolution <= 0 ||
      (heads !== undefined && !(heads > 1 && Number.isFinite(heads))))
    throw Error('Use a positive integer resolution and a finite head count greater than one');
  hint ??= previous?.measurement?.evidence?.network;
  if (!resume) mkdirSync(dir);
  const summary = { schema, stage: measureOnly ? 'measure' : 'solve', resolution,
    status: 'refused', requested_heads: heads };
  try {
    const io = engine(cli, file, dir, resolution, resume);
    const data = io.geometry();
    const { revision, source_content_id, primary_vxc_path } = io.editable;
    if (previous && (previous.source_content_id !== source_content_id || previous.base.revision !== revision))
      throw Error('Source changed since measurement');
    summary.source_content_id = source_content_id;
    summary.static_copy = io.static_copy;
    const raw = measure(data);
    const image = 'base/front.png';
    if (!previous) mkdirSync(join(dir, 'base'));
    const projection = previous?.base.projection ?? front(join(dir, image), data.points, raw.extent);
    const base = summary.base = { revision, image, projection, extent: raw.extent,
      ...(previous?.base ?? io.check(primary_vxc_path, 'base', render)) };
    if (previous && render && !base.gpu) base.gpu = io.render(primary_vxc_path, 'base');
    if (readView) {
      const view = await readView(join(dir, image));
      const inferred = visualHint(view, projection);
      summary.vision = { view, ...inferred, geometry_only: { head_end: raw.head_end,
        reasons: raw.reasons, source: raw.evidence.source } };
      hint = inferred.hint;
    }
    const measurement = summary.measurement = hint ? measure(data, hint) : raw;
    if (measurement.reasons.length) summary.reasons = measurement.reasons;
    else if (measureOnly) summary.status = 'measured';
    else {
      const { solve } = await import('./solve.mjs');
      const target = heads ?? (measurement.heads / 1.08);
      Object.assign(summary, solve(io, data, measurement, target, render));
    }
  } catch (error) {
    if (previous && !summary.base) throw error;
    summary.status = 'error';
    summary.error = (error.stderr?.toString().trim() || error.message).slice(0, 1200);
  }
  if (previous) renameSync(output, join(dir, 'measurement.json'));
  summary.review_required = summary.status === 'review';
  save(output, summary);
  return summary;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { values: opts, positionals } = parseArgs({ allowPositionals: true, options: {
    'measure-only': { type: 'boolean' }, render: { type: 'boolean' }, resume: { type: 'boolean' },
    heads: { type: 'string' }, resolution: { type: 'string' }, hint: { type: 'string' },
  } });
  if (positionals.length !== 3 || (opts.resume && opts['measure-only']))
    throw Error('index.mjs <voxlet> <input.glb> <fresh-dir> [--heads n] [--resolution 56] [--render] [--hint file.json] [--measure-only | --resume]');
  const [cli, file, dir] = positionals.map(p => resolve(p));
  const summary = await solid({ cli, file, dir, render: opts.render, resume: opts.resume,
    measureOnly: opts['measure-only'], hint: opts.hint && parseHint(read(opts.hint)),
    resolution: opts.resolution === undefined ? undefined : Number(opts.resolution),
    heads: opts.heads === undefined ? undefined : Number(opts.heads) });
  if (summary.status === 'error') process.exitCode = 1;
  console.log(JSON.stringify({ output: join(dir, 'summary.json'), status: summary.status,
    heads: summary.measurement?.heads, winner: summary.winner, reasons: summary.reasons, error: summary.error }));
}
