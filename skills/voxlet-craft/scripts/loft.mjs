// Sample corresponding, measured sections. The caller owns the patch,
// material, binding and any subsequent edits to the generated points.
import { readFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const sub = (a, b) => a.map((v, i) => v - b[i]);
const cross = ([a, b, c], [x, y, z]) => [b*z - c*y, c*x - a*z, a*y - b*x];
const xyz = p => Array.isArray(p) && p.length === 3 && p.every(Number.isFinite);

function names(ids) {
  if (!ids.every(id => typeof id === 'string' && /^[a-zA-Z0-9_-]+$/.test(id)) ||
      new Set(ids).size !== ids.length) throw Error('Expected distinct section and landmark names');
}

export function loft({ sections, landmarks, closed, across, along, pointBudget, flip = false }) {
  if (!Array.isArray(sections) || sections.length < 2 || !Array.isArray(landmarks) ||
      landmarks.length < (closed ? 3 : 2) || typeof closed !== 'boolean' || typeof flip !== 'boolean')
    throw Error('Supply ordered sections, corresponding landmarks and a closed flag');
  names(sections.map(s => s.id));
  names(landmarks);
  for (const section of sections) {
    if (Object.keys(section.points).length !== landmarks.length ||
        !landmarks.every(k => Object.hasOwn(section.points, k) && xyz(section.points[k])))
      throw Error('Missing or invalid landmarks in ' + section.id);
  }
  if (![across, along, pointBudget].every(n => Number.isSafeInteger(n) && n > 0))
    throw Error('Expected positive integer sampling counts and pointBudget');
  const edges = landmarks.length - (closed ? 0 : 1);
  const count = (sections.length - 1) * edges * across * along;
  if (count > pointBudget) throw Error('Proposed ' + count + ' points exceed pointBudget');
  const points = {};
  for (let i = 1; i < sections.length; i++) {
    const a = sections[i - 1], b = sections[i];
    for (let j = 0; j < edges; j++) {
      const left = landmarks[j], right = landmarks[(j + 1) % landmarks.length];
      const p = a.points[left], q = a.points[right], r = b.points[left], s = b.points[right];
      const strip = [a.id, b.id, left, right, across, along].join('.');
      const du = v => mix(sub(q, p), sub(s, r), v);
      const dv = u => mix(sub(r, p), sub(s, q), u);
      const reference = cross(du(0.5), dv(0.5));
      // The oriented area of a bilinear cell projected on its centre
      // normal is affine. Reject collapsed or folded corners before sampling.
      for (const u of [0, 1]) for (const v of [0, 1]) {
        const n = cross(du(v), dv(u));
        if (!(n.reduce((dot, x, k) => dot + x * reference[k], 0) > 0))
          throw Error('Folded or degenerate section at ' + strip);
      }
      for (let y = 0; y < along; y++) for (let x = 0; x < across; x++) {
        const u = (x + 0.5) / across, v = (y + 0.5) / along;
        const pos = mix(mix(p, q, u), mix(r, s, u), v);
        const tangent = du(v), span = dv(u);
        const n = cross(tangent, span);
        const length = Math.hypot(...n);
        const normal = n.map(value => (flip ? -value : value) / length);
        // Use the engine's plane sampling convention for local spacing.
        const radius = 0.79 * Math.max(Math.hypot(...tangent) / across, Math.hypot(...span) / along);
        if (!xyz(pos) || !xyz(normal) || !Number.isFinite(length) || !(radius > 0 && Number.isFinite(radius)))
          throw Error('Invalid sample at ' + strip);
        points[[strip, x, y].join('.')] = { pos, normal, radius };
      }
    }
  }
  return { kind: 'points', points };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.length !== 3) throw Error('Usage: node loft.mjs measured-sections.json');
  const shape = loft(JSON.parse(readFileSync(process.argv[2], 'utf8')));
  process.stdout.write(JSON.stringify(shape) + '\n');
}
