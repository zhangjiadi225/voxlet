// Pure scoring helpers for real-asset identity import and multi-view probes.

const POINT_RE = /^p(0|[1-9]\d*)_(0|[1-9]\d*)$/;
const assert = (ok, msg) => { if (!ok) throw new Error(msg); };
const isObj = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const nonEmpty = (v) => typeof v === 'string' && v.trim().length > 0;
const isUintPair = (v) => Array.isArray(v) && v.length === 2 && v.every((n) => Number.isSafeInteger(n) && n >= 0);
const isPosIntPair = (v) => Array.isArray(v) && v.length === 2 && v.every((n) => Number.isSafeInteger(n) && n > 0);
const inCanvas = (pt, [w, h]) => pt[0] < w && pt[1] < h;
const isFront = ([yaw, pitch]) => yaw === 0 && pitch === 0;
const groupKey = (part, group) => JSON.stringify([part, group]);
const cellKey = (x, y) => `${x},${y}`;

function parsePointId(id) {
  const m = typeof id === 'string' ? POINT_RE.exec(id) : null;
  const pt = m && [Number(m[1]), Number(m[2])];
  assert(pt && isUintPair(pt), `non-canonical point_id: ${id}`);
  return pt;
}

function parseReport(report) {
  assert(isObj(report) && report.basis === 'sampled_ink' && report.confirmed === false, 'malformed report');
  assert(isPosIntPair(report.canvas), 'malformed report canvas');
  assert(Array.isArray(report.layers) && Array.isArray(report.tables) && Array.isArray(report.unconfirmed), 'missing report arrays');
  const canvas = report.canvas;
  const origins = new Map(), tablesSeen = new Set(), actual = new Map(), unconfirmed = new Set();
  for (const l of report.layers) {
    assert(isObj(l) && nonEmpty(l.part) && isUintPair(l.origin) && inCanvas(l.origin, canvas) && !origins.has(l.part), 'malformed or duplicate layer');
    origins.set(l.part, l.origin);
  }
  for (const t of report.tables) {
    assert(isObj(t) && nonEmpty(t.part) && origins.has(t.part) && !tablesSeen.has(t.part) &&
      t.pixels === 'front' && t.surface === 'dots' && t.action === '__rest' && t.beat === 0 &&
      isObj(t.links) && t.links.kind === 'groups' && Array.isArray(t.links.groups) && t.links.groups.length > 0,
      'malformed or duplicate identity table');
    tablesSeen.add(t.part);
    const [ox, oy] = origins.get(t.part), partSamples = new Set();
    for (const g of t.links.groups) {
      assert(isObj(g) && nonEmpty(g.id) && Array.isArray(g.cells) && Array.isArray(g.particles) && g.cells.length > 0 && g.cells.length === g.particles.length, 'malformed group');
      const key = groupKey(t.part, g.id), samples = new Set();
      assert(!actual.has(key), `duplicate group ${g.id} in part ${t.part}`);
      for (let i = 0; i < g.cells.length; i++) {
        const cell = g.cells[i], p = g.particles[i];
        assert(isUintPair(cell) && isObj(p) && p.kind === 'point' && p.patch === 'ink', 'malformed cell or particle');
        const [px, py] = parsePointId(p.point_id);
        assert(cell[0] + ox === px && cell[1] + oy === py, `cell/point mismatch in ${t.part}/${g.id}`);
        assert(inCanvas([px, py], canvas), `sample out of canvas in ${t.part}/${g.id}`);
        const sk = cellKey(px, py);
        assert(!partSamples.has(sk), `duplicate sample ${sk} in part ${t.part}`);
        partSamples.add(sk); samples.add(sk);
      }
      actual.set(key, samples);
    }
  }
  for (const u of report.unconfirmed) {
    assert(isObj(u) && nonEmpty(u.part) && origins.has(u.part) && nonEmpty(u.group) && nonEmpty(u.reason), 'malformed unconfirmed entry');
    const key = groupKey(u.part, u.group);
    assert(!unconfirmed.has(key) && !actual.has(key), `conflicting unconfirmed ${u.part}/${u.group}`);
    unconfirmed.add(key);
  }
  return { canvas, actual, unconfirmed };
}

export function scoreImport(report, labels) {
  assert(Array.isArray(labels), 'labels must be an array');
  const { canvas, actual, unconfirmed: unconf } = parseReport(report);
  const expected = new Map();
  for (const l of labels) {
    assert(isObj(l) && nonEmpty(l.part) && nonEmpty(l.group), 'malformed label entry');
    const key = groupKey(l.part, l.group);
    assert(!expected.has(key), `duplicate label ${l.part}/${l.group}`);
    if (l.expected === null) expected.set(key, null);
    else {
      assert(Array.isArray(l.expected), 'label expected must be null or coordinate array');
      const set = new Set();
      for (const pt of l.expected) {
        assert(isUintPair(pt) && inCanvas(pt, canvas), 'malformed expected sample');
        const sk = cellKey(pt[0], pt[1]);
        assert(!set.has(sk), `duplicate expected sample ${sk}`); set.add(sk);
      }
      expected.set(key, set);
    }
  }
  let correct = 0, wrong = 0, missed = 0, unconfirmed = 0;
  const unknowns = new Set();
  for (const [key, exp] of expected) {
    const got = actual.get(key);
    if (!got) unconfirmed++;
    if (exp === null) unknowns.add(key);
    else if (!got) missed += exp.size;
    else { for (const s of got) exp.has(s) ? correct++ : wrong++; for (const s of exp) if (!got.has(s)) missed++; }
  }
  for (const [key, got] of actual) if (!expected.has(key)) { unknowns.add(key); wrong += got.size; }
  for (const key of unconf) if (!expected.has(key)) { unknowns.add(key); unconfirmed++; }
  const unknown = unknowns.size;
  return { correct, wrong, missed, unconfirmed, unknown, exact: !wrong && !missed && !unknown && !unconfirmed && correct >= 1 };
}

export function scoreViews(observations) {
  assert(Array.isArray(observations), 'observations must be an array');
  let correct = 0, wrong = 0, unknown = 0, moved = false;
  for (let i = 0; i < observations.length; i++) {
    const o = observations[i];
    assert(isObj(o) && Array.isArray(o.view_deg) && o.view_deg.length === 2 && o.view_deg.every(Number.isFinite) && (o.visible === null || typeof o.visible === 'boolean') && (o.observed === null || typeof o.observed === 'boolean'), 'malformed view observation');
    if (i > 0 && i < observations.length - 1 && !isFront(o.view_deg)) moved = true;
    if (o.visible === null || o.observed === null) unknown++;
    else if (o.observed === o.visible) correct++;
    else wrong++;
  }
  const first = observations[0], last = observations.at(-1);
  const returned = observations.length >= 3 && moved && isFront(first.view_deg) && isFront(last.view_deg) && typeof first.observed === 'boolean' && typeof last.observed === 'boolean'
    ? first.observed === last.observed : null;
  return { correct, wrong, unknown, returned };
}
