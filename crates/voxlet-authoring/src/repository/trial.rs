//! Views of the same immutable trial record. A receipt can skip large edit
//! arrays without changing the format used for full audits and replay.
use super::{files, Index, Mutation};
use crate::{guard::CalibrationCandidateAudit, shape_math::form::FormTrace};
use serde::{de::IgnoredAny, Deserialize, Deserializer};
use serde_json::Value;
use std::path::Path;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct TrialSummary {
    pub work: Value,
    pub tracks: Value,
    pub stop: Value,
    pub attempts: Value,
    pub joint_impacts: Option<Value>,
    pub calibration_audit: Option<Value>,
    pub shape_summary: Option<Value>,
    pub identity_summary: Option<Value>,
}

// Even a null audit must trigger the human-review gate. Only a missing
// field permits ordinary replay, regardless of the incoming accept request.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(deserializer).map(|_| true)
}

#[derive(Deserialize)]
struct Replay<T> {
    mutations: T,
    #[serde(default, deserialize_with = "present")]
    calibration_audit: bool,
}

#[derive(Deserialize)]
struct IdentityReplay {
    mutations: Vec<Mutation>,
    #[serde(default, deserialize_with = "present")]
    calibration_audit: bool,
    #[serde(default)]
    form_traces: Vec<FormTrace>,
}

fn calibration_audit(
    bytes: &[u8],
    has_audit: bool,
) -> Result<Option<CalibrationCandidateAudit>, String> {
    if !has_audit {
        return Ok(None);
    }

    // Calibration alone also requires equality of the original JSON
    // values, before defaults or numeric conversions in typed edits.
    #[derive(Deserialize)]
    struct Calibration {
        mutations: Value,
        calibration_audit: Value,
    }
    let raw: Calibration = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if raw.calibration_audit["proposal"]["mutations"] != raw.mutations {
        return Err("proposal and replayed operations differ".into());
    }
    serde_json::from_value(raw.calibration_audit)
        .map(Some)
        .map_err(|e| e.to_string())
}

pub(super) type AcceptTrial = (
    Vec<Mutation>,
    Option<CalibrationCandidateAudit>,
    Vec<FormTrace>,
);

impl Index {
    fn trial_id(&self, id: &str) -> Result<&str, String> {
        self.repository
            .operations
            .get(id)
            .and_then(|e| e.trial.as_deref())
            .ok_or_else(|| "missing trial".into())
    }

    pub fn trial_result(&self, root: &Path, id: &str) -> Result<Value, String> {
        files::record(root, self.trial_id(id)?)
    }

    pub fn trial_summary(&self, root: &Path, id: &str) -> Result<TrialSummary, String> {
        files::record(root, self.trial_id(id)?)
    }

    pub fn is_calibration_trial(&self, root: &Path, id: &str) -> Result<bool, String> {
        let stored: Replay<IgnoredAny> = files::record(root, self.trial_id(id)?)?;
        Ok(stored.calibration_audit)
    }

    pub(super) fn trial_for_accept(
        &self,
        root: &Path,
        id: &str,
        with_bindings: bool,
    ) -> Result<AcceptTrial, String> {
        let bytes = files::record_bytes(root, self.trial_id(id)?)?;
        let (mutations, has_audit, form_traces) = if with_bindings {
            let replay: IdentityReplay =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            (
                replay.mutations,
                replay.calibration_audit,
                replay.form_traces,
            )
        } else {
            let replay: Replay<Vec<Mutation>> =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            (replay.mutations, replay.calibration_audit, Vec::new())
        };
        let proof = calibration_audit(&bytes, has_audit)?;
        Ok((mutations, proof, form_traces))
    }

    pub(super) fn trial_for_identity(
        &self,
        root: &Path,
        id: &str,
    ) -> Result<(Vec<Mutation>, Vec<FormTrace>), String> {
        let (mutations, _, form_traces) = self.trial_for_accept(root, id, true)?;
        Ok((mutations, form_traces))
    }
}
