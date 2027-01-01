// A full-height drawing has only one continuous warp. Measure how the same
// warp would move the face, wide limbs and feet before touching any pixels.
import { proportions } from '../../figure.mjs';
import { bridgeTask } from './bridge.mjs';
import { ornamentPlan, probeOrnaments, probeTies } from './ornaments.mjs';
import { bodyBands, bodyPins, meshStrain, probeBands, probeLines } from './strain.mjs';

const clamp = (x, low, high) => Math.max(low, Math.min(high, x));
const average = (data) => data.reduce((a, b) => a + b, 0) / data.length;
export const distance = ([x, y], [u, v]) => Math.hypot(x - u, y - v);

export function goal(m, heads) {
  if (!(Number.isFinite(heads) && heads > 1)) throw Error('Expected a head count greater than one');
  if (m.reasons.length) throw Error('A full figure requires verified evidence');
  // Pixel indices identify centers. The solver uses continuous canvas units.
  const top = m.crown + 0.5,
    base = m.sole + 0.5,
    jaw = m.chin[1] + 0.5;
  const H = base - top,
    h = jaw - top,
    trunk = base - jaw;
  const center = average(m.eyes.map(([x]) => x)) + 0.5;
  const requested = H / heads;
  const limit = Math.min(h * 0.18, trunk * 0.21);
  const achieved = clamp(requested, h - limit, h + limit);
  const foot = Math.min(trunk * 0.2, H * 0.095, Math.max(0, base - m.evidence.feet.separation_y - 0.5));
  const lower = Math.max(
    0,
    Math.min(0.22 * h, jaw - 0.5 - Math.max(...m.eyes.map((p) => p[1])) - 0.25 * m.eye_gap),
  );
  return {
    heads,
    H,
    h,
    top,
    jaw,
    base,
    center,
    foot,
    lower,
    requested,
    achieved,
    limit,
    clipped: Math.abs(achieved - requested) > 1e-8,
    step_heads: H / achieved,
  };
}

function samples(m, g) {
  const { center, top, jaw, base, foot, achieved, h } = g;
  const marks = [];
  function add(group, x, y, width, to) {
    marks.push({ group, point: [x - center, y], wanted: [(x - center) * width, to] });
  }
  const face = (x, y) => add('face', x, y, achieved / h, top + ((y - top) * achieved) / h);
  for (const [x, y] of m.eyes) face(x + 0.5, y + 0.5);
  for (const t of [0.2, 0.5, 0.75, 1]) face(center, top + t * h);
  face(center - 0.25 * h, jaw - 0.1 * h);
  face(center + 0.25 * h, jaw - 0.1 * h);
  for (const s of m.sections) {
    const y = s.y + 0.5;
    const f = Math.min(1, (y - jaw) / (base - foot - jaw));
    const to = y + (achieved - h) * (1 - f);
    for (const x of s.span) add('body', x, y, 1, to);
  }
  for (const [x] of m.evidence.feet.centers) {
    for (const f of [0, 0.5, 1]) add('feet', x + 0.5, base - f * foot, 1, base - f * foot);
  }
  return marks;
}

