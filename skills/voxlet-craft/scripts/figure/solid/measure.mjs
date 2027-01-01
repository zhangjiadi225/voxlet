import { rank, sections, peakEstimate } from './profile.mjs';
import { interfaceRows, interfaceChoices } from './junction.mjs';
import { extent } from './view.mjs';
import { appearanceSupport } from './appearance.mjs';
import { horizontalArms, centralSupport } from './horizontal.mjs';

export function parseHint(hint) {
  if (!hint || !(Number.isFinite(hint.head_end) && hint.head_end > 0 && hint.head_end < 1) ||
      (hint.eye_line !== undefined && !(Number.isFinite(hint.eye_line) && hint.eye_line > 0 && hint.eye_line < hint.head_end)) ||
      (hint.confidence !== undefined && !(Number.isFinite(hint.confidence) && hint.confidence >= 0 && hint.confidence <= 1)))
    throw Error('Expected fractional head_end with optional eye_line and confidence');
  return { head_end: hint.head_end, eye_line: hint.eye_line, confidence: hint.confidence ?? 0.5 };
}

const pointAt = (points, t, u) => points.reduce((a, p) => Math.abs(u(p) - t) < Math.abs(u(a) - t) ? p : a);
const landmark = p => ({ part: p.part, patch: p.patch, id: p.id, pos: p.pos });
const groupBy = (points, field) => {
  const map = new Map();
  for (const p of points) if (p[field] != null) {
    if (!map.has(p[field])) map.set(p[field], []);
    map.get(p[field]).push(p);
  }
  return map;
};

