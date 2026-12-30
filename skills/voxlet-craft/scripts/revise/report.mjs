import { join } from 'node:path';
import { isDeepStrictEqual as equal } from 'node:util';

export function oldActions(before, after) {
  return Object.fromEntries(Object.entries(before.actions).map(([id, action]) =>
    [id, !Object.hasOwn(after.actions, id) ? 'removed' : equal(action, after.actions[id]) ? 'same' : 'changed']));
}

// Compare named rules, never the number of passing checks. An unknown finding
// is distinct from a failure, even when the same rule was already non-passing.
export function checkChanges(before, after) {
  const a = before.summary.checks, b = after.summary.checks;
  const changes = [];
  for (const id of new Set([...Object.keys(a), ...Object.keys(b)])) {
    const from = Object.hasOwn(a, id) ? a[id] : null;
    const to = Object.hasOwn(b, id) ? b[id] : null;
    let change;
    if (!from) change = 'added';
    else if (!to) change = 'removed';
    else if (!equal(before.policy.rules?.[id], after.policy.rules?.[id])) change = 'rule changed';
    else if (from === to && to === 'pass') continue;
    else if (from === to) change = 'existing';
    else if (to === 'pass') change = 'now passing';
    else change = to === 'fail' ? 'new failure' : 'now unknown';
    changes.push({ id, from, to, change });
  }
  return changes;
}

export function motionSummary({ playback, distances, oldFrames }) {
  const unexpected = playback.filter(f => !f.matches).map(f => f.time_ms);
  const samples = distances.flatMap(d => d.samples);
  const changed = oldFrames.filter(f => f.status !== 'same');
  return {
    unexpected, distances: Object.fromEntries(distances.map(d =>
      [d.name, d.samples.map(s => [s.time_ms, s.distance ?? null, s.status])])),
    compared: oldFrames.filter(f => f.status !== 'unmatched').length,
    differences: changed.map(({ query, status }) => ({ ...query, status })),
    concerns: !!(unexpected.length || changed.length || samples.some(s => ['fail', 'unknown'].includes(s.status))),
  };
}

const code = value => '`' + String(value).replace(/[`\r\n]/g, ' ') + '`';
const link = (label, path) => '[' + label + '](' + path.split(/[\\/]/).map(encodeURIComponent).join('/') + ')';

export function notes(report) {
  const { base, candidate, scene, motion } = report;
  const lines = ['# Candidate handoff', '',
    code(candidate.entity) + ' / ' + code(candidate.rep) + ' · ' + code(base.revision) + ' → ' + code(candidate.revision),
    '', link('Editable source', join(candidate.project, candidate.source)) + ' · ' +
    link('Entity playback', join(candidate.project, candidate.playback)) +
    ' · [Evidence](handoff.json) · [Project checks](checks.json)', ''];
  if (report.intent) lines.push('Requested change — ' + code(report.intent));
  if (report.keep) lines.push('Keep — ' + code(report.keep));
  if (scene) lines.push(link('Scene', scene.playback) + ' ' + code(scene.id) + ' · ' + scene.actors.map(code).join(', '));
  lines.push('', '## Checks', '', report.sourceDiff.length + ' changed source paths. ' +
    (report.policyDiff.length ? '**Policy changed.**' : 'Policy unchanged.'));
  if (report.castDiff?.length) lines.push('- Cast changes at ' + report.castDiff.map(code).join(', '));
  if (report.geometry) lines.push('- Sampled geometry ' + (report.geometry.unchanged ? 'unchanged' : 'changed') +
    ' across ' + report.geometry.samples + ' frames');
  for (const f of report.files) lines.push('- ' + code(f.file) + (f.ok ? ' passed' : ' failed') +
    (f.warnings?.length ? ' with ' + f.warnings.length + ' warnings' : ''));
  for (const c of report.checkChanges)
    lines.push('- ' + code(c.id) + ' ' + (c.from ?? 'absent') + ' → ' + (c.to ?? 'absent') + ' (' + c.change + ')');
  if (motion) {
    lines.push('', '## Saved motion', '', code(motion.actor) + ' / ' + code(motion.action) +
      '. Distances use world units at the listed scene times.');
    for (const p of motion.playback.filter(p => !p.matches))
      lines.push('- Check playback at ' + p.time_ms + ' ms. Observed ' + code(p.clip));
    for (const d of motion.distances) {
      const range = [d.min != null && '≥ ' + d.min, d.max != null && '≤ ' + d.max].filter(Boolean);
      lines.push('- ' + code(d.name) + ' ' + range.join(' ') + ' — ' + d.samples.map(s =>
        s.time_ms + ' ms ' + (s.distance ?? '—') + ' (' + s.status + ')').join(', '));
    }
  }
  lines.push('', '## Original actions', '', 'Source comparison covers action definitions. Image pairs cover the full scene at the sampled times only.');
  for (const [action, status] of Object.entries(report.oldActions)) {
    const pairs = motion?.oldFrames.filter(f => f.query.action === action) ?? [];
    lines.push('- ' + code(action) + ' source ' + status + (pairs.length ? '' : ' · no paired images'));
    for (const p of pairs) lines.push('  - ' + code(p.query.camera) + ' ' + p.query.time_ms + ' ms ' + p.status +
      (p.base ? ' · ' + link('original', p.base) + ' / ' + link('candidate', p.candidate) : ''));
  }
  if (report.previews.length) lines.push('', '## CPU previews', '');
  for (const { query, image } of report.previews) lines.push('- ' + code(query.action ?? 'saved') + ' ' +
    code(query.camera ?? 'default') + ' ' + link((query.time_ms ?? 0) + ' ms', image));
  lines.push('', '## Pending', '', ...report.pending.map(p => '- ' + p), '',
    'Generated evidence only. CPU previews omit lighting and effects. Record the images actually reviewed, visual judgment and remaining gaps separately.', '');
  return lines.join('\n');
}
