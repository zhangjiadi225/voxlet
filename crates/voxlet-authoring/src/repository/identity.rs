//! Read the stored edits even when the public draft receipt is compact,
//! and attach immutable named identity bindings to exact snapshot records.
use super::{files, Index, Snapshot};
use crate::identity::{migration::DraftRequest, ActionMatch, Bindings, NamedTarget};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::Path;

// Reject present null or non-string values while allowing legacy snapshot
// records that omit identity_record altogether.
fn present_record<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(super) fn at_generation(index: &Index, generation: usize) -> Result<&str, String> {
    let slot = generation
        .checked_sub(1)
        .ok_or("history generation is 1-based")?;
    index
        .repository
        .history
        .get(slot)
        .map(String::as_str)
        .ok_or_else(|| format!("missing history generation {generation}"))
}

pub(crate) fn load(
    root: &Path,
    snapshot_id: &str,
    snapshot: &Snapshot,
) -> Result<Option<Bindings>, String> {
    #[derive(Deserialize)]
    struct Reference {
        #[serde(default, deserialize_with = "present_record")]
        identity_record: Option<String>,
    }

    let stored: Reference = files::record(root, snapshot_id)?;
    let Some(record_id) = stored.identity_record else {
        return Ok(None);
    };
    let bindings: Bindings = files::record(root, &record_id)?;
    bindings.check(&snapshot.build.entity_id, &snapshot.report.revision)?;
    Ok(Some(bindings))
}

pub(crate) fn store(
    root: &Path,
    snapshot: &Snapshot,
    bindings: Option<&Bindings>,
) -> Result<String, String> {
    let Some(bindings) = bindings else {
        return files::store(root, snapshot);
    };
    bindings.check(&snapshot.build.entity_id, &snapshot.report.revision)?;
    let identity_record = files::store(root, bindings)?;

    #[derive(Serialize)]
    struct StoredSnapshot<'a> {
        #[serde(flatten)]
        snapshot: &'a Snapshot,
        identity_record: &'a str,
    }

    files::store(
        root,
        &StoredSnapshot {
            snapshot,
            identity_record: &identity_record,
        },
    )
}

impl Index {
    pub fn identity_bindings(
        root: &Path,
        generation: Option<usize>,
    ) -> Result<serde_json::Value, String> {
        let index = Self::open(root)?;
        let (generation, snapshot_id, snapshot) = match generation {
            Some(generation) => {
                let snapshot_id = at_generation(&index, generation)?;
                let snapshot: Snapshot = files::record(root, snapshot_id)?;
                if snapshot.report.policy_id != index.policy_for(&snapshot)?.id()? {
                    return Err("snapshot policy mismatch".into());
                }
                (generation, snapshot_id, snapshot)
            }
            None => {
                let snapshot = index.current(root)?;
                let generation = index.repository.history.len();
                let snapshot_id = at_generation(&index, generation)?;
                (generation, snapshot_id, snapshot)
            }
        };
        snapshot.verify(root)?;
        let doc = snapshot.source(root)?;
        let bindings = load(root, snapshot_id, &snapshot)?;
        let identity_id = match &bindings {
            Some(bindings) => {
                let compiled = snapshot.reopen_for_edit(root, &doc)?;
                bindings.validate(&doc, &compiled)?;
                Some(bindings.id()?)
            }
            None => None,
        };
        Ok(serde_json::json!({
            "entity_id": snapshot.build.entity_id,
            "revision": snapshot.report.revision,
            "generation": generation,
            "snapshot_id": snapshot_id,
            "identity_id": identity_id,
            "bindings": bindings,
        }))
    }

    pub fn identity_catalog(
        root: &Path,
        target: Option<&NamedTarget>,
    ) -> Result<serde_json::Value, String> {
        // Inspect only the active accepted history snapshot from one index view.
        let index = Self::open(root)?;
        let snapshot = index.current(root)?;
        let generation = index.repository.history.len();
        let snapshot_id = at_generation(&index, generation)?;
        let bindings = load(root, snapshot_id, &snapshot)?;
        let mut catalog = if let Some(target) = target {
            let doc = snapshot.source(root)?;
            // `reopen_for_edit` validates reopened artifacts and verifies the rest via `verify_except`.
            let compiled = snapshot.reopen_for_edit(root, &doc)?;
            crate::identity::inspect_target(&doc, &compiled, bindings.as_ref(), target)?
        } else {
            crate::identity::catalog(
                &snapshot.build.entity_id,
                &snapshot.report.revision,
                bindings.as_ref(),
            )?
        };
        let object = catalog
            .as_object_mut()
            .ok_or("identity catalog must be a JSON object")?;
        object.insert("generation".into(), serde_json::json!(generation));
        Ok(catalog)
    }

    pub fn identity_match(
        root: &Path,
        revision: &str,
        matching: &ActionMatch,
    ) -> Result<serde_json::Value, String> {
        // Inspect only the active accepted history snapshot from one index view.
        let index = Self::open(root)?;
        let snapshot = index.current(root)?;
        if snapshot.report.revision != revision {
            return Err("stale revision".into());
        }
        let generation = index.repository.history.len();
        let snapshot_id = at_generation(&index, generation)?;
        let bindings = load(root, snapshot_id, &snapshot)?;
        let doc = snapshot.source(root)?;
        // `reopen_for_edit` validates reopened artifacts and verifies the rest via `verify_except`.
        let compiled = snapshot.reopen_for_edit(root, &doc)?;
        let mut report = matching.inspect(&doc, &compiled, bindings.as_ref())?;
        let object = report
            .as_object_mut()
            .ok_or("identity match report must be a JSON object")?;
        object.insert("generation".into(), serde_json::json!(generation));
        Ok(report)
    }

    pub fn identity_draft(
        root: &Path,
        id: &str,
        request: &DraftRequest,
    ) -> Result<serde_json::Value, String> {
        // Resolve the operation against the live ledger, even after a restart.
        let index = Self::open(root)?;
        let current = index.current(root)?;
        let draft = index.draft(root, id)?;
        let entry = &index.repository.operations[id];
        if entry.base_revision != request.base_revision
            || current.report.revision != request.base_revision
            || entry.generation != index.repository.history.len()
            || entry.candidate_revision != request.candidate_revision
        {
            return Err("stale or superseded identity draft".into());
        }
        let policy = index.policy_for(&draft)?;
        policy.preserves(&index.policy_for(&current)?)?;
        let (changes, form_traces) = index.trial_for_identity(root, id)?;
        draft.verify(root)?;
        draft.source(root)?;
        let doc = current.source(root)?;
        let base = current.reopen_for_edit(root, &doc)?;
        request.inspect(
            &doc,
            &policy,
            &changes,
            &base,
            (&draft.report, entry.eligible),
            &form_traces,
        )
    }
}
