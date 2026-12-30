import { constants, copyFileSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { join, relative } from 'node:path';
import { isDeepStrictEqual as equal } from 'node:util';
import { local } from './project.mjs';
import { choices, fields, observe, selectActor, times } from './scene.mjs';

function endpoint(value, actor, cast) {
  fields(value, ['actor', 'part', 'anchor', 'particle']);
  const { actor: id = actor, ...marker } = value;
  if (!Object.hasOwn(cast.actors, id) || !marker.part) throw Error('Choose an actor and marker part');
  return { actor: id, marker };
}

function measurement(name, spec, actor, cast, keyTimes) {
  fields(spec, ['first', 'second', 'min', 'max', 'times_ms']);
  const { min, max } = spec;
  if ([min, max].some(v => v !== undefined && (!Number.isFinite(v) || v < 0)) || min > max)
    throw Error('Invalid world distance range: ' + name);
  const first = endpoint(spec.first, actor, cast);
  const second = endpoint(spec.second, actor, cast);
  return { name, min, max, times_ms: times(spec.times_ms ?? keyTimes), probe: { kind: 'distance', first, second } };
}

function evaluate({ min, max }, sample) {
  const d = sample?.distance;
  if (sample?.status === 'unknown' || sample?.units !== 'world' || !Number.isFinite(d)) return 'unknown';
  if (min === undefined && max === undefined) return 'measured';
  return d < min || d > max ? 'fail' : 'pass';
}

export function motionEvidence(run, scene, request, oldActions) {
  fields(request, ['actor', 'action', 'times_ms', 'cameras', 'size', 'distances', 'compare']);
  if (request.distances !== undefined) fields(request.distances);
  if (request.compare !== undefined) fields(request.compare);
  const actor = selectActor(scene, request.actor);
  const action = scene.cast.actors[actor].action;
  if (request.action !== undefined && request.action !== action)
    throw Error('Expected ' + request.action + ' but the saved action for ' + actor + ' is ' + action);
  const ids = scene.cast.cameras.map(c => c.id);
  const cameras = choices(request.cameras ?? ids, ids, 'cameras');
  const keyTimes = times(request.times_ms);
  const compare = Object.entries(request.compare ?? {}).map(([name, values]) => {
    if (!Object.hasOwn(oldActions, name)) throw Error('Unknown original action: ' + name);
    return { action: name, times_ms: times(values) };
  });
  const distances = Object.entries(request.distances ?? {}).map(([name, spec]) =>
    measurement(name, spec, actor, scene.cast, keyTimes));
  // World probes share one physical pose, regardless of how many views we capture.
  const probes = Object.fromEntries(distances.map(d => [d.name, d.probe]));
  const allTimes = times(keyTimes.concat(distances.flatMap(d => d.times_ms)));
  const frames = observe(run, scene, actor, cameras[0], allTimes, [], probes);
  for (const f of frames) {
    // The reader includes variant_basis only for a resolved directional variant.
    f.matches = !f.transitioning && f.requested_clip === action && (f.clip === action || f.variant_basis != null);
  }
  for (const d of distances) {
    d.samples = frames.filter(f => d.times_ms.includes(f.time_ms)).map(f => {
      const sample = f.probes[d.name];
      return { ...sample, time_ms: f.time_ms, status: f.matches ? evaluate(d, sample) : 'unknown' };
    });
  }
  const playback = frames.map(({ markers, probes, ...clock }) => clock);
  return { actor, action, cameras, size: request.size, times_ms: keyTimes, playback, distances, compare, oldFrames: [] };
}

export function keyFrames({ cameras, times_ms, size }) {
  return times_ms.flatMap(time_ms => cameras.map(camera => ({ camera, time_ms, size })));
}

export function preview(run, root, query, revision, args = []) {
  const frame = run('entity', 'query', root, ...args, '--request', JSON.stringify(query));
  if (frame.revision !== revision || frame.time_ms !== (query.time_ms ?? 0) ||
      (query.size && !equal(frame.size, query.size))) throw Error('Preview revision, time or size mismatch');
  return { file: local(root, frame.image.path), frame };
}

// preview_cpu writes to the scene's reviews directory. The three saved scene
// files are self-contained, so use a private copy for the read-only original.
export function compareFrames(run, out, original, scene, motion, oldActions, checkpoint) {
  if (!motion.compare.length) return;
  const { actor, cameras, size, oldFrames } = motion;
  const dir = mkdtempSync(join(out, 'original-'));
  try {
    for (const name of ['cast.json', 'locations.json', 'scene.vxc'])
      copyFileSync(local(original.dir, name), join(dir, name));
    for (const { action, times_ms } of motion.compare) {
      for (const sample of keyFrames({ times_ms, cameras, size })) {
        const query = { ...sample, op: 'preview_cpu', actor, action };
        const view = s => s.cast.cameras.find(c => c.id === sample.camera);
        if (!original.actors.includes(actor) || !equal(view(original), view(scene)) || oldActions[action] === 'removed') {
          oldFrames.push({ query, status: 'unmatched' });
        } else {
          const a = preview(run, dir, query, original.id);
          const b = preview(run, scene.dir, query, scene.id);
          const base = 'original-' + oldFrames.length + '.png';
          copyFileSync(a.file, join(out, base), constants.COPYFILE_EXCL);
          const same = readFileSync(a.file).equals(readFileSync(b.file));
          oldFrames.push({ query, size: b.frame.size, base, candidate: relative(out, b.file),
            status: same ? 'same' : 'changed' });
        }
        checkpoint();
      }
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
