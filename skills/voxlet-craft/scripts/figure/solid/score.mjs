import assert from 'node:assert/strict';
import { isDeepStrictEqual } from 'node:util';
import { audit, interfaces, stats } from '../contacts.mjs';
import { extent } from './view.mjs';
import { armShape, grips, onArm } from './limbs.mjs';
import { separation } from './contacts.mjs';
import { attachedIslands } from './islands.mjs';
import { onShelf, shoulders } from './horizontal.mjs';
import { rodError, rods } from './rods.mjs';

// Loss is a dimensionless engineering objective, not a learned aesthetic
// score. Geometry errors are fractions of original height. Coverage and
// seam terms use normalized distances or a sample-count denominator.
export const weights = { head_views: 4, foot_shift: 2, lateral: 0.35, excess_span: 1.25, lost_contacts: 0.20,
  added_contacts: 0.15, spacing: 0.05, disc_gap: 0.25, arm_rms: 1.5, weak_seam: 0.10,
  shared_gap: 4, end_error: 1.1, normal: .65, hand_rms: 2.5, attachment_rms: 1.5,
  shoulder_loss: .2, shoulder_gap: 4, rod_bend: 4 };

export function scoreLoss(terms) {
  return Object.entries(weights).reduce((loss, [name, w]) => {
    const value = terms[name];
    if (!Number.isFinite(value) || value < 0) throw Error('Invalid score term: ' + name);
    return loss + w * value;
  }, 0);
}

export function regions(data, m) {
  // Keep labels fixed on original sample IDs. A displacement never changes
  // which surface is considered head, hand, body or foot.
  const candidate = m.evidence.candidates.find(c =>
    c.kind === m.evidence.source && c.pin.id === m.pins.head_end.id);
  const { high, height } = m.extent;
  const head = [], feet = [], body = [], sets = new Map();
  const single = Object.keys(data.parts).length === 1;
  const joints = data.points.some(p => p.joint !== undefined);
  for (const p of data.points) {
    const t = (high - p.pos[2]) / height;
    const isHead = candidate?.kind === 'named_piece' || candidate?.kind === 'mesh_cluster'
      ? p.part === candidate.source : candidate?.kind === 'named_weights' ? p.skin === 'head'
      : candidate?.kind === 'joint_cluster' ? p.joint === candidate.source :
        t <= m.head_end && (!m.evidence.central || !onShelf(p,m.extent,m.evidence.horizontal));
    const isFoot = p.skin === 'foot' || t >= 0.945;
    if (isHead || m.attached_head_parts?.includes(p.part)) head.push(p);
    else if (isFoot) feet.push(p);
    else body.push(p);
    const label = p.skin ?? ('joint_' + (p.joint ?? 'mixed'));
    const field = p.grip === undefined ? label : 'hand_' + p.grip;
    const key = joints ? (single ? field : p.part + ':' + field)
      : !single ? p.part : isHead ? 'upper' : isFoot ? 'lower' : 'trunk';
    if (!sets.has(key)) sets.set(key, []);
    sets.get(key).push(p.id);
  }
  const grouped = d => Object.fromEntries([...sets].map(([key, ids]) =>
    [key, { points: Object.fromEntries(ids.map(id => [id, d.byId.get(id)])) }]));
  const attachments = attachedIslands(data,m,new Set(head.map(p => p.id)));
  const known = body.filter(p => onArm(p, data.parts));
  const across = !known.length && shoulders(data,body,m.extent,m.evidence.horizontal);
  const tools = rods(data.islands,m.extent);
  return { head, feet, body, attachments, sets, grouped, seams: interfaces(grouped(data)),
    arm: across ? across.arm : known, across, tools,
    contact_basis: joints ? (single ? 'skin_groups' : 'nodes_and_skin') : single ? 'geometric_bands' : 'mesh_nodes' };
}

const distance = (a, b) => Math.hypot(...a.map((v, i) => v - b[i]));

// Independent -30° diagnostic. Rasterize the projected disc unions in the
// registered frame without recentering or tuning. It includes radius changes,
// but does not model normals, occlusion by other parts or the GPU lighting.
function holdout(head, out, [x, y, z], height, ratio) {
  function mask(points, scale) {
    const occupied = new Set();
    const s = 192 * scale / height;
    for (const { pos, radius } of points) {
      const u = s * ((pos[0] - x) * Math.sqrt(3) - (pos[1] - y)) / 2;
      const v = s * (z - pos[2]), r = s * radius;
      for (let j = Math.floor(v - r); j <= v + r; j++) {
        for (let i = Math.floor(u - r); i <= u + r; i++) {
          if ((i + 0.5 - u) ** 2 + (j + 0.5 - v) ** 2 <= r * r) occupied.add(i + '/' + j);
        }
      }
    }
    return occupied;
  }
  const ideal = mask(head, ratio), measured = mask(head.map(p => out.byId.get(p.id)), 1);
  let intersection = 0;
  for (const key of measured) if (ideal.has(key)) ++intersection;
  const union = ideal.size + measured.size - intersection;
  return { angle: -30, pixels_per_height: 192, intersection, union, iou: union ? intersection / union : null };
}