export function design(g, p, rows = []) {
  if (p.bridge) return bridgeTask(g, p);
  const { top, jaw, base, foot, h, H } = g;
  const scale = p.height / h;
  const pins = [
    { id: 'crown', at: top },
    { id: 'chin', at: jaw },
  ];
  const body = { kind: 'full_body', heads: H / p.height, stations: pins };
  if (p.direct) {
    for (const pin of pins) pin.width = [1, scale];
  } else {
    const free = base - foot - jaw;
    const margin = free * p.margin;
    body.match_head = { through: 'chin', margin };
    const start = jaw + margin,
      stop = base - foot;
    const first = top + (h + margin) * scale;
    if (p.stiffness) {
      pins.push(...bodyPins(rows, start, first, stop, scale, p));
    } else {
      const y = start + (stop - start) * p.taper;
      pins.push({
        id: 'trunk',
        at: y,
        to: first + (stop - first) * p.taper,
        width: [1, 1 + (scale - 1) * p.carry],
      });
    }
    if (foot > 0) pins.push({ id: 'boots', at: stop, to: stop });
  }
  pins.push({ id: 'sole', at: base, rigid_from_previous: !p.direct && foot > 0 });
  const task = proportions(body).task;
  // A measured free band below both eyes can share the width transition.
  // Keep the entire upper face and the longitudinal head map identical.
  if (p.neck > 0) {
    const stations = task.input.stations;
    const i = stations.findIndex((s) => s.id === 'chin');
    for (const k of [i, i + 1]) stations[k].scale[0] = 1 + (scale - 1) * (1 - p.neck);
    stations.splice(i, 0, {
      id: 'lower_face',
      at: jaw - g.lower,
      to: top + (h - g.lower) * scale,
      scale: [scale, 1],
    });
  }
  return task;
}

export function predict(io, m, g, p, mesh) {
  const rows = bodyBands(m, g);
  const task = mesh ?? design(g, p, rows);
  const marks = samples(m, g);
  const first = marks.length;
  const strain = probeBands(rows, g, marks);
  const last = marks.length;
  const bow = probeLines(m.detail?.lines ?? [], g, marks, m.detail?.carried);
  const end = marks.length;
  const motifs = probeOrnaments(m.detail?.ornaments ?? [], g, marks);
  const finish = marks.length;
  const relations = probeTies(ornamentPlan(m, g) ? m.detail.ties ?? [] : [], g, marks);
  const landmarks = marks.map(({ point }, i) => ({ id: 'p' + i, point }));
  let res, membrane;
  if (mesh) {
    const anchors = landmarks.map(({ id, point: [x, y] }) => ({ id, source: [x + g.center, y] }));
    if (anchors.some((a) => a.source.some((v, i) => v < 0 || v > m.canvas[i]))) return null;
    const out = io.evaluate({ ...task, input: { ...task.input, anchors } });
    if (out.linear_contact?.status !== 'clear') return null;
    if (p.elastic) {
      membrane = meshStrain(mesh.input, out, m.detail.grid, g);
      if (!membrane) return null;
    }
    res = { landmarks: out.anchors.map(({ id, position: [x, y] }) => ({ id, to: [x - g.center, y] })) };
  } else res = io.evaluate({ ...task, input: { ...task.input, landmarks } });
  const values = { face: [], body: [], feet: [] };
  for (const [i, { group, wanted }] of marks.entries()) {
    const out = res.landmarks[i];
    if (out.id !== 'p' + i || !out.to.every(Number.isFinite)) throw Error('Unregistered landmark');
    if (group) values[group].push(distance(out.to, wanted));
  }
  const terms = Object.fromEntries(
    Object.entries(values).map(([k, numbers]) => [k, numbers.length ? average(numbers) / g.H : 0]),
  );
  Object.assign(
    terms,
    membrane ?? strain(res.landmarks.slice(first, last).map((l) => l.to)),
    bow(res.landmarks.slice(last, end).map((l) => l.to)),
    motifs(res.landmarks.slice(end, finish).map((l) => l.to)),
    relations(res.landmarks.slice(finish).map((l) => l.to)),
  );
  const loss =
    2.4 * terms.face +
    terms.body +
    2 * terms.feet +
    0.085 * (terms.distortion + terms.ornament_rms) +
    0.07 * terms.shear +
    1.5 * (terms.bow + terms.ornament_bow) +
    2 * (terms.mean_bow + terms.tie_rms) + terms.carried_bow;
  return { p, task, geometry: { loss, terms } };
}

