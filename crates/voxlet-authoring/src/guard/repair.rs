use super::{Evaluator, Policy, Report, Status};
use serde::{Deserialize, Serialize};
use voxlet_compiler::entity::{Document, Edit};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutation {
    pub rep: String,
    pub ops: Vec<Edit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Attempt {
    pub rule: String,
    pub proposed: Mutation,
    pub improved: bool,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct Trial {
    pub before: Report,
    pub after: Report,
    pub mutations: Vec<Mutation>,
    pub attempts: Vec<Attempt>,
    pub stop: String,
    pub eligible: bool,
    pub configured: bool,
    pub tracks: Vec<super::TrackProof>,
    #[serde(skip)]
    pub candidate: Document,
}

impl Report {
    fn improves(&self, old: &Report, target: &str) -> Result<(), String> {
        if old.policy_id != self.policy_id {
            return Err("policy changed".into());
        }
        for (id, was) in &old.checks {
            let now = self.checks.get(id).ok_or("missing check")?;
            if now.status == Status::Unknown {
                return Err(format!("{id}: missing evidence"));
            }
            if (was.status == Status::Pass && now.status != Status::Pass)
                || now.error > was.error
                || (id == target && now.error == was.error)
            {
                return Err(format!("{id}: regressed or no improvement"));
            }
        }
        Ok(())
    }
}

impl Policy {
    /// Manual changes still run every frozen check. A failed candidate is inspectable
    /// and cannot be promoted by the repository.
    pub fn trial(&self, original: &Document, changes: &[Mutation]) -> Result<Trial, String> {
        if changes.is_empty() {
            return Err("missing changes".into());
        }
        let mut evaluator = Evaluator::default();
        let before = evaluator.run(original, self)?;
        let mut candidate = original.clone();
        for change in changes {
            candidate = candidate.edited(&change.rep, &change.ops)?;
        }
        let after = evaluator.run(&candidate, self)?;
        let tracks = evaluator.tracks(&candidate, self, &after, changes);
        let configured = !self.rules.is_empty();
        let missing = tracks.iter().any(|t| !t.uncovered.is_empty());
        let eligible = before.revision != after.revision
            && after.satisfied()
            && tracks.iter().all(|t| t.playback_error.is_none())
            && (!configured || !missing);
        let stop = if !after.satisfied() || tracks.iter().any(|t| t.playback_error.is_some()) {
            "rejected"
        } else if !configured {
            "unchecked"
        } else if missing {
            "missing_action_goals"
        } else if eligible {
            "passed"
        } else {
            "unchanged"
        };
        Ok(Trial {
            before,
            after,
            candidate,
            mutations: changes.to_vec(),
            attempts: vec![],
            configured,
            tracks,
            stop: stop.into(),
            eligible,
        })
    }

    pub fn repair(&self, original: &Document, budget: u16) -> Result<Trial, String> {
        let mut evaluator = Evaluator::default();
        let before = evaluator.run(original, self)?;
        let mut after = before.clone();
        let mut candidate = original.clone();
        let mut attempts = vec![];
        let mut mutations = vec![];
        let stop = 'search: loop {
            if self.rules.is_empty() {
                break "unchecked";
            }
            if after.passed() {
                break if mutations.is_empty() {
                    "already_satisfied"
                } else {
                    "passed"
                };
            }
            if after.checks.values().any(|c| c.status == Status::Unknown) {
                break "insufficient_evidence";
            }
            for (id, failed) in &after.checks {
                if failed.status != Status::Fail {
                    continue;
                }
                for edit in &failed.allowed_edits {
                    if attempts.len() >= budget as usize {
                        break 'search "budget_exhausted";
                    }
                    let proposed = Mutation {
                        rep: self.rules[id].rep.clone(),
                        ops: vec![edit.clone()],
                    };
                    let result = candidate
                        .edited(&proposed.rep, &proposed.ops)
                        .and_then(|doc| {
                            let report = evaluator.run(&doc, self)?;
                            report.improves(&after, id)?;
                            Ok((doc, report))
                        });
                    attempts.push(Attempt {
                        rule: id.clone(),
                        proposed: proposed.clone(),
                        improved: result.is_ok(),
                        reason: result
                            .as_ref()
                            .err()
                            .cloned()
                            .unwrap_or_else(|| "improved".into()),
                    });
                    if let Ok((doc, report)) = result {
                        mutations.push(proposed);
                        candidate = doc;
                        after = report;
                        continue 'search;
                    }
                }
            }
            break "no_safe_improvement";
        };
        Ok(Trial {
            configured: !self.rules.is_empty(),
            tracks: vec![],
            eligible: after.passed() && !mutations.is_empty(),
            before,
            after,
            candidate,
            mutations,
            attempts,
            stop: stop.into(),
        })
    }
}