export function reviewer(data, m, target, { head, feet, body, attachments, arm, across, tools, grouped, seams, contact_basis }) {
  if (!head.length || !feet.length || !body.length) throw Error('Insufficient independent body bands');
  const { high, height, low, center_x, center_y } = m.extent;
  const ratio = m.heads / target;
  const hands = grips(arm);
  // A rigid child can straddle head-height rows while following the trunk.
  // Keep it out of head motion and report its residual independently.
  const mounts = Object.entries(data.parts).filter(([,part])=>part.attachment==='torso');
  const prior = new Map(seams.map(({ a, b, edges }) => [a + '/' + b, new Set(edges.map(([p]) => p.id))]));
  const contacts = seams.reduce((n, s) => n + s.edges.length, 0);

  return ({ data: out, result }) => {
    const box = extent(out.points);
    const observed = box.height / (box.high - out.byId.get(m.pins.head_end.id).pos[2]);
    const pin_error = Math.max(Math.abs(box.high - high), Math.abs(box.low - low)) / height;
    assert.ok(pin_error <= 1e-5 && Math.abs(observed - target) <= 2e-5, 'Unregistered height or head count');
    for (const p of data.points) {
      const q = out.byId.get(p.id);
      assert.ok(q && p.patch === q.patch && p.part === q.part && isDeepStrictEqual(q.material, p.material),
        'A source sample, patch or material was lost');
    }
    const sources = result.shape_summary.map(s => s.source);
    const volume = [Math.min(...sources.map(s => s.sampled_volume_ratio[0])),
      Math.max(...sources.map(s => s.sampled_volume_ratio[1]))];
    assert.ok(volume[0] > 0 && Number.isFinite(volume[1]), 'Unstable local volume');
    const disc_gap = Math.max(...sources.map(s => s.worst_disc_shortfall?.major_shortfall ?? 0)) / height;
    const parts = grouped(out), checks = seams.map(({ a, b, edges }) => ({
      a, b, ...audit(edges, parts[a].points, parts[b].points),
    }));
    const newly_close = interfaces(parts).map(({ a, b, edges }) => ({ a, b,
      count: edges.filter(([p]) => !prior.get(a + '/' + b)?.has(p.id)).length })).filter(r => r.count);
    const opened = checks.reduce((n, e) => n + e.opened, 0);
    const added = newly_close.reduce((n, e) => n + e.count, 0);
    const spacing = Math.max(0, ...checks.map(e => e.spacing.p95));
    const support = separation(seams, out, height);
    const origin = [center_x, center_y, high];
    const deltas = head.map(p => p.pos.map((v, i) =>
      (out.byId.get(p.id).pos[i] - (origin[i] + ratio * (v - origin[i]))) / height));
    // Orthographic displacements of corresponding samples, not images.
    // The last angle is never passed to the objective or the tuner.
    const projected = degrees => {
      const a = Math.PI * degrees / 180;
      return Math.sqrt(deltas.reduce((s, [dx, dy, dz]) =>
        s + (dx * Math.cos(a) + dy * Math.sin(a)) ** 2 + dz ** 2, 0) / deltas.length);
    };
    const views = [0, 45, 90].map(projected);
    const foot_shift = stats(feet.map(p => distance(p.pos, out.byId.get(p.id).pos) / height));
    const lateral = stats(body.map(({ pos, id }) => {
      const q = out.byId.get(id).pos;
      return Math.hypot(q[0] - pos[0], q[1] - pos[1]) / height;
    }));
    const arm_shape = armShape(arm, out, m.extent);
    const rigid_mounts = mounts.map(([part,item])=>({part,...armShape(Object.values(item.points),out,m.extent)}));
    const hand_shapes = hands.map(([id, points]) => ({ id, ...armShape(points, out, m.extent) }));
    // A small limb can detach while the average over a large head looks fine.
    const weak_seam = Math.max(0, ...checks.map(e => (e.opened - 0.15*e.spacing.n) / Math.max(24, e.spacing.n)));
    // A narrow hanging decoration can be an extreme point yet carry
    // almost no weight in the RMS over the whole face.
    const end = m.pins.piece_end;
    const end_error = end ? Math.abs(out.byId.get(end.id).pos[2] - high + ratio*(high-end.pos[2]))/height : 0;
    const attachment_rms = Math.max(0, ...attachments.map(group => armShape(group,out,m.extent).rms));
    const shoulder = across ? across.inspect(out) : undefined;
    const shafts = tools.map(tool => rodError(tool,out,m.extent));
    const terms = { shoulder_loss: shoulder ? shoulder.opened/shoulder.contacts : 0,
      shoulder_gap: shoulder?.support.shared_vertex?.max ?? 0,
      rod_bend: Math.max(0,...shafts.map(r=>r.rms)), arm_rms: arm_shape?.rms ?? 0, weak_seam, end_error, attachment_rms,
      hand_rms: Math.max(0, ...hand_shapes.map(g => g.rms)),
      shared_gap: support.shared_vertex?.max ?? 0, normal: support.unconfirmed?.normal.p95 ?? 0,
      head_views: Math.max(...views), foot_shift: foot_shift.max, lateral: lateral.p95,
      excess_span: Math.max(0, lateral.p95 - 0.05),
      lost_contacts: opened / Math.max(1, contacts), added_contacts: added / Math.max(contacts, 0.02 * box.count),
      // Center spacing can grow without bound when an unattached surface
      // slides. Keep raw values and penalize normal separation independently.
      spacing: spacing/(1+spacing), disc_gap };
    const loss = scoreLoss(terms);
    return { heads: observed, arm_shape, hand_shapes, rigid_mounts, shoulder, shafts, pin_error, preserved_samples: data.points.length, volume, disc_gap,
      head_mask_holdout: holdout(head, out, origin, height, ratio),
      foot_shift, lateral, head_rms: { front: views[0], oblique: views[1], side: views[2], unseen_minus30: projected(-30) },
      seams: { contact_basis, contacts, opened, added, checks, newly_close, support, spacing }, terms, loss, score: 100 / (1 + loss) };
  };
}
