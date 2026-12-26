use super::{files, Command, Entry, Index, Request, Snapshot, State};
use crate::guard::Mutation;
use std::path::Path;
use voxlet_compiler::entity::BuildWork;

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
        let active_policy = index.policy_for(&current)?;
        let active_policy = match &command.request {
            Request::Trial {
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
            Request::Trial { .. } | Request::Repair { .. } => {
                let doc = current.source(root)?;
                let base = current.reopen_for_edit(root, &doc)?;
                let policy = active_policy;
                let before = policy.inspect_compilation(&doc, &base)?;
                let (trial, compiled) = match &command.request {
                    Request::Trial { changes, .. } => {
                        policy.trial_using(&doc, changes, &base, before)?
                    }
                    Request::Repair { budget } => {
                        policy.repair_using(&doc, *budget, base, before)?
                    }
                    _ => unreachable!(),
                };
                work = Some(compiled.work().clone());
                let trial_id = files::store(root, &trial)?;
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
                let audit = index.trial_result(root, id)?;
                let source = current.source(root)?;
                if let Some(calibration) = audit.get("calibration_audit") {
                    if calibration["proposal"]["mutations"] != audit["mutations"] {
                        return Err("proposal and replayed operations differ".into());
                    }
                    let proof: crate::guard::CalibrationCandidateAudit =
                        serde_json::from_value(calibration.clone()).map_err(|e| e.to_string())?;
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
                let ops: Vec<Mutation> = serde_json::from_value(audit["mutations"].clone())
                    .map_err(|e| e.to_string())?;
                // Repeat typed edits from the confirmed base to enforce locks and
                // unchanged goals even across restarts. Ignore any cached verdict.
                let (replay, compiled) = policy.revalidate(&source, &current.report, &ops)?;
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
                draft.source(root)?;
                draft.report = replay;
                draft.approve(root, &policy, review.clone())?;
                entry.candidate = files::store(root, &draft)?;
                index.repository.history.push(entry.candidate.clone());
                index.build = draft.build;
                entry.state = State::Accepted;
                entry
            }
            Request::Approve { review, .. } => {
                current.verify(root)?;
                let mut snapshot = current;
                let report = active_policy.inspect(&snapshot.source(root)?)?;
                if !report.passed() || report.artifacts != snapshot.report.artifacts {
                    return Err(
                        "approval requires declared passing checks on current artifacts".into(),
                    );
                }
                snapshot.report = report;
                if snapshot.report.policy_id != index.repository.policy.id()? {
                    snapshot.goals = Some(active_policy.clone());
                }
                snapshot.approve(root, &active_policy, review.clone())?;
                let candidate = files::store(root, &snapshot)?;
                index.repository.history.push(candidate.clone());
                Entry {
                    request_id,
                    base_revision: command.base_revision.clone(),
                    generation,
                    candidate,
                    candidate_revision: snapshot.report.revision,
                    state: State::Accepted,
                    eligible: true,
                    trial: None,
                }
            }
            Request::Discard => {
                let mut e = existing.ok_or("missing draft")?;
                e.state = State::Discarded;
                e
            }
            Request::Restore { revision } => {
                let mut found = None;
                for snapshot_id in index.repository.history.iter().rev() {
                    let snapshot: Snapshot = files::record(root, snapshot_id)?;
                    if snapshot.report.revision == *revision {
                        found = Some((snapshot_id.clone(), snapshot));
                        break;
                    }
                }
                let (reference, snapshot) = found.ok_or("revision was never active")?;
                snapshot.verify(root)?;
                snapshot.source(root)?;
                if snapshot.report.policy_id != index.policy_for(&snapshot)?.id()? {
                    return Err("restore policy mismatch".into());
                }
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
                let cal_id = files::store_calibration(root, project)?;
                index.repository.calibration_history.push(cal_id.clone());
                let mut snapshot = current;
                snapshot.calibration_revision = Some(cal_id.clone());
                snapshot.approved = false;
                snapshot.review = None;
                let candidate = files::store(root, &snapshot)?;
                index.repository.history.push(candidate.clone());
                Entry {
                    request_id,
                    base_revision: command.base_revision.clone(),
                    generation,
                    candidate,
                    candidate_revision: snapshot.report.revision,
                    state: State::Accepted,
                    eligible: true,
                    trial: None,
                }
            }
            Request::RelinkCalibration { view_id, image } => {
                let (_, existing_cal) = index
                    .active_calibration(root)?
                    .ok_or("no calibration project to relink")?;
                let updated = existing_cal.with_relinked_reference(view_id, image.clone())?;
                let cal_id = files::store_calibration(root, &updated)?;
                index.repository.calibration_history.push(cal_id.clone());
                let mut snapshot = current;
                snapshot.calibration_revision = Some(cal_id);
                snapshot.approved = false;
                snapshot.review = None;
                let candidate = files::store(root, &snapshot)?;
                index.repository.history.push(candidate.clone());
                Entry {
                    request_id,
                    base_revision: command.base_revision.clone(),
                    generation,
                    candidate,
                    candidate_revision: snapshot.report.revision,
                    state: State::Accepted,
                    eligible: true,
                    trial: None,
                }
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
