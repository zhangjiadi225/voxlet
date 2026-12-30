import { readFileSync, realpathSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';
import { isDeepStrictEqual as equal } from 'node:util';

export const read = path => JSON.parse(readFileSync(path, 'utf8'));

export function local(root, path) {
  const file = realpathSync(resolve(root, path));
  if (!file.startsWith(realpathSync(root) + sep)) throw Error('Outside project: ' + path);
  return file;
}

// Let the native reader verify the snapshot, policy, products and source revision.
// Only then use the saved document, never a guessed export or the newest file.
export function openProject(run, root, rep, operation) {
  const args = operation ? ['--draft', operation] : [];
  const { evidence, revision } = run('entity', 'query', root, ...args, '--request', '{"op":"checks"}');
  const { repository } = read(local(root, 'entity-build.json'));
  const entry = operation && repository.operations[operation];
  const record = operation ? entry.candidate : repository.history.at(-1);
  const snapshot = read(local(root, 'records/' + record + '.json'));
  const { build, report } = snapshot;
  if (revision !== report.revision || report.policy_id !== evidence.policy_id ||
      !equal(report.artifacts, evidence.artifacts) || (operation && entry.state !== 'draft'))
    throw Error('Project changed. Inspect again.');
  const file = local(root, 'sources/' + revision + '.json');
  const source = read(file);
  const representations = Object.keys(build.representations);
  if (!rep && representations.length === 1) rep = representations[0];
  const product = build.representations[rep];
  if (product?.asset?.revision !== revision) throw Error('Choose rep: ' + representations.join(', '));
  const checks = Object.fromEntries(Object.entries(evidence.checks).map(([k, v]) => [k, v.status]));
  const drafts = Object.entries(repository.operations).filter(([, v]) => v.state === 'draft').map(([id]) => id);
  const summary = {
    entity: source.entity_id, revision, record, operation, baseRevision: entry?.base_revision,
    rep, source: relative(root, file), playback: product.vxc_path, pack: product.asset.pack_path,
    policy: report.policy_id, checks, drafts, approved: snapshot.approved,
    calibration: snapshot.calibration_revision,
  };
  return { root, source, summary, product, evidence, args, policy: snapshot.goals ?? repository.policy };
}

export function sceneInfo(dir, project) {
  const { stage, id } = read(local(dir, 'cast.json'));
  const { entity, rep, revision } = project.summary;
  const assets = Object.entries(stage.cast.assets).filter(([key, asset]) => {
    const src = stage.sources[key];
    return asset.rep === rep && src?.entity_id === entity && src.revision === revision &&
      (!asset.revision || asset.revision === revision) && src.artifact === project.product.asset.artifact;
  }).map(([key]) => key);
  const actors = Object.entries(stage.cast.actors).filter(([, a]) => assets.includes(a.asset)).map(([k]) => k);
  if (!actors.length) throw Error('No matching scene actor at revision ' + revision + ' in ' + dir);
  return { dir, id, actors, cast: stage.cast, file: local(dir, 'scene.vxc') };
}

// Report changed JSON pointers. A drawing or key sequence is one change,
// regardless of its pixel count. Keep the complete list on disk.
export function differences(a, b, path = '', result = []) {
  if (equal(a, b)) return result;
  if (a && b && typeof a === 'object' && typeof b === 'object' && !Array.isArray(a) && !Array.isArray(b)) {
    for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const pointer = path + '/' + key.replaceAll('~', '~0').replaceAll('/', '~1');
      if (!Object.hasOwn(a, key) || !Object.hasOwn(b, key)) result.push(pointer);
      else differences(a[key], b[key], pointer, result);
    }
  } else result.push(path);
  return result;
}

// Ignore the image digest, but compare the actual per-beat source selection,
// transforms, clipping, visible runs and occluders, including the rest pose.
export function geometry(project) {
  const { frames } = read(local(project.root, project.product.asset.locations_path));
  return frames.map(({ image_id, ...frame }) => frame);
}
