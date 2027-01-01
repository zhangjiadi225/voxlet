// Prepare an editable static design from confirmed measurements. No writes,
// renderer, source discovery or pose selection. All dimensions share one unit.
import { readFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { checkIntervals, compareRows } from './figure/rows.mjs';
import { maskSlide } from './figure/mask-slide.mjs';

export { compareRows, maskSlide };

const present = x => typeof x === 'string' && x.trim().length > 0;
const positive = x => Number.isFinite(x) && x > 0;
const pair = x => Array.isArray(x) && x.length === 2 && x.every(Number.isFinite);
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const maxStations = 1024;
const object = x => x !== null && typeof x === 'object' && !Array.isArray(x);

function known(fields, allowed = []) {
  const bad = Object.keys(fields).filter(k => !allowed.includes(k));
  if (bad.length) throw Error('Unexpected design fields: ' + bad.join(', '));
}

function ratio(dimension) {
  if (dimension === undefined) return 1;
  if (!pair(dimension) || !dimension.every(positive)) throw Error('Use positive [source, target] dimensions');
  const result = dimension[1] / dimension[0];
  if (!positive(result)) throw Error('Dimension ratio is outside working precision');
  return result;
}

// A common similarity at a joint preserves normalized spacing AND orientation.
// Bracket the interval with two extra samples to match the end tangents. The
// author supplies the clear margin between the last contact and the next band.
function matchHead(stations, baseId, destination, match) {
  if (!object(match)) throw Error('Supply match_head.through and margin');
  known(match, ['through', 'margin']);
  const base = stations.findIndex(s => s.id === baseId);
  const stop = stations.findIndex(s => s.id === match.through);
  const top = stations[0].at, height = stations[base].at - top, size = destination - top;
  if (stop < base || stop >= stations.length - 1 || !positive(height) || !positive(size) ||
      !positive(match.margin) || stations.length + 2 > maxStations)
    throw Error('Match through a measured station at or below the head base with a positive margin');
  const aligned = ({ id, at, ...rest }) => {
    known(rest);
    return { id, at, to: id === baseId ? destination : top + (at - top) * (size / height),
      width: [height, size], depth: [height, size] };
  };
  return [
    aligned({ id: 'before_top', at: top - height }),
    ...stations.slice(0, stop + 1).map(aligned),
    aligned({ id: 'after_join', at: stations[stop].at + match.margin }),
    ...stations.slice(stop + 1),
  ];
}

// Name the measured reference explicitly when using a head piece with hair
// or a helmet. A cropped portrait cannot establish a full height.
export function proportions({ kind, heads, reference, match_head, stations, landmarks, attachment, target, ...extra }) {
  known(extra);
  if (!['full_body', 'portrait'].includes(kind) || !Array.isArray(stations) ||
      stations.length < 2 || stations.length > maxStations || !stations.every(object))
    throw Error('Supply full_body or portrait and 2..1024 ordered stations');
  const top = stations[0], end = stations.at(-1);
  let baseId, destination;
  if (kind === 'full_body') {
    const span = reference ?? ['crown', 'chin', 'sole'];
    if (!Array.isArray(span) || span.length !== 3 || !span.every(present) ||
        !(Number.isFinite(heads) && heads > 1) || top.id !== span[0] || end.id !== span[2] ||
        !stations.slice(1, -1).some(s => s.id === span[1]) ||
        [top, end].some(s => s.to !== undefined && s.to !== s.at))
      throw Error('A head count needs fixed top and bottom pins and an interior head base');
    baseId = span[1];
    destination = top.at + (end.at - top.at) / heads;
    if (match_head !== undefined) {
      if (attachment !== undefined) throw Error('A local attachment would change the matched region');
      stations = matchHead(stations, baseId, destination, match_head);
    }
  } else if (heads !== undefined || reference !== undefined || match_head !== undefined)
    throw Error('A cropped portrait does not establish a full height');
  const ids = new Set();
  let pin = -1, prior = -Infinity;
  const input = {
    stations: stations.map(({ id, at, to, width, depth, shift, length_scale, rigid_from_previous, ...extra }, i) => {
      known(extra);
      if (!present(id) || ids.has(id) ||
          (rigid_from_previous !== undefined && typeof rigid_from_previous !== 'boolean') ||
          !Number.isFinite(at) || (i && at <= stations[i - 1].at) ||
          (shift !== undefined && !pair(shift)) || (length_scale !== undefined && !positive(length_scale)))
        throw Error('Check station names, order, offsets and length weights');
      ids.add(id);
      if (id === baseId) {
        if (to !== undefined && to !== destination) throw Error('Head base conflicts with requested head count');
        to = destination;
      }
      if (!i || i === stations.length - 1 || to !== undefined) {
        const next = to === undefined ? at : to;
        if (!Number.isFinite(next) || next <= prior) throw Error('Destination pins must stay ordered');
        if (i === pin + 1 && (length_scale ?? 1) !== 1)
          throw Error('A fixed segment cannot redistribute length');
        prior = next;
        pin = i;
      }
      const scale = [ratio(width), ratio(depth)];
      if (rigid_from_previous) {
        const prev = stations[i - 1];
        if (!prev || (length_scale ?? 1) !== 1 ||
            [ratio(prev.width), ratio(prev.depth), ...scale].some(v => v !== 1) ||
            [0, 1].some(j => (shift?.[j] ?? 0) !== (prev.shift?.[j] ?? 0)))
          throw Error('Rigid bands need unscaled ends with matching shifts and no length weight');
      }
      return { id, at, to, length_scale, rigid_from_previous, scale, shift };
    }),
    landmarks,
    attachment,
    target,
  };
  return { op: 'shape_math', task: { kind: 'form', input } };
}

// Keep authored rows. For long contours check BOTH endpoints on every skipped
// row against the same smoothstep used by form. A thin protrusion can require
// a knot even if the rows above and below have identical widths.
function compress(rows, controls, x0, budget) {
  if (rows.length <= budget) return rows;
  const selected = new Set(controls.map(c => c.y - controls[0].y));
  const indices = [...selected];
  const stack = indices.slice(1).map((end, i) => [indices[i], end]);
  while (stack.length) {
    const [lo, hi] = stack.pop(), a = rows[lo], b = rows[hi];
    let worst = 0.25, split;
    for (let i = lo + 1; i < hi; ++i) {
      const t = (i - lo) / (hi - lo), f = t * t * (3 - 2 * t);
      const ds = a.scale[0] + (b.scale[0] - a.scale[0]) * f - rows[i].scale[0];
      const dx = a.shift[0] + (b.shift[0] - a.shift[0]) * f - rows[i].shift[0];
      for (const edge of rows[i].span) {
        const error = Math.abs((edge - x0) * ds + dx);
        if (error > worst) { worst = error; split = i; }
      }
    }
    if (split === undefined) continue;
    selected.add(split);
    if (selected.size > budget)
      throw Error('Cannot preserve both boundaries within 0.25 px at this station budget. Narrow the selection');
    stack.push([lo, split], [split, hi]);
  }
  return [...selected].sort((a, b) => a - b).map(i => rows[i]);
}

// A reference rectangle refers to the ink, not the padded tile or canvas.
// Map first/last pixel centers exactly. Offsets are lengths in pixel units.
function register(controls, column, reference, evidence) {
  if (column !== undefined && (!Number.isSafeInteger(column) || column < 0))
    throw Error('shared_row_x must be a pixel column');
  if (reference === undefined) return { controls, column };
  const measured = evidence.source.bounds;
  const valid = (b, limit) => Array.isArray(b) && b.length === 4 && b.every(Number.isSafeInteger) &&
    limit.every((n, i) => b[i] >= 0 && b[i + 2] > 1 && b[i] + b[i + 2] <= n);
  if (!valid(reference, [65535, 65535]) || !valid(measured, evidence.canvas))
    throw Error('Supply valid reference and measured ink bounds [x, y, width, height]');
  function index(p, axis) {
    const i = p - reference[axis], size = reference[axis + 2];
    if (i < 0 || i >= size) throw Error('Control outside reference bounds');
    return measured[axis] + Math.round(i * (measured[axis + 2] - 1) / (size - 1));
  }
  const factor = measured[2] / reference[2];
  const mapped = controls.map(({ y, delta }) => ({ y: index(y, 1), delta: delta.map(d => d * factor) }));
  if (mapped.some((r, i) => i && r.y === mapped[i - 1].y))
    throw Error('Control rows coincide after registration. Use fewer rows');
  return { controls: mapped, column: column === undefined ? undefined : index(column, 0) };
}

// A shared column picks the span to measure. The entire row gets a single
// affine transform, so detached strokes must also fit within the canvas.
function measure(spans, column, y, width) {
  checkIntervals(spans, y, width);
  const span = column === undefined ? (spans.length === 1 ? spans[0] : undefined)
    : spans.find(([l, r]) => l <= column && column < r);
  if (!span) throw Error(`Row ${y} needs one measured interval or a shared column through the ink`);
  return { span, outer: [spans[0][0], spans.at(-1)[1]] };
}

// Interpolate signed changes of each boundary, then solve the corresponding
// affine transform at that row without filling gaps between ink intervals.
export function outline({ kind = 'outline', operation_id, rep, part, tile,
  controls: raw, reference_bounds, shared_row_x, ...extra }, profile) {
  known(extra);
  const { evidence: e, revision } = profile ?? {};
  if (kind !== 'outline' || !present(revision) || e?.basis !== 'rest_source_alpha' ||
      e.units !== 'canvas_px' || !pair(e.canvas) || !pair(e.size) || !pair(e.origin) ||
      !Array.isArray(e.source?.rows) || (rep !== undefined && e.rep !== rep) ||
      !present(e.rep) || !present(e.tile) || !present(part) || e.part !== part ||
      !present(operation_id) || !present(tile) || e.tile === tile)
    throw Error('Use the matching layer_profile result, a new tile and an operation id');
  if (!Array.isArray(raw) || raw.length < 2 || raw.length > maxStations ||
      raw.some(({ y, delta }, i) => !Number.isSafeInteger(y) || !pair(delta) ||
        (i && raw[i - 1].y >= y)))
    throw Error('Supply increasing canvas rows y and signed [left, right] deltas');
  const { controls, column } = register(raw, shared_row_x, reference_bounds, e);
  const first = controls[0].y, last = controls.at(-1).y;
  if (first < 0 || last >= e.canvas[1] || last - first >= e.source.rows.length)
    throw Error('Control row outside the measured range');
  const rows = new Map(e.source.rows.map(r => [r.y, r.spans]));
  if (rows.size !== e.source.rows.length) throw Error('Ambiguous repeated profile row');
  const x0 = e.origin[0] + e.size[0] / 2;
  const knots = [];
  for (let y = first, i = 0; y <= last; ++y) {
    const { span: [l, r], outer } = measure(rows.get(y), column, y, e.canvas[0]);
    if (y > controls[i + 1].y) i++;
    const a = controls[i], b = controls[i + 1];
    const t = (y - a.y) / (b.y - a.y);
    const [dl, dr] = a.delta.map((d, k) => d + (b.delta[k] - d) * t);
    const scale = 1 + (dr - dl) / (r - l);
    if (!positive(scale) || l + dl + (outer[0] - l) * scale < 0 ||
        r + dr + (outer[1] - r) * scale > e.canvas[0])
      throw Error(`Row ${y} would collapse or clip the drawing`);
    const shift = dl + (1 - scale) * (l - x0);
    if (!Number.isFinite(shift)) throw Error('Row shift exceeds working precision');
    knots.push({ id: 'row_' + y, at: y + 0.5, scale: [scale, 1], shift: [shift, 0], span: outer });
  }
  // Guard at pixel boundaries, not neighboring centers. Linear coverage
  // integrates entire rows, including the half pixel adjacent to the selection.
  const above = first > 0 && controls[0].delta.some(v => v !== 0);
  const below = last + 1 < e.canvas[1] && controls.at(-1).delta.some(v => v !== 0);
  const budget = maxStations - Number(above) - Number(below);
  if (controls.length > budget) throw Error('No space for the two selection boundaries');
  const stations = compress(knots, controls, x0, budget).map(({ id, at, scale, shift }) => ({ id, at, scale, shift }));
  if (above) stations.unshift({ id: 'upper_boundary', at: first });
  if (below) stations.push({ id: 'lower_boundary', at: last + 1 });
  const target = { kind: 'drawing', rep: e.rep, part, expected_tile: e.tile, tile, origin: [x0, 0] };
  return { mode: 'shape_trial', operation_id, base_revision: revision,
    tasks: [{ kind: 'form', input: { stations, target } }] };
}

// The measured head sets the scale. A separate span can include hair, a hat
// or a collar beyond the head pins. Only this interval has uniform tangents.
function headPiece(shared, { attachment, span }) {
  if (shared.kind !== 'full_body' || shared.match_head !== undefined)
    throw Error('A separate head piece needs a full-body reference without match_head');
  const { stations } = proportions(shared).task.input;
  const top = stations[0].at;
  const base = stations.find(s => s.id === (shared.reference?.[1] ?? 'chin'));
  const height = base.at - top, size = base.to - top;
  const extent = span ?? [top, base.at];
  if (!pair(extent) || extent[0] > top || extent[1] < base.at)
    throw Error('A head piece span must cover both reference pins');
  const [start, end] = extent;
  return proportions({
    kind: 'portrait', attachment, landmarks: shared.landmarks,
    stations: [start - height, start, end, end + height].map((at, k) => ({
      id: ['before_start', 'start', 'end', 'after_end'][k],
      at, to: top + (at - top) * (size / height), width: [height, size], depth: [height, size],
    })),
  }).task.input;
}

// Ordinary groups share height pins and length weights. A separate head piece
// can preserve its aspect ratio and follow just the two head reference pins.
export function assembly({ kind, operation_id, base_revision, designs, ...extra }, profiles = []) {
  known(extra);
  if (kind !== 'assembly' || !present(operation_id) || !present(base_revision) ||
      !Array.isArray(designs) || !designs.length) throw Error('Pin the assembly to one source revision');
  const tasks = [], occupied = new Map();
  function add(task) {
    const t = task.input.target;
    if (task.input.attachment !== undefined && t.kind !== 'surface')
      throw Error('A 3D attachment requires a surface');
    const key = t.kind === 'surface' ? [t.kind, t.source?.rep, t.source?.part, t.source?.patch]
      : [t.kind, t.rep, t.part];
    if (!['drawing', 'surface'].includes(t.kind) || !key.every(present))
      throw Error('Each group needs registered drawing layers or surface patches');
    const address = JSON.stringify(key);
    const region = t.kind === 'surface' && t.source.region;
    if (region?.kind === 'points') {
      if (!Array.isArray(region.ids) || !region.ids.length || !region.ids.every(present))
        throw Error('A point region needs explicit source IDs');
      const seen = occupied.has(address) ? occupied.get(address) : new Set();
      for (const id of region.ids) {
        if (!seen || seen.has(id)) throw Error('Target is repeated: ' + address);
        seen.add(id);
      }
      occupied.set(address, seen);
    } else {
      if (occupied.has(address)) throw Error('Target is repeated: ' + address);
      occupied.set(address, null);
    }
    tasks.push(task);
  }
  let used = 0;
  for (const design of designs) {
    if (design.kind === 'outline') {
      if (!present(design.rep) || profiles[used]?.revision !== base_revision)
        throw Error('Name the outline representation and use its profile from the same revision');
      add(outline({ ...design, operation_id }, profiles[used++]).tasks[0]);
      continue;
    }
    const { groups, ...shared } = design;
    if (!Array.isArray(groups) || !groups.length || shared.target !== undefined || !Array.isArray(shared.stations))
      throw Error('A shared design needs ordered stations and a list of groups');
    const names = shared.stations.map(s => s.id);
    for (const { profile = {}, targets, head_piece, ...rest } of groups) {
      known(rest);
      if (!object(profile) || !Array.isArray(targets) || !targets.length || !targets.every(object))
        throw Error('A group needs explicit targets and an optional station profile');
      if (head_piece !== undefined) {
        if (!object(head_piece) || Object.keys(profile).length || shared.attachment !== undefined)
          throw Error('Use head_piece alone for a uniformly scaled group');
        known(head_piece, ['attachment', 'span']);
        const input = headPiece(shared, head_piece);
        for (const target of targets) add({ kind: 'form', input: { ...input, target } });
        continue;
      }
      known(profile, names);
      for (const value of Object.values(profile)) {
        if (!object(value)) throw Error('Use station-specific width, depth or shift');
        known(value, ['width', 'depth', 'shift']);
      }
      const stations = shared.stations.map(s => ({ ...s, ...profile[s.id] }));
      const { input } = proportions({ ...shared, stations }).task;
      for (const target of targets) add({ kind: 'form', input: { ...input, target } });
    }
  }
  if (used !== profiles.length) throw Error('Supply one layer_profile per outline in design order');
  return { mode: 'shape_trial', operation_id, base_revision, tasks };
}

function execute(path, ...sources) {
  if (path === '--compare-rows') {
    if (sources.length !== 3) throw Error('Use --compare-rows before.json trial-result.json after.json');
    return compareRows(...sources.map(read));
  }
  if (!path) throw Error('Use figure.mjs design.json [layer-profile.json ...]');
  const plan = read(path);
  if (plan.kind === 'mask_slide') {
    if (sources.length !== 4) throw Error('Supply before.json trial-result.json after.json mask-after.json');
    return maskSlide(plan, ...sources.map(read));
  }
  if (plan.kind === 'assembly') return assembly(plan, sources.map(read));
  if (sources.length !== Number(plan.kind === 'outline'))
    throw Error('Only outline designs take one extra layer_profile each');
  return plan.kind === 'outline' ? outline(plan, read(sources[0])) : proportions(plan);
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    console.log(JSON.stringify(execute(...process.argv.slice(2)), null, 2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
