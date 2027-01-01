use super::{files, identity, Command, Entry, Index, Request, Snapshot, State};
use crate::identity::{migration::BindingMigration, Bindings};
use std::path::Path;
use voxlet_compiler::entity::BuildWork;

fn active_bindings(
    index: &Index,
    root: &Path,
    current: &Snapshot,
) -> Result<Option<Bindings>, String> {
    let current_id = index
        .repository
        .history
        .last()
        .ok_or("missing active revision")?;
    identity::load(root, current_id, current)
}

fn accept_metadata_snapshot(
    index: &mut Index,
    root: &Path,
    request_id: String,
    snapshot: &Snapshot,
    bindings: Option<&Bindings>,
) -> Result<Entry, String> {
    let generation = index.repository.history.len();
    let candidate = identity::store(root, snapshot, bindings)?;
    index.repository.history.push(candidate.clone());
    Ok(Entry {
        request_id,
        base_revision: snapshot.report.revision.clone(),
        generation,
        candidate,
        candidate_revision: snapshot.report.revision.clone(),
        state: State::Accepted,
        eligible: true,
        trial: None,
    })
}

impl Index {
    /// Serialize updates across independent CLI / agent processes. No write to
    /// the active index occurs until all immutable dependencies have been checked.
    pub fn apply(root: &Path, command: &Command) -> Result<Entry, String> {
        Self::apply_with_work(root, command).map(|(entry, _)| entry)
    }

