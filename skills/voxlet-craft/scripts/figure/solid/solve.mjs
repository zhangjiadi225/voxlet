import { design } from './design.mjs';
import { rodPlan } from './rods.mjs';
import { dampWrist, wristPlans } from './wrist.mjs';
import { regions, reviewer, weights } from './score.mjs';

const clamp = (x, a, b) => Math.max(a, Math.min(b, x));

// Read one actual draft at a time. A failed edit is never treated as a
// successful proposal, and all alternatives start from the same revision.
export function solve(io, data, m, heads, render) {
  const ratio = m.heads / heads;
  const target = { target_heads: heads, head_scale: ratio };
  if (Math.abs(ratio - 1) < 1e-5) return { ...target, status: 'unchanged', reasons: ['already_at_target'] };
  if (ratio < 0.55 || ratio > 1.70 || 1 / heads > 0.72)
    return { ...target, status: 'refused', reasons: ['target_outside_small_static_edits'] };

  const areas = regions(data, m);
  const head = new Set(areas.head.map(p => p.id));
  const shell = new Set(head);
  for (const p of areas.attachments.flat()) shell.add(p.id);
  const score = reviewer(data, m, heads, areas);
  const candidates = {}, rejected = {}, scenes = {};
  const wristChecks = new Map();
  const run = (tag, params, wrists) => {
    try {
      const request = design(data, m, heads, params, tag, io.editable.revision,
        params?.whole_shell ? shell : head, areas.seams, areas);
      const trial = io.trial(request);
      const metrics = score(trial);
      if (wrists) {
        metrics.wrists = wrists.map(plan => plan.verify(trial.data));
        wristChecks.set(tag, wrists);
      }
      const checked = io.check(trial.path, tag, false);
      scenes[tag] = trial.path;
      candidates[tag] = { params, ...metrics, ...checked, request: tag + '.request.json',
        revision: trial.result.entry.candidate_revision };
      return candidates[tag];
    } catch (error) {
      // Only local geometric infeasibility can eliminate a candidate.
      // Lost IDs, stale revisions, I/O errors and check failures are fatal.
      const issue = error.stderr?.toString().trim() || error.message;
      if (!/shape task \d+ would make no change$|^Unregistered height or head count|^Destination pins must stay ordered/.test(issue))
        throw error;
      rejected[tag] = issue.slice(0, 800);
    }
  };
  const safe = c => c.terms.shared_gap <= .01 && c.terms.shoulder_gap <= .01 &&
    !c.wrists?.some(w => !w.safe) && !c.blocked;
  const best = filter => Object.keys(candidates).filter(k => safe(candidates[k]) && (!filter || filter(k)))
    .sort((a, b) => candidates[a].loss - candidates[b].loss)[0];
  const mFoot = m.evidence.roles.find(g => g.label === 'foot');
  const initial = { join: 0, hold: clamp(1 - (mFoot?.start ?? 0.94), 0.045, 0.12),
    trunk: 0.5, width: 0.42, depth: 0.42 };
  const direct = run('direct', null);
  run('proportional', { uniform: true });
  const matched = run('matched', initial);
  const isolated = ['named_piece', 'mesh_cluster'].includes(m.evidence.source);
  const spill = Math.max(0, (m.piece_end ?? m.head_end) - m.head_end) / (1 - m.head_end);
  const probe = { join: clamp(spill, 0.018, 0.11), hold: initial.hold,
    trunk: 0.42, width: 0.17, depth: 0.28, ...(isolated ? { shoulder: 0.48 } : {}) };
  const alternate = run('probe', probe);
  const fitted = run('fitted', { hold: initial.hold, trunk: 0.5, head_weight: 5, smoothness: 0.34 });

  // Bracket a lower loss between two measured fields, or extrapolate a small
  // step when one dominates. The feedback terms also change the axial split
  // independently of the width/depth damping.
  const feedback = [];
  if (fitted && (!matched || matched.terms.lateral > 0.04 || fitted.loss < matched.loss)) {
    const { terms } = fitted;
    const face = terms.head_views * weights.head_views > terms.lateral * weights.lateral &&
      (terms.lateral < 0.045 || terms.head_views > 0.015);
    const stress = terms.lost_contacts + terms.added_contacts + terms.spacing;
    const next = { hold: initial.hold, trunk: stress > 0.20 ? 0.56 : 0.47,
      head_weight: face ? 11 : 3.2, smoothness: stress > 0.20 ? 0.62 : 0.20 };
    feedback.push({ from: 'fitted', stress, face, to: 'refined' });
    run('refined', next);
  } else if (matched || alternate) {
    const chooseProbe = alternate && (!matched || alternate.loss < matched.loss);
    const source = chooseProbe ? 'probe' : 'matched';
    const current = candidates[source];
    const fraction = chooseProbe ? 1.25 : 0.35;
    const lerp = key => initial[key] + fraction * (probe[key] - initial[key]);
    const stress = current.terms.lost_contacts + current.terms.added_contacts + current.terms.spacing;
    const anchoring = current.terms.head_views > 0.001 || stress > 0.08;
    const refined = { join: clamp(lerp('join') + (anchoring ? 0.03 : -0.015), 0, 0.12),
      hold: clamp(initial.hold + (current.foot_shift.max > 0.001 ? 0.02 : -0.004), 0.045, 0.14),
      trunk: clamp(lerp('trunk') + (anchoring ? 0.10 : -0.04), 0.34, 0.70),
      width: lerp('width'), depth: lerp('depth') };
    if (isolated) refined.shoulder = clamp(1 - fraction * (1 - probe.shoulder) + (anchoring ? 0.1 : 0), 0, 1);
    feedback.push({ from: source, stress, anchoring, to: 'refined' });
    run('refined', refined);
  }

  // Body-width observations are unreliable when long hair, a beard or
  // attached equipment shares a patch with the trunk at the same height.
  if (!m.evidence.source.startsWith('profile')) {
    // Allow room for the original foot discs AND their touching neighbors.
    const { low, height } = m.extent;
    const reach = Math.max(...areas.feet.map(p => (p.pos[2] - low + 2*p.radius)/height));
    const hold = clamp(reach, initial.hold, .16);
    const joint = { hold, head_weight: 7, arm_weight: 8, smoothness: .55, contact: 65 };
    const trial = run('coupled', joint);
    if (shell.size > head.size) {
      feedback.push({ from:'source', to:'shell', extra_points:shell.size-head.size,
        connected_pieces:areas.attachments.length });
      run('shell', { ...joint, whole_shell:true, preserve_head:true });
    }
    if (trial) {
      const { terms } = trial;
      const stress = terms.weak_seam + terms.lost_contacts + terms.shared_gap;
      const preserve_head = terms.end_error > .01 || spill > .05;
      const next = { hold, preserve_head, head_weight: 12, arm_weight: terms.arm_rms > .01 ? 14 : 5,
        smoothness: stress > .15 ? .9 : .4, contact: stress > .15 ? 200 : 90 };
      feedback.push({ from: 'coupled', stress, preserve_head, to: 'balanced' });
      const balanced = run('balanced', next);
      const stressor = balanced && safe(balanced) ? balanced : trial;
      if (areas.seams.length && (stressor.terms.lost_contacts > .01 ||
          stressor.terms.shared_gap > .003 || stressor.terms.hand_rms > .003)) {
        const support = { hold, steps: 8, head_weight: 8, arm_weight: 5, smoothness: .4,
          support: 150, contact: 65 };
        const first = run('supported', support);
        feedback.push({ from: stressor === balanced ? 'balanced' : 'coupled',
          observed_loss: stressor.terms.lost_contacts, to: 'supported' });
        if (first && (first.terms.disc_gap > .02 || first.terms.lost_contacts > .05 || preserve_head)) {
          const soft = { ...support, steps: 7, support: 30, contact: 15, preserve_head };
          feedback.push({ from: 'supported', shortfall: first.terms.disc_gap,
            observed_loss: first.terms.lost_contacts, to: 'relaxed' });
          run('relaxed', soft);
        }
      }
    }
  }
  const previous = best();
  if (areas.across && previous) {
    const prior = candidates[previous];
    const {low,height} = m.extent;
    const hold = clamp(Math.max(...areas.feet.map(p=>(p.pos[2]-low+2*p.radius)/height)),initial.hold,.16);
    const params = { hold, horizontal:true, steps:8, support:150, contact:65, head_weight:7,
      arm_weight:20, smoothness:.55, preserve_head:true, whole_shell:shell.size>head.size };
    feedback.push({from:previous,to:'horizontal',arm_points:areas.arm.length,profile:areas.across.bar});
    // Keep the old cuts too, since a prop may already touch the arm.
    const assess = candidate => {
      if (!candidate) return;
      if (candidate.shoulder.opened > prior.shoulder.opened ||
          candidate.terms.lost_contacts > prior.terms.lost_contacts+.01 ||
          candidate.terms.added_contacts > prior.terms.added_contacts+.05 ||
          candidate.terms.normal > prior.terms.normal+.02) candidate.blocked='horizontal_contact_regression';
      return candidate;
    };
    const trial = assess(run('horizontal',params));
    if (trial && !safe(trial)) {
      feedback.push({from:'horizontal',to:'anchored',opened:trial.shoulder.opened,
        maximum_gap:trial.terms.shoulder_gap});
      assess(run('anchored',{ ...params,contact:30,support:30,anchor:400,arm_weight:15,preserve_head:false }));
    }
  }
  const source = best();
  const current = candidates[source];
  if (current?.params && (current.terms.hand_rms > .0001 ||
      (current.terms.arm_rms > .0001 && data.limbs?.sided))) {
    const out = io.geometry(current.revision, source);
    const plans = wristPlans(data, areas.arm, out, m.extent, ratio);
    const correct = (tag, selected) => {
      const hands = selected.map(plan => plan.params);
      feedback.push({ from: source, hands, to: tag });
      return run(tag, { ...current.params, hands }, selected);
    };
    if (plans.length) {
      const trial = correct('grip', plans);
      if (trial && !safe(trial)) {
        const damped = plans.map((plan,i) => dampWrist(plan,trial.wrists[i])).filter(Boolean);
        if (damped.some(plan => plan.params.strength)) correct('soft_grip',damped);
        const subset = plans.filter((_, i) => trial.wrists[i].safe);
        if (subset.length && subset.length < plans.length) correct('partial_grip', subset);
      }
    }
  }
  const parent = best(), before = candidates[parent];
  if (before?.params && areas.tools.length && before.terms.rod_bend>1e-5) {
    const out = io.geometry(before.revision,parent);
    for (const [index,tool] of areas.tools.entries()) {
      if (tool.points.some(p=>shell.has(p.id))) continue;
      const plan = rodPlan(tool,out,m.extent);
      if (!plan) continue;
      const tag = 'straight_'+index;
      feedback.push({from:parent,to:tag,points:tool.points.length,shaft:tool.shaft.length,
        radius:tool.radius/m.extent.height});
      const trial = run(tag,{...before.params,rod:{index,...plan}},wristChecks.get(parent));
      if (!trial) continue;
      const after = trial.shafts[index], prior = before.shafts[index];
      if (after.rms >= prior.rms || after.lift>1e-5 || after.slide>tool.radius/m.extent.height+1e-5 ||
          after.support.some(({total,opened},i)=>opened>prior.support[i].opened+.10*total) ||
          trial.terms.lost_contacts>before.terms.lost_contacts+.05 ||
          trial.terms.added_contacts>before.terms.added_contacts+.1)
        trial.blocked='rod_contact_regression';
    }
  }
  const winner = best();
  const result = { ...target, baseline: 'direct', candidates, rejected, feedback, winner,
    direct_best: best(k => k === 'direct' || k === 'proportional') ?? null,
    shaped_best: best(k => k !== 'direct' && k !== 'proportional') ?? null,
    excluded: Object.keys(candidates).filter(k => !safe(candidates[k])),
    max_shared_gap: .01,
    objective: { weights, score: '100/(1+weighted loss)', unit: 'fractions of original height or contact ratios',
      caution: 'Static rest geometry. Contact radius proximity only, not intersection or visual approval.' } };
  if (!winner) return { ...result, status: 'refused',
    reasons: [result.excluded.length ? 'shared_vertex_gap' : 'no_valid_trial'] };
  if (render) for (const tag of new Set(['direct', winner])) {
    if (candidates[tag]) candidates[tag].gpu = io.render(scenes[tag], tag);
  }
  const chosen = candidates[winner];
  const risks = [];
  if (!direct) risks.push('no_direct_comparison');
  if (areas.tools.length) risks.push('inspect_planted_tool');
  if (chosen.rigid_mounts.some(r=>r.rms>.005)) risks.push('inspect_rigid_mount');
  if (areas.across && (chosen.params?.horizontal || chosen.terms.shoulder_loss>.05))
    risks.push('inspect_shoulder_contact');
  if (data.limbs?.conflicts) risks.push('inspect_joint_labels');
  if (io.static_copy?.omitted_nodes.length) risks.push('inspect_omitted_nodes');
  if (chosen.terms.end_error > .04) risks.push('inspect_hanging_attachment');
  if (chosen.terms.normal > .025) risks.push('inspect_slide_or_separation');
  if (chosen.terms.hand_rms > .005) risks.push('inspect_hand_shape');
  if (chosen.terms.attachment_rms > .01 || chosen.params?.whole_shell)
    risks.push('inspect_attached_surfaces');
  if (m.evidence.network?.confidence >= 0.6 && !m.evidence.network.consistent)
    risks.push('inspect_visual_disagreement');
  if (m.evidence.source.startsWith('profile')) risks.push('inspect_geometric_cut');
  if (chosen.seams.contacts === 0) risks.push('no_measurable_contacts');
  if (chosen.terms.weak_seam > 0.12) risks.push('inspect_individual_seam');
  if (chosen.terms.arm_rms > 0.02) risks.push('inspect_arm_shape');
  if (chosen.terms.lost_contacts > 0.05) risks.push('inspect_opened_contacts');
  if (chosen.terms.added_contacts > 0.10) risks.push('inspect_new_proximity');
  if (chosen.terms.disc_gap > 0.02) risks.push('inspect_surface_coverage');
  if (chosen.terms.lateral > 0.05) risks.push('inspect_body_and_arm_span');
  if (chosen.terms.head_views > 0.015) risks.push('inspect_head_aspect');
  if (direct) result.improvement = { loss_drop: direct.loss - chosen.loss, score_gain: chosen.score - direct.score,
    head_rms_drop_minus30: direct.head_rms.unseen_minus30 - chosen.head_rms.unseen_minus30,
    head_iou_gain_minus30: chosen.head_mask_holdout.iou === null || direct.head_mask_holdout.iou === null
      ? null : chosen.head_mask_holdout.iou - direct.head_mask_holdout.iou,
    opened_delta: chosen.seams.opened - direct.seams.opened,
    newly_close_delta: chosen.seams.added - direct.seams.added };
  return { ...result, status: risks.length ? 'review' : 'draft', risks };
}
