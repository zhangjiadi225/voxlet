import { assembly, proportions } from '../../figure.mjs';
import { coupled } from './coupled.mjs';
import { fitStations } from './fit.mjs';
import { armStations, onArm } from './limbs.mjs';
import { rodStations } from './rods.mjs';

// A patch may contain several skin groups at the exact same height.
// Classify the original IDs once. Never use a trial's moved point as input.
function split(data, m, params, head, armIds, rodIds) {
  const { center_x, center_y, high, height } = m.extent;
  const separate = params?.shoulder !== undefined || params?.contact;
  const upper = [], body = [], arms = [], tool = [];
  const hands = new Map(params?.hands?.map(g => [g.key + ':' + g.id, { g, targets: [] }]));
  for (const { part, patch, points } of data.patches) {
    const domains = new Map();
    for (const p of points) {
      const group = rodIds?.has(p.id) ? tool : separate && head.has(p.id) ? upper :
        hands.get('armRoot:' + p.armRoot)?.targets ?? hands.get('grip:' + p.grip)?.targets ??
        (params?.contact && (armIds?.has(p.id) || onArm(p, data.parts)) ? arms : body);
      if (!domains.has(group)) domains.set(group, []);
      domains.get(group).push(p);
    }
    for (const [group, domain] of domains) {
      if (params && group === body && domain.every(p => (high - p.pos[2]) / height >= 1 - params.hold)) continue;
      const region = domain.length === points.length ? { kind: 'all' }
        : { kind: 'points', ids: domain.map(p => p.id).sort() };
      group.push({ kind: 'surface', source: { rep: 'solid', part, patch, region },
        origin: [center_x, center_y, high], unit: height, right: [1, 0, 0], down: [0, 0, -1] });
    }
  }
  return { upper, body, arms, hands, tool };
}

function shared(data, m, heads, params, head, upper, body) {
  const h = m.head_end, ratio = 1 / (heads * h);
  let stations = [{ id: 'crown', at: 0 }, { id: 'chin', at: h }];
  let match_head;
  if (params?.uniform) {
    for (const station of stations) station.width = station.depth = [1, ratio];
  } else if (params?.head_weight) {
    stations = fitStations(data, m, heads, params, head);
  } else if (params) {
    const { join, hold, trunk, width, depth } = params;
    const stop = h + (1 - h) * join;
    const foot = 1 - hold;
    const margin = (foot - stop) * 0.012;
    if (join > 0) stations.push({ id: 'join', at: stop });
    match_head = { through: stations.at(-1).id, margin };
    const blend = stop + margin;
    const mid = blend + (foot - blend) * 0.5;
    stations.push({ id: 'trunk', at: mid, to: mid + blend * (ratio - 1) * trunk,
      width: [1, 1 + (ratio - 1) * width], depth: [1, 1 + (ratio - 1) * depth] });
    stations.push({ id: 'foot', at: foot, to: foot });
  }
  stations.push({ id: 'sole', at: 1, rigid_from_previous: !!params && !params.uniform });
  const groups = [{ targets: body }];
  if (params?.shoulder !== undefined) {
    const breadth = [1, 1 + params.shoulder * (ratio - 1)];
    for (const s of stations) if (s.id === 'crown' || s.id === 'chin' || s.id === 'join') {
      s.width = s.depth = breadth;
      if (s.id === 'join') s.to = s.at * ratio;
    }
    match_head = undefined;
    groups.unshift({ targets: upper, head_piece: { span: [0, Math.max(h, m.piece_end ?? h)] } });
  }
  return { kind: 'full_body', heads, match_head, stations, groups };
}

export function design(data, m, heads, params, operation_id, base_revision, head, contacts, fields = {}) {
  const armIds = params?.horizontal ? fields.across?.ids : undefined;
  const rodIds = params?.rod ? new Set(fields.tools[params.rod.index].points.map(p => p.id)) : undefined;
  const { upper, body, arms, hands, tool } = split(data, m, params, head, armIds, rodIds);
  const designs = [];
  const add = (targets, stations) => {
    if (targets.length) designs.push({ kind: 'portrait', stations, groups: [{ targets }] });
  };
  let parent;
  if (params?.contact) {
    const fields = coupled(data, m, heads, params, head, contacts, armIds);
    parent = { kind: 'portrait', stations: fields[1] };
    [upper, arms, body].forEach((targets, k) => add(targets, fields[k]));
  } else {
    const shape = shared(data, m, heads, params, head, upper, body);
    designs.push(shape);
    parent = { kind: shape.kind, heads, match_head: shape.match_head, stations: shape.stations };
  }
  for (const { g, targets } of hands.values()) {
    const base = g.strength != null && proportions(parent).task.input.stations;
    add(targets, armStations(g, base));
  }
  if (tool.length) add(tool, rodStations(proportions(parent).task.input.stations,params.rod));
  return assembly({ kind: 'assembly', operation_id, base_revision, designs });
}