    /// Work for the generation produced by this call. Accept always reports
    /// the independent rebuild. An idempotent replay produces no generation.
    pub fn apply_with_work(
        root: &Path,
        command: &Command,
    ) -> Result<(Entry, Option<BuildWork>), String> {
        let _lock = files::lock(root)?;
        let mut index = Self::open(root)?;
        let id = &command.operation_id;
        if id.trim().is_empty() {
            return Err("missing operation_id".into());
        }
        let existing = index.repository.operations.get(id).cloned();
        let request_id = crate::digest(command)?;
        let generation = index.repository.history.len();
        if let Some(entry) = &existing {
            if entry.base_revision != command.base_revision {
                return Err("operation_id reused with a different base".into());
            }
            match &command.request {
                Request::Accept {
                    candidate_revision, ..
                } => {
                    if entry.candidate_revision != *candidate_revision {
                        return Err("wrong candidate_revision".into());
                    }
                    if entry.state == State::Accepted {
                        return Ok((entry.clone(), None));
                    }
                }
                Request::Discard => {
                    if entry.state == State::Discarded {
                        return Ok((entry.clone(), None));
                    }
                }
                _ if request_id == entry.request_id => return Ok((entry.clone(), None)),
                _ => return Err("operation_id reused with different input".into()),
            }
            if entry.state != State::Draft {
                return Err("operation is already closed".into());
            }
        }
        let current = index.current(root)?;
        if !matches!(command.request, Request::Discard)
            && (current.report.revision != command.base_revision
                || existing
                    .as_ref()
                    .is_some_and(|e| e.generation != generation))
        {
            return Err("stale base_revision or superseded draft".into());
        }
        match &command.request {
            Request::SaveIdentity {
                base_generation, ..
            }
            | Request::IdentityPartition {
                base_generation, ..
            }
            | Request::IdentityLink {
                base_generation, ..
            }
            | Request::IdentityTrial {
                base_generation, ..
            }
            | Request::RestoreHistory {
                base_generation, ..
            } if *base_generation != generation => {
                return Err("stale base_generation".into());
            }
            _ => {}
        }
        let active_policy = index.policy_for(&current)?;
        let active_policy = match &command.request {
            Request::Trial {
                add_goals: Some(goals),
                ..
            }
            | Request::ShapeTrial {
                add_goals: Some(goals),
                ..
            }
            | Request::IdentityTrial {
                add_goals: Some(goals),
                ..
            }
            | Request::Approve {
                add_goals: Some(goals),
                ..
            } => active_policy.extend(goals)?,
            _ => active_policy,
        };
        let mut work = None;
        let entry = match &command.request {
            Request::Trial { .. }
            | Request::ShapeTrial { .. }
            | Request::IdentityTrial { .. }
            | Request::Repair { .. } => {
                let doc = current.source(root)?;
                let base = current.reopen_for_edit(root, &doc)?;
                let policy = active_policy;
                let before = policy.inspect_compilation(&doc, &base)?;
                let mut shape_summary = Vec::new();
                let mut form_traces = Vec::new();
                let mut identity_summary = None;
                let (trial, compiled) = match &command.request {
                    Request::Trial { changes, .. } => {
                        policy.trial_using(&doc, changes, &base, before)?
                    }
                    Request::ShapeTrial { tasks, .. } => {
                        let expansion =
                            crate::shape_math::expand(&doc, &command.base_revision, tasks)?;
                        shape_summary = expansion.summary;
                        form_traces = expansion.form_traces;
                        let (mut trial, compiled) =
                            policy.trial_using(&doc, &expansion.changes, &base, before)?;
                        // The trial now owns the replay edits. Release the solver's
                        // copy before measuring a potentially large source.
                        drop(expansion.changes);
                        trial.candidate =
                            trial.candidate.check_source_blocks(&trial.after.revision)?;
                        (trial, compiled)
                    }
                    Request::IdentityTrial {
                        identity_id,
                        target,
                        edit,
                        ..
                    } => {
                        let bindings = active_bindings(&index, root, &current)?;
                        let (changes, summary, traces) = crate::identity::plan_edit(
                            &doc,
                            &base,
                            bindings.as_ref(),
                            identity_id,
                            target,
                            edit,
                        )?;
                        drop(bindings);
                        identity_summary = Some(summary);
                        form_traces = traces;
                        let (mut trial, compiled) =
                            policy.trial_using(&doc, &changes, &base, before)?;
                        // The trial now owns the replay edits. Release the planner's
                        // copy before checking a potentially large source.
                        drop(changes);
                        trial.candidate =
                            trial.candidate.check_source_blocks(&trial.after.revision)?;
                        (trial, compiled)
                    }
                    Request::Repair { budget } => {
                        policy.repair_using(&doc, *budget, base, before)?
                    }
                    _ => unreachable!(),
                };
                work = Some(compiled.work().clone());
                let trial_id = if let Request::ShapeTrial { tasks, .. } = &command.request {
                    // Keep the authored controls alongside the concrete edits. Acceptance still
                    // replays the exact mutations without re-solving against a newer algorithm.
                    #[derive(serde::Serialize)]
                    struct ShapeAudit<'a> {
                        #[serde(flatten)]
                        trial: &'a crate::guard::Trial,
                        shape_tasks: &'a [crate::shape_math::Task],
                        shape_summary: &'a [serde_json::Value],
                        #[serde(skip_serializing_if = "Vec::is_empty")]
                        form_traces: Vec<crate::shape_math::form::FormTrace>,
                    }
                    files::store(
                        root,
                        &ShapeAudit {
                            trial: &trial,
                            shape_tasks: tasks,
                            shape_summary: &shape_summary,
                            form_traces,
                        },
                    )?
                } else if let Some(identity_summary) = identity_summary {
                    // Keep the compact identity summary alongside the concrete edits. Acceptance
                    // replays the pinned mutations without re-resolving binding names.
                    #[derive(serde::Serialize)]
                    struct IdentityAudit<'a> {
                        #[serde(flatten)]
                        trial: &'a crate::guard::Trial,
                        identity_summary: serde_json::Value,
                        #[serde(skip_serializing_if = "Vec::is_empty")]
                        form_traces: Vec<crate::shape_math::form::FormTrace>,
                    }
                    files::store(
                        root,
                        &IdentityAudit {
                            trial: &trial,
                            identity_summary,
                            form_traces,
                        },
                    )?
                } else {
                    files::store(root, &trial)?
                };
                drop(trial.mutations);
                let build = compiled.materialize(&trial.candidate, root)?;
                let snapshot = Snapshot {
                    build,
                    report: trial.after,
                    review: None,
                    goals: (policy.id()? != index.repository.policy.id()?).then_some(policy),
                    calibration_revision: current.calibration_revision.clone(),
                    approved: false,
                };
                snapshot.verify(root)?;
                Entry {
                    request_id,
                    base_revision: command.base_revision.clone(),
                    generation,
                    candidate: files::store(root, &snapshot)?,
                    candidate_revision: snapshot.report.revision,
                    state: State::Draft,
                    eligible: trial.eligible,
                    trial: Some(trial_id),
                }
            }
            Request::SaveIdentity { name, table, .. } => {
                let doc = current.source(root)?;
                let base = current.reopen_for_edit(root, &doc)?;
                let mut bindings = active_bindings(&index, root, &current)?
                    .unwrap_or_else(|| Bindings::new(&doc, &base));
                bindings.save(name.clone(), table.as_ref().clone(), &doc, &base)?;
                accept_metadata_snapshot(&mut index, root, request_id, &current, Some(&bindings))?
            }
            Request::IdentityPartition {
                identity_id,
                target,
                groups,
                ..
            } => {
                let mut bindings = active_bindings(&index, root, &current)?
                    .ok_or("no accepted identity bindings exist for this revision")?;
                let doc = current.source(root)?;
                let base = current.reopen_for_edit(root, &doc)?;
                bindings.partition(identity_id, target, groups, &doc, &base)?;
                accept_metadata_snapshot(&mut index, root, request_id, &current, Some(&bindings))?
            }
            Request::IdentityLink {
                matching, match_id, ..
            } => {
                let bindings = active_bindings(&index, root, &current)?
                    .ok_or("no accepted identity bindings exist for this revision")?;
                let doc = current.source(root)?;
                let base = current.reopen_for_edit(root, &doc)?;
                let next = matching.apply(&doc, &base, &bindings, match_id)?;
                accept_metadata_snapshot(&mut index, root, request_id, &current, Some(&next))?
            }
            Request::Accept { review, .. } => {
                let mut entry = existing.ok_or("missing draft")?;
                if !entry.eligible {
                    return Err("draft did not meet the original goals".into());
                }
                let mut draft = index.draft(root, id)?;
                let policy = index.policy_for(&draft)?;
                policy.preserves(&active_policy)?;
                // A fresh replay can rebuild a damaged original from its source.
                // Verify the recorded base too before extending that history.
                current.verify(root)?;
                let bindings = active_bindings(&index, root, &current)?;
                let (ops, calibration, traces) =
                    index.trial_for_accept(root, id, bindings.is_some())?;
                let source = current.source(root)?;
                if let Some(proof) = calibration {
                    proof.proposal.validate_scope(
                        &source,
                        &current.report.revision,
                        proof.base_deviation.as_ref(),
                    )?;
                    let deviation = proof
                        .candidate_deviation
                        .ok_or("missing calibration evidence")?;
                    if deviation.entity_revision != entry.candidate_revision
                        || draft.calibration_revision.as_ref()
                            != Some(&deviation.calibration_revision)
                    {
                        return Err("stale calibration evidence".into());
                    }
                    if let Some(review) = review {
                        let project = index.calibration(root, &deviation.calibration_revision)?;
                        review.verify_calibration(root, &project, &deviation)?;
                    }
                }
                // Repeat typed edits from the confirmed base to enforce locks and
                // unchanged goals even across restarts. Ignore any cached verdict.
                let mut migration = BindingMigration::new(bindings.as_ref(), &ops, &traces)?;
                let (replay, compiled) =
                    policy.revalidate(&source, &current.report, &ops, |i, mid| {
                        migration.observe(i, mid)
                    })?;
                work = Some(compiled.work().clone());
                if replay.revision != entry.candidate_revision
                    || replay.revision != draft.report.revision
                    || replay.artifacts != draft.report.artifacts
                    || replay.policy_id != draft.report.policy_id
                {
                    return Err("candidate failed revalidation".into());
                }
                // Loading the pinned draft verifies its source (including all blocks)
                // against exactly the revision that was independently replayed.
                let candidate = draft.source(root)?;
                draft.report = replay;
                draft.approve(root, &policy, review.clone())?;
                let next = migration.finish(
                    &source,
                    || current.reopen_for_edit(root, &source),
                    &candidate,
                    &compiled,
                )?;
                drop(compiled);
                drop(candidate);
                drop(ops);
                drop(traces);
                drop(source);
                entry.candidate = identity::store(root, &draft, next.as_ref())?;
                index.repository.history.push(entry.candidate.clone());
                index.build = draft.build;
                entry.state = State::Accepted;
                entry
            }
            Request::Approve { review, .. } => {
                current.verify(root)?;
                let report = active_policy.inspect(&current.source(root)?)?;
                if !report.passed() || report.artifacts != current.report.artifacts {
                    return Err(
                        "approval requires declared passing checks on current artifacts".into(),
                    );
                }
                let bindings = active_bindings(&index, root, &current)?;
                let mut snapshot = current;
                snapshot.report = report;
                if snapshot.report.policy_id != index.repository.policy.id()? {
                    snapshot.goals = Some(active_policy.clone());
                }
                snapshot.approve(root, &active_policy, review.clone())?;
                accept_metadata_snapshot(
                    &mut index,
                    root,
                    request_id,
                    &snapshot,
                    bindings.as_ref(),
                )?
            }
            Request::Discard => {
                let mut e = existing.ok_or("missing draft")?;
                e.state = State::Discarded;
                e
            }
            Request::Restore { revision } | Request::RestoreHistory { revision, .. } => {
                let (reference, snapshot) = match &command.request {
                    Request::RestoreHistory {
                        generation: target_generation,
                        ..
                    } => {
                        let reference =
                            identity::at_generation(&index, *target_generation)?.to_string();
                        let snapshot: Snapshot = files::record(root, &reference)?;
                        if snapshot.report.revision != *revision {
                            return Err("target generation revision mismatch".into());
                        }
                        (reference, snapshot)
                    }
                    Request::Restore { .. } => {
                        let mut found = None;
                        for snapshot_id in index.repository.history.iter().rev() {
                            let snapshot: Snapshot = files::record(root, snapshot_id)?;
                            if snapshot.report.revision == *revision {
                                found = Some((snapshot_id.clone(), snapshot));
                                break;
                            }
                        }
                        found.ok_or("revision was never active")?
                    }
                    _ => unreachable!(),
                };
                snapshot.verify(root)?;
                let target_source = snapshot.source(root)?;
                if snapshot.report.policy_id != index.policy_for(&snapshot)?.id()? {
                    return Err("restore policy mismatch".into());
                }
                if let Some(bindings) = identity::load(root, &reference, &snapshot)? {
                    let target_build = snapshot.reopen_for_edit(root, &target_source)?;
                    bindings.validate(&target_source, &target_build)?;
                }
                drop(target_source);
                index.build = snapshot.build;
                if let Some(cal_rev) = &snapshot.calibration_revision {
                    let _ = files::read_calibration::<super::CalibrationProject>(root, cal_rev)?;
                    if index.repository.calibration_history.last() != Some(cal_rev) {
                        index.repository.calibration_history.push(cal_rev.clone());
                    }
                }
                index.repository.history.push(reference.clone());
                Entry {
                    request_id,
                    base_revision: command.base_revision.clone(),
                    generation,
                    candidate: reference,
                    candidate_revision: revision.clone(),
                    state: State::Restored,
                    // Creation can persist an incomplete source for later repair.
                    // Restoring it changes the pointer, not its check results.
                    eligible: snapshot.report.passed(),
                    trial: None,
                }
            }
            Request::SaveCalibration { project } => {
                project.validate()?;
                if project.entity_id != current.build.entity_id
                    || project.entity_revision != current.report.revision
                {
                    return Err("calibration entity or revision does not match active base".into());
                }
                let bindings = active_bindings(&index, root, &current)?;
                let cal_id = files::store_calibration(root, project)?;
                index.repository.calibration_history.push(cal_id.clone());
                let mut snapshot = current;
                snapshot.calibration_revision = Some(cal_id);
                snapshot.approved = false;
                snapshot.review = None;
                accept_metadata_snapshot(
                    &mut index,
                    root,
                    request_id,
                    &snapshot,
                    bindings.as_ref(),
                )?
            }
            Request::RelinkCalibration { view_id, image } => {
                let (_, existing_cal) = index
                    .active_calibration(root)?
                    .ok_or("no calibration project to relink")?;
                let updated = existing_cal.with_relinked_reference(view_id, image.clone())?;
                let bindings = active_bindings(&index, root, &current)?;
                let cal_id = files::store_calibration(root, &updated)?;
                index.repository.calibration_history.push(cal_id.clone());
                let mut snapshot = current;
                snapshot.calibration_revision = Some(cal_id);
                snapshot.approved = false;
                snapshot.review = None;
                accept_metadata_snapshot(
                    &mut index,
                    root,
                    request_id,
                    &snapshot,
                    bindings.as_ref(),
                )?
            }
            Request::ProposeCalibration {
                spec,
                base_deviation,
                candidate_deviation,
            } => {
                let (_, project) = index
                    .active_calibration(root)?
                    .ok_or("proposal requires active calibration")?;
                if project.entity_id != current.build.entity_id {
                    return Err("calibration belongs to a different entity".into());
                }
                spec.validate_project(
                    &project,
                    base_deviation.as_deref(),
                    candidate_deviation.as_deref(),
                )?;
                let doc = current.source(root)?;
                let base = current.reopen_for_edit(root, &doc)?;
                let before = active_policy.inspect_compilation(&doc, &base)?;
                let (trial, compiled, audit) = active_policy.propose_calibration_using(
                    &doc,
                    spec,
                    &base,
                    before,
                    base_deviation.as_deref(),
                    candidate_deviation.as_deref(),
                )?;
                work = Some(compiled.work().clone());
                let trial_id = files::store(
                    root,
                    &serde_json::json!({
                        "trial": trial,
                        "mutations": trial.mutations,
                        "stop": trial.stop,
                        "attempts": trial.attempts,
                        "work": trial.work,
                        "tracks": trial.tracks,
                        "calibration_audit": audit,
                    }),
                )?;
                let build = compiled.materialize(&trial.candidate, root)?;
                let snapshot = Snapshot {
                    build,
                    report: trial.after,
                    review: None,
                    goals: (active_policy.id()? != index.repository.policy.id()?)
                        .then_some(active_policy),
                    calibration_revision: current.calibration_revision.clone(),
                    approved: false,
                };
                snapshot.verify(root)?;
                Entry {
                    request_id,
                    base_revision: command.base_revision.clone(),
                    generation,
                    candidate: files::store(root, &snapshot)?,
                    candidate_revision: snapshot.report.revision,
                    state: State::Draft,
                    eligible: trial.eligible,
                    trial: Some(trial_id),
                }
            }
        };
        index
            .repository
            .operations
            .insert(id.clone(), entry.clone());
        index.publish(root)?;
        Ok((entry, work))
    }
}
