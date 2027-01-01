// Ordered horizontal sections. All inputs are geometry normalized by the
// actual height. No vertex names, file names, actor IDs, colors or target
// proportions are available to the statistical ranker.
const n = 64;
const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const quantile = (sorted, f) => sorted[Math.round(f * (sorted.length - 1))];
const ordered = values => values.sort((a, b) => a - b);

export function sections(points, box) {
  const normalized = points.map(({ pos }) => [(pos[0] - box.center_x) / box.height,
    (pos[1] - box.center_y) / box.height, (box.high - pos[2]) / box.height]);
  const center = quantile(ordered(normalized.filter(p => p[2] <= 0.28).map(p => p[0])), 0.5);
  if (!Number.isFinite(center)) throw Error('Missing upper surface');
  const bands = Array.from({ length: n }, () => []);
  for (const p of normalized) bands[Math.min(n - 1, Math.floor(p[2] * n))].push(p);
  const rows = bands.map((_, i) => {
    const pts = bands.slice(Math.max(0, i - 1), i + 2).flat();
    if (!pts.length) return [0, 0, 0, 0];
    const x = ordered(pts.map(p => p[0]));
    const y = ordered(pts.map(p => p[1]));
    const front = ordered(pts.filter(p => Math.abs(p[0] - center) < 0.1).map(p => p[1]));
    return [quantile(x, 0.965) - quantile(x, 0.035), quantile(y, 0.965) - quantile(y, 0.035),
      -quantile(front.length ? front : y, 0.06), quantile(front.length ? front : y, 0.94)];
  });
  return { rows, empty: rows.filter(r => r[0] === 0).length };
}

// Neighbourhood contrast at two scales helps distinguish a neck from
// a hair fringe, an open arm pose or a later belt/hem constriction.
function examples(rows) {
  if (rows.length !== n || !rows.every(r => r.length === 4 && r.every(Number.isFinite)))
    throw Error('Expected 64 four-dimensional section measurements');
  const sample = i => rows[clamp(i, 0, n - 1)];
  const choices = [];
  for (let i = 11; i <= 43; i++) {
    const t = i / n, x = [t - 0.4, (t - 0.4) ** 2 * 5];
    for (let k = 0; k < 4; k++) {
      const at = sample(i)[k];
      x.push(at);
      for (const offset of [3, 8]) x.push(sample(i - offset)[k] - at, sample(i + offset)[k] - at);
    }
    choices.push({ t, x });
  }
  return choices;
}

function distribution(choices, weights) {
  const scores = choices.map(c => c.x.reduce((s, a, i) => s + weights[i] * a, 0));
  const max = Math.max(...scores);
  const exps = scores.map(s => Math.exp(s - max));
  const sum = exps.reduce((a, b) => a + b);
  return exps.map(e => e / sum);
}

// Conditional log-linear ranker. A Gaussian target spreads label uncertainty
// over neighbouring sections. L2 regularization limits single-channel spikes.
export function train(records) {
  if (!records.length) throw Error('Supply named-node or skin supervision');
  const dataset = records.map(({ rows, head_end }) => {
    if (!(head_end > 0.16 && head_end < 0.68)) throw Error('Out-of-range head supervision');
    const choices = examples(rows);
    const q = choices.map(({ t }) => Math.exp(-0.5 * ((t - head_end) / 0.025) ** 2));
    const mass = q.reduce((a, b) => a + b);
    return { choices, target: q.map(p => p / mass) };
  });
  let weights = dataset[0].choices[0].x.map(() => 0);
  for (let step = 0; step < 1200; step++) {
    const grad = weights.map(w => w * 0.0008);
    for (const { choices, target } of dataset) {
      const predicted = distribution(choices, weights);
      choices.forEach(({ x }, i) => {
        const error = (predicted[i] - target[i]) / dataset.length;
        for (let k = 0; k < x.length; k++) grad[k] += error * x[k];
      });
    }
    weights = weights.map((w, i) => w - 2 * grad[i]);
  }
  return weights.map(x => Number(x.toFixed(6)));
}

// Refit with "node train.mjs .../summary.json". Each coefficient corresponds
// to the explicit feature order above, not a sample ID or a per-actor preset.
// Initial fit: five KayKit and six Kenney development records at 56 units.
const fitted = [-0.103259, -0.291854, 0.991463, -2.560314, 4.400195, -5.549636, 2.323212, -1.418129,
  7.276348, -5.930729, 0.885767, 0.261289, -0.833972, 4.998334, -3.968231, 2.048411,
  -0.675121, -0.201357, 1.621175, -0.653443, -0.258719, 0.667949];

export function rank(rows, weights = fitted) {
  return peakEstimate(examples(rows), weights);
}

export function peakEstimate(choices, weights) {
  const p = distribution(choices, weights);
  const peak = choices[p.indexOf(Math.max(...p))].t;
  let mass = 0, numerator = 0;
  choices.forEach(({ t }, i) => {
    if (Math.abs(t - peak) <= 0.0625) { mass += p[i]; numerator += t * p[i]; }
  });
  return { head_end: numerator / mass, peak, local_mass: mass };
}