export function measure({ points, parts, limbs, islands }, hint) {
  const b = extent(points);
  if (!b.height || !b.depth || !b.width) throw Error('Need an upright three-dimensional subject');
  const u = p => (b.high - p.pos[2]) / b.height;
  const top = pointAt(points, 0, u), sole = pointAt(points, 1, u);
  const describe = list => {
    const box = extent(list);
    return { count: list.length, start: (b.high - box.high) / b.height, end: (b.high - box.low) / b.height,
      width: box.width / b.height, depth: box.depth / b.height, center_x: box.center_x, center_y: box.center_y };
  };
  const groups = Object.entries(parts).map(([part, group]) => ({ part, node: group.index,
    name: group.name, label: group.label, attachment: group.attachment, parent: group.parent,
    ...describe(Object.values(group.points)) }));
  const roles = [...groupBy(points, 'skin')].map(([label, list]) => ({ label, ...describe(list) }));
  const byJoint = groupBy(points, 'joint');
  const joints = [...byJoint].map(([joint, list]) => ({ joint, ...describe(list) }));
  const profile = sections(points, b);
  const learned = rank(profile.rows);
  const normals = interfaceRows(points, b);
  const junction = normals && peakEstimate(interfaceChoices(normals), [4, 4, 4, 4]);
  // Independent geometry cues have equal weights. Combine the learned
  // width/depth profile only if both place the transition in the same band.
  const agrees = !!junction && Math.abs(junction.head_end - learned.head_end) <= .04;
  const geometry = junction ? { ...junction, head_end: agrees
    ? .75 * junction.head_end + .25 * learned.head_end : junction.head_end } : learned;
  const candidates = [];
  function add(kind, list, source) {
    // A mesh or root joint that owns the entire cloud supplies no separate head evidence.
    if (!list?.length || list.length === points.length) return;
    const box = describe(list);
    if (box.start > 0.12 || box.end < 0.16 || box.count < Math.max(20, points.length * 0.04) ||
        box.width < 0.10 || box.depth < 0.09 || Math.abs(box.center_x - b.center_x) > 0.27 * b.height) return;
    // A joint can drive both a complete skin and several separate hats,
    // hairpieces or other attachments. Prefer the chin on the body mesh.
    // Keep the FULL joint extent for the independently reported lower edge.
    const objects = groupBy(list, 'part');
    const bodies = objects.size < 2 ? [] : groups.filter(g => {
      const subset = objects.get(g.part);
      if (!subset || subset.length < Math.max(24, list.length*.06)) return false;
      const face = describe(subset);
      return g.end > .72 && g.end-face.end > .11 && face.end-face.start > .14 &&
        face.width > .1 && face.depth > .09;
    });
    const core = bodies.length === 1 ? bodies[0].part : undefined;
    const cut = core ? objects.get(core) : list;
    const axis = core ? describe(cut) : box;
    // A landmark on the front midline is distinct from a low hair tail.
    // A small trimmed fraction tolerates loose or noisy triangles.
    const mid = cut.filter(({ pos }) => Math.abs(pos[0] - axis.center_x) <= axis.width * b.height * 0.22 &&
      pos[1] <= axis.center_y + axis.depth * b.height * 0.10).sort((a, b) => u(a) - u(b));
    if (mid.length < 10) return;
    // A beard or a chin strap can be the bottom of the front strip while
    // a much broader underside continues behind it. Only replace this pin
    // with a real sample when several interior depth bins agree on a floor.
    const front = mid[Math.floor(0.997 * (mid.length - 1))];
    const bins = Array(4).fill(null);
    for (const q of cut) {
      const [x, y] = q.pos;
      const i = Math.floor(((y-axis.center_y)/(axis.depth*b.height)+.1)*10);
      if (i < 0 || i >= bins.length || !(q.normal?.[2] < -.64) ||
          Math.abs(x-axis.center_x) > .24*axis.width*b.height) continue;
      if (!bins[i] || u(q) > u(bins[i])) bins[i] = q;
    }
    const floors = bins.filter(Boolean).sort((a, b) => u(a)-u(b));
    const floor = floors[Math.floor(floors.length/2)];
    const supported = floor && floors.filter(q => Math.abs(u(q)-u(floor)) < .018).length >= 3 &&
      u(front)-u(floor) > .045 && u(floor) > .65*u(front);
    const p = supported ? floor : front, t = u(p);
    if (t < 0.17 || t > 0.68 || (box.end > .84 && !supported && !core)) return;
    candidates.push({ kind, source, head_end: t, piece_end: box.end, box, core, front_end: u(front),
      interior_floor: supported ? floors.map(u) : undefined,
      strip_samples: mid.length, pin: landmark(p), piece_pin: landmark(pointAt(list, 1, u)) });
  }
  for (const group of groups) if (group.label === 'head')
    add('named_piece', Object.values(parts[group.part].points), group.part);
  add('named_weights', points.filter(p => p.skin === 'head'), 'head');
  for (const [joint, list] of byJoint) add('joint_cluster', list, joint);
  for (const [part, group] of Object.entries(parts)) if (!group.label)
    add('mesh_cluster', Object.values(group.points), part);

  const reasons = [];
  if (groups.filter(p => p.label === 'head' && p.start < 0.08 && p.end > 0.2).length > 1)
    reasons.push('multiple_head_pieces');
  const aspect = [b.width / b.height, b.depth / b.height];
  if (points.length < 250 || aspect.some(v => v < 0.06 || v > 2.2) || profile.empty > 5 ||
      points.some(p => p.radius > b.height / 2))
    reasons.push('insufficient_upright_surface');
  if ([...groups, ...roles].some(g => (g.label === 'head' && g.start > 0.42) ||
      (g.label === 'foot' && g.end < 0.56))) reasons.push('inconsistent_upright_landmarks');
  const piece = candidates.find(c => c.kind === 'named_piece');
  const weights = candidates.find(c => c.kind === 'named_weights');
  const headChild = piece && parts[piece.source]?.attachment === 'head';
  const named = headChild && weights ? weights : piece ?? weights;
  const input = hint && parseHint(hint);
  // An overhanging hat can produce the largest drop in depth above the
  // chin. Check an independent front saddle or a matching vision hint on
  // a top-connected skin/mesh cluster before trusting a distant peak.
  const corroborated = candidates.filter(c => {
    const k = Math.round(c.head_end * profile.rows.length);
    const front = i => profile.rows[i][2];
    // An independent rigid child on that very joint, or a repeated
    // interior floor, can confirm a cranial cluster without any names.
    const structural = c.kind === 'joint_cluster' && (c.interior_floor ||
      groups.some(g => g.parent === c.source && g.start < .15 && g.end <= .88));
    return structural || Math.abs(c.head_end - geometry.head_end) <= 0.085 || c.core !== undefined ||
      (c.box.start < 0.03 && Math.min(front(k - 5), front(k + 5)) - front(k) > 0.025) ||
      (input?.confidence >= 0.35 && Math.abs(c.head_end - input.head_end) < 0.065);
  });
  const cluster = corroborated.find(c => c.kind === 'joint_cluster') ?? corroborated[0];
  const selected = named ?? cluster;
  const predicted = selected?.head_end ?? geometry.head_end;
  const support = geometry.local_mass;
  const distance = Math.abs(predicted - geometry.head_end);
  const network = input && { ...input, distance: Math.abs(input.head_end - predicted) };
  // Neither fitted mass nor the evidence grade is a calibrated probability.
  // A hint cannot move a measured semantic pin, bypass a bad pose or create
  // a head where there is no independent geometric evidence.
  if (network) network.consistent = network.confidence >= 0.35 && network.distance <= 0.065;
  if (named && distance > 0.16 && support >= 0.58) reasons.push('semantic_profile_conflict');
  if (!selected && candidates.some(c => c.box.start < 0.03)) reasons.push('cluster_profile_conflict');
  const attachedToCluster = c => {
    if (c.kind !== 'mesh_cluster' || cluster?.kind !== 'joint_cluster') return false;
    if (parts[c.source].parent === cluster.source) return true;
    if (!cluster.core) return false;
    const mesh = Object.values(parts[c.source].points);
    return mesh.filter(p => p.joint === cluster.source).length > .80*mesh.length;
  };
  if (!named && corroborated.some(c => !attachedToCluster(c) && Math.abs(c.head_end - predicted) > 0.09))
    reasons.push('ambiguous_head_clusters');
  if (candidates.some(c => c.kind === 'named_weights' && Math.abs(c.head_end - predicted) > 0.09))
    reasons.push('node_skin_conflict');
  // Both geometry estimators can see the same false peak on a shoulder pad.
  const strongAgreement = agrees && support >= .5 && learned.local_mass >= .35;
  if (!selected && (support < 0.46 || (support < 0.68 && !network?.consistent && !strongAgreement)))
    reasons.push('uncertain_profile');
  if (!selected && network && network.distance > 0.10 && network.confidence > 0.6)
    reasons.push('vision_profile_conflict');
  const t = !selected && network?.consistent ? predicted + 0.35 * network.confidence * (network.head_end - predicted) : predicted;
  const horizontal = !byJoint.size && !roles.length ? horizontalArms(points,b) : undefined;
  const central = !selected && !network?.consistent && !reasons.length && horizontal ?
    centralSupport(points,b,horizontal,t) : undefined;
  const appearance_group = !selected && !network?.consistent && !horizontal && !byJoint.size && !roles.length &&
    !reasons.length ? appearanceSupport(islands,b,t) : undefined;
  const supportPin = central ?? appearance_group;
  const pin = selected?.pin ?? landmark(supportPin ? points.find(p=>p.id===supportPin.id) : pointAt(points, t, u));
  const head_end = (b.high - pin.pos[2]) / b.height;
  if (Math.abs(head_end - (appearance_group?.t ?? predicted)) > 0.045) reasons.push('missing_surface_at_cut');
  const source = selected?.kind ?? (network?.consistent ? 'profile_and_hint' : 'profile');
  const headParts = selected ? groups.filter(g => g.start < head_end && g.end <= .88 &&
    (g.attachment === 'head' || (selected.kind === 'joint_cluster' && g.parent === selected.source)))
    .map(g => g.part) : [];
  const attachmentPoints = headParts.flatMap(id => Object.values(parts[id].points));
  const bottom = attachmentPoints.length ? pointAt(attachmentPoints, 1, u) : null;
  const extendsHead = bottom && u(bottom) > selected.piece_end;
  return { extent: b, head_end, piece_end: extendsHead ? u(bottom) : selected?.piece_end ?? null,
    attached_head_parts: headParts, heads: 1 / head_end,
    evidence: { source, groups, roles, joints, limbs, candidates, geometry, learned, junction, agrees, network, horizontal, central, appearance_group }, profile,
    confidence: reasons.length ? 'refuse' : named && distance <= 0.085 ? 'strong' : 'moderate',
    reasons, pins: { top: landmark(top), head_end: pin, sole: landmark(sole),
      piece_end: extendsHead ? landmark(bottom) : selected?.piece_pin },
    convention: 'Z up, sample centers, central lower edge with interior floor check over full height' };
}
