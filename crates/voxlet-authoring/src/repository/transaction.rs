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
                let ops: Vec<Mutation> = serde_json::from_value(audit["mutations"].clone())
                    .map_err(|e| e.to_string())?;
                // Repeat typed edits from the confirmed base to enforce locks and
                // unchanged goals even across restarts. Ignore any cached verdict.
                let (replay, compiled) =
                    policy.revalidate(&current.source(root)?, &current.report, &ops)?;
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
        };
        index
            .repository
            .operations
            .insert(id.clone(), entry.clone());
        index.publish(root)?;
        Ok((entry, work))
    }
}
