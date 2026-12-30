import { choices, fields, observe, selectActor, times } from './scene.mjs';

// Same precedence as Action::track. Keep independent key times intact.
function track(action, rep, id) {
  const explicit = action.representation_tracks?.[rep]?.[id] ?? action.tracks?.[id];
  if (explicit) return explicit;
  const angles = action.angles_deg?.[id];
  if (angles) return { kind: 'angle', keys: action.beats_ms.map((ms, i) => ({ ms, deg: angles[i] })) };
}

function describe(source, rep, parts, actions) {
  const nodes = source.representations[rep].nodes;
  const chain = new Set();
  for (let part of parts) {
    while (part && !chain.has(part)) {
      chain.add(part);
      part = source.parts[part].parent;
    }
  }
  const rig = Object.fromEntries([...chain].map(id => {
    const { parent, role, side, limits_deg } = source.parts[id];
    const { offset, axis, anchors, patches, binding } = nodes[id];
    // An axis enables angle tracks. Only limits constrain a full transform to a hinge.
    const rotation_dof = limits_deg ? Number(limits_deg[0] !== limits_deg[1]) : 3;
    return [id, { parent, role, side, offset, axis, limits_deg, rotation_dof, binding, anchors,
      patches: parts.includes(id) ? Object.keys(patches) : undefined }];
  }));
  if (actions === undefined) return { rig };
  const selected = choices(actions, Object.keys(source.actions), 'actions');
  const keys = Object.fromEntries(selected.map(name => {
    const action = source.actions[name];
    const tracks = [...chain].map(id => [id, track(action, rep, id)]).filter(([, t]) => t);
    return [name, { looped: action.looped, tracks: Object.fromEntries(tracks) }];
  }));
  return { rig, keys };
}

const axes = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
function bounds(probes, prefix) {
  const results = axes.map((_, i) => probes[prefix + i]);
  for (const r of results) {
    if (!Array.isArray(r?.span) || r.span.length !== 2 || !r.span.every(Number.isFinite))
      return { status: 'unknown', reason: r?.reason ?? 'No measurable surface' };
  }
  return { min: results.map(r => r.span[0]), max: results.map(r => r.span[1]),
    size: results.map(r => r.span[1] - r.span[0]) };
}

function worldPoint(markers, id, anchor) {
  const sample = markers.find(({ marker }) => marker.part === id && (marker.anchor ?? null) === anchor);
  if (sample?.world?.length !== 3 || !sample.world.every(Number.isFinite))
    throw Error('Missing world marker on ' + id);
  return sample.world;
}

export function inspectSpace(run, project, scene, request) {
  fields(request, ['parts', 'actions', 'actor', 'camera', 'times_ms', 'patches', 'probes']);
  if (request.probes !== undefined) fields(request.probes);
  const { source, summary: { rep } } = project;
  const art = source.representations[rep];
  if (art.kind !== 'surface') throw Error('Choose a surface representation for space');
  const parts = choices(request.parts, Object.keys(art.nodes), 'parts');
  const local = describe(source, rep, parts, request.actions);
  if (!scene) {
    if (Object.keys(request).some(k => !['parts', 'actions'].includes(k)))
      throw Error('Supply baseScene for world measurements');
    return local;
  }
  const actor = selectActor(scene, request.actor);
  const cameras = scene.cast.cameras.map(c => c.id);
  const camera = choices([request.camera ?? cameras[0]], cameras, 'camera')[0];
  const markers = [];
  const probes = { ...request.probes };
  let index = 0;
  function measure(subject) {
    const prefix = 'bounds_' + index++ + '_';
    axes.forEach((axis, i) => {
      if (Object.hasOwn(probes, prefix + i)) throw Error('Reserved probe name: ' + prefix + i);
      probes[prefix + i] = { kind: 'span', subject: { actor, ...subject }, axis };
    });
    return prefix;
  }
  const plan = parts.map(part => {
    const anchors = Object.keys(art.nodes[part].anchors);
    markers.push({ part }, ...anchors.map(anchor => ({ part, anchor })));
    return { part, anchors, prefix: measure({ part }), patches: new Map() };
  });
  for (const entry of request.patches ?? []) {
    fields(entry, ['part', 'patch']);
    const item = plan.find(p => p.part === entry.part);
    if (!item || !Object.hasOwn(art.nodes[item.part].patches, entry.patch))
      throw Error('Choose an existing patch on a selected part');
    item.patches.set(entry.patch, measure(entry));
  }
  const frames = observe(run, scene, actor, camera, times(request.times_ms ?? [0]), markers, probes);
  const samples = frames.map(({ markers, probes, ...clock }) => ({
    ...clock,
    parts: Object.fromEntries(plan.map(({ part, anchors, prefix, patches }) => [part, {
      pivot: worldPoint(markers, part, null),
      anchors: Object.fromEntries(anchors.map(id => [id, worldPoint(markers, part, id)])),
      bounds: bounds(probes, prefix),
      patches: patches.size ? Object.fromEntries([...patches].map(([k, p]) => [k, bounds(probes, p)])) : undefined,
    }])),
    probes: request.probes && Object.fromEntries(Object.keys(request.probes).map(k => [k, probes[k]])),
  }));
  return { ...local, actor, placement: scene.cast.actors[actor], cameras: scene.cast.cameras,
    world: { camera, samples } };
}
