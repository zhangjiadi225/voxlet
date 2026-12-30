// One native inspection shares a decoded pose across all markers and probes.
export function fields(value, names) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error('Expected a JSON object');
  if (!names) return;
  for (const key of Object.keys(value)) if (!names.includes(key)) throw Error('Unsupported field: ' + key);
}

export function choices(list, allowed, label) {
  if (!Array.isArray(list) || !list.length || list.some(id => !allowed.includes(id)))
    throw Error('Choose ' + label + ' from: ' + allowed.join(', '));
  return [...new Set(list)];
}

export function times(values) {
  if (!Array.isArray(values) || !values.length || values.some(t => !Number.isSafeInteger(t) || t < 0))
    throw Error('Supply nonnegative integer times_ms');
  return [...new Set(values)].sort((a, b) => a - b);
}

export function selectActor(scene, id) {
  if (!scene) throw Error('Supply a saved scene for world measurements');
  if (id === undefined && scene.actors.length === 1) return scene.actors[0];
  return choices([id], scene.actors, 'actor')[0];
}

export function observe(run, scene, actor, camera, times_ms, markers, probes) {
  const inspection = { selection: { by: 'id', actor }, views: [camera], times_ms, markers, probes, detail: 'full' };
  const result = run('entity', 'query', scene.dir, '--request', JSON.stringify({ op: 'scene', inspection }));
  if (result.scene_id !== scene.id || result.selected !== actor || result.samples.length !== times_ms.length)
    throw Error('Mismatched scene, selection or sample count');
  return result.samples.map((frame, i) => {
    const pose = frame.actors.find(p => p.actor === actor);
    if (frame.camera !== camera || frame.time_ms !== times_ms[i] ||
        pose?.asset !== scene.cast.actors[actor].asset || !pose.clip)
      throw Error('Missing playback for ' + actor + ' at ' + times_ms[i] + ' ms');
    const { clock_ms, requested_clip, clip, transitioning, variant_basis } = pose;
    return { time_ms: frame.time_ms, clock_ms, requested_clip, clip, transitioning, variant_basis,
      markers: pose.markers, probes: frame.probes };
  });
}