export function candidates(io, m, g) {
  const all = [];
  const measured = bodyBands(m, g).length >= 8;
  if (measured) {
    for (const neck of g.lower > 0.12 * g.h ? [0, 0.38] : [0]) {
      for (const stiffness of [1, 4])
        for (const fade of [1, 1.75])
          all.push(predict(io, m, g, { height: g.achieved, margin: 0.025, neck, stiffness, fade }));
    }
  }
  for (const taper of measured ? [0.3, 0.84] : [0.3, 0.56, 0.84]) {
    for (const margin of measured ? [0.025] : [0.025, 0.09]) {
      for (const carry of measured ? [0, 0.55] : [0, 0.22, 0.55]) {
        all.push(predict(io, m, g, { height: g.achieved, taper, margin, carry }));
      }
    }
  }
  return all.sort((a, b) => a.geometry.loss - b.geometry.loss);
}

export function score(m, g, geometry, result) {
  const { top, H, achieved, h, center } = g;
  const r = achieved / h;
  // Reacquiring a known source has an independent prediction for BOTH
  // pupils and the chin. This path never authorizes a weak original.
  const traced = (v) =>
    v.evidence.eye_source === 'pupils' &&
    v.evidence.detector?.[4] >= 0.1 &&
    v.evidence.chin.stroke_y != null &&
    v.evidence.chin.edge_strength >= 0.4;
  const tracking =
    result.reasons.length === 1 &&
    result.reasons[0] === 'weak_face_evidence' &&
    ((result.evidence.eyes.spread != null &&
      result.evidence.eyes.spread < 0.035 &&
      result.evidence.chin.edge_strength >= 0.24) ||
      (!m.reasons.length && traced(m) && traced(result) && m.evidence.detector[4] >= 0.3));
  if (
    (!tracking && result.reasons.length) ||
    !result.chin ||
    !result.eyes ||
    result.sole == null ||
    result.crown == null
  )
    return { reasons: result.reasons, loss: null };
  const delta = result.chin[1] - result.crown - achieved;
  const points = m.eyes.map(([x, y], i) =>
    distance(result.eyes[i], [center - 0.5 + (x + 0.5 - center) * r, top - 0.5 + (y + 0.5 - top) * r]),
  );
  const terms = {
    height: Math.abs(delta) / H,
    pins: (Math.abs(m.sole - result.sole) + Math.abs(m.crown - result.crown)) / H,
    face: average(points) / H,
    gap: Math.abs(result.eye_gap - m.eye_gap * r) / H,
    foot_width: average(result.evidence.feet.widths.map((w, i) => Math.abs(w - m.evidence.feet.widths[i]))) / H,
  };
  const reasons = [];
  // A raised stance still owns a separate platform below the sole.
  // Compare every underlying RGBA sample, including the outline.
  if (m.evidence.feet.source === 'raised_platform') {
    const old = m.evidence.feet.platform?.digest;
    if (
      !old ||
      result.sole !== m.sole ||
      result.evidence.feet.source !== 'raised_platform' ||
      old !== result.evidence.feet.platform?.digest
    )
      reasons.push('changed_platform');
  }
  if (tracking && Math.max(...points, Math.abs(delta)) > Math.min(0.02 * H, 1.5)) reasons.push('weak_tracking');
  if (terms.pins > 0.025 || terms.height > 0.05 || terms.face > 0.05 || terms.gap > 0.045)
    reasons.push('landmark_drift');
  const loss =
    geometry.loss +
    2 * terms.height +
    2 * terms.pins +
    0.8 * terms.face +
    0.5 * terms.gap +
    0.7 * terms.foot_width;
  return { terms, delta, reasons, tracking, loss: reasons.length ? null : loss };
}

export function feedback(g, p, actual) {
  if (!Number.isFinite(actual.loss) || Math.abs(actual.delta) < 0.65) return null;
  // Bound visual correction by both the displacement budget and the
  // original measurement's precision. Always resample from the same source.
  const correction = Math.min(g.H * 0.014, Math.abs(g.achieved - g.h) * 0.45);
  const height = clamp(
    p.height - clamp(0.72 * actual.delta, -correction, correction),
    g.h - g.limit,
    g.h + g.limit,
  );
  return Math.abs(height - p.height) < 0.35 ? null : { ...p, height };
}
