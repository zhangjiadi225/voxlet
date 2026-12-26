use super::{files, Command, Entry, Index, Request, Snapshot, State};
use crate::guard::Mutation;
use std::path::Path;

impl Index {
    /// Serialize updates across independent CLI / agent processes. No write to
    /// the active index occurs until all immutable dependencies have been checked.
    pub fn apply(root: &Path, command: &Command) -> Result<Entry, String> {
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
                        return Ok(entry.clone());
                    }
                }
                Request::Discard => {
                    if entry.state == State::Discarded {
                        return Ok(entry.clone());
                    }
                }
                _ if request_id == entry.request_id => return Ok(entry.clone()),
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
        let entry = match &command.request {
            Request::Trial { .. } | Request::Repair { .. } => {
                let doc = current.source(root)?;
                current.verify(root)?;
                let policy = &index.repository.policy;
                let trial = match &command.request {
                    Request::Trial { changes } => policy.trial(&doc, changes)?,
                    Request::Repair { budget } => policy.repair(&doc, *budget)?,
                    _ => unreachable!(),
                };
                let trial_id = files::store(root, &trial)?;
                let build = trial
                    .candidate
                    .materialize(root, None, Some(&current.build))?;
                let snapshot = Snapshot {
                    build,
                    report: trial.after,
                    review: None,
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
                let policy = &index.repository.policy;
                if policy.visual_review && review.is_none() {
                    return Err("image review is pending".into());
                }
                if review
                    .as_ref()
                    .is_some_and(|r| r.images.values().flatten().any(|p| p.capture.is_none()))
                {
                    return Err("new reviews require a playback capture".into());
                }
                let mut draft = index.draft(root, id)?;
                let audit = index.trial_result(root, id)?;
                let ops: Vec<Mutation> = serde_json::from_value(audit["mutations"].clone())
                    .map_err(|e| e.to_string())?;
                // Repeat typed edits from the confirmed base to enforce locks and
                // unchanged goals even across restarts. Ignore any cached verdict.
                let replay = policy.trial(&current.source(root)?, &ops)?;
                if !replay.eligible
                    || replay.after.revision != entry.candidate_revision
                    || replay.after.revision != draft.source(root)?.revision()?
                    || replay.after.artifacts != draft.report.artifacts
                {
                    return Err("candidate failed revalidation".into());
                }
                draft.report = replay.after;
                draft.review = review.clone();
                draft.verify(root)?;
                entry.candidate = files::store(root, &draft)?;
                index.repository.history.push(entry.candidate.clone());
                index.build = draft.build;
                entry.state = State::Accepted;
                entry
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
                if snapshot.report.policy_id != index.repository.policy.id()? {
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
        Ok(entry)
    }
}
