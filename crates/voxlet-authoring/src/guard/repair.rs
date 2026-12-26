use super::{Compilation, Policy, Report, Status};
use serde::{Deserialize, Serialize};
use voxlet_compiler::entity::BuildWork;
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
    pub work: BuildWork,
    pub before: Report,
    pub after: Report,
    pub mutations: Vec<Mutation>,
    pub attempts: Vec<Attempt>,
    pub stop: String,
    pub eligible: bool,
    pub configured: bool,
    pub tracks: Vec<super::TrackProof>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub joint_impacts: std::collections::BTreeMap<String, super::JointImpact>,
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
        let base = Compilation::new(original)?;
        let before = self.inspect_compilation(original, &base)?;
        self.trial_using(original, changes, &base, before)
            .map(|(trial, _)| trial)
    }

    pub(crate) fn trial_using(
        &self,
        original: &Document,
        changes: &[Mutation],
        base: &Compilation,
        before: Report,
    ) -> Result<(Trial, Compilation), String> {
        if changes.is_empty() {
            return Err("missing changes".into());
        }
        let (candidate, build) = base.edited(
            original,
            changes.iter().map(|m| (m.rep.as_str(), m.ops.as_slice())),
        )?;
        let trial = self.assess(original, before, changes, candidate, &build)?;
        Ok((trial, build))
    }

    pub(crate) fn revalidate(
        &self,
        base: &Document,
        before: &Report,
        changes: &[Mutation],
    ) -> Result<(Report, Compilation), String> {
        let (candidate, build) = Compilation::replay(
            base,
            changes.iter().map(|m| (m.rep.as_str(), m.ops.as_slice())),
        )?;
        let trial = self.assess(base, before.clone(), changes, candidate, &build)?;
        if !trial.eligible {
            return Err("candidate failed revalidation".into());
        }
        Ok((trial.after, build))
    }

    fn assess(
        &self,
        original: &Document,
        before: Report,
        changes: &[Mutation],
        candidate: Document,
        build: &Compilation,
    ) -> Result<Trial, String> {
        let after = self.inspect_compilation(&candidate, build)?;
        let joint_impacts = super::readiness::joint_impacts(original, &candidate, changes)?;
        let tracks = self.tracks(&candidate, build, &before, &after, changes, &joint_impacts);
        let configured = !self.rules.is_empty();
        let missing = tracks.iter().any(|t| !t.uncovered.is_empty());
        let eligible = before.revision != after.revision
            && after.satisfied()
            && tracks.iter().all(super::TrackProof::passed)
            && (!configured || !missing);
        let stop = if !after.satisfied() || tracks.iter().any(|t| !t.passed()) {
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
            work: build.work().clone(),
            before,
            after,
            candidate,
            mutations: changes.to_vec(),
            attempts: vec![],
            configured,
            tracks,
            joint_impacts,
            stop: stop.into(),
            eligible,
        })
    }

    pub fn repair(&self, original: &Document, budget: u16) -> Result<Trial, String> {
        let base = Compilation::new(original)?;
        let before = self.inspect_compilation(original, &base)?;
        self.repair_using(original, budget, base, before)
            .map(|(t, _)| t)
    }

    pub(crate) fn repair_using(
        &self,
        original: &Document,
        budget: u16,
        mut build: Compilation,
        before: Report,
    ) -> Result<(Trial, Compilation), String> {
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
                    let result = build
                        .edited(
                            &candidate,
                            [(proposed.rep.as_str(), proposed.ops.as_slice())],
                        )
                        .and_then(|(doc, next)| {
                            let report = self.inspect_compilation(&doc, &next)?;
                            report.improves(&after, id)?;
                            Ok((doc, report, next))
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
                    if let Ok((doc, report, next)) = result {
                        build = next;
                        mutations.push(proposed);
                        candidate = doc;
                        after = report;
                        continue 'search;
                    }
                }
            }
            break "no_safe_improvement";
        };
        // Independent timed repairs have the same coverage requirements as
        // manual edits, including after a draft is reopened and replayed.
        let tracks = self.tracks(
            &candidate,
            &build,
            &before,
            &after,
            &mutations,
            &Default::default(),
        );
        let stop = if tracks.iter().any(|t| !t.passed()) {
            "rejected"
        } else if stop == "passed" && tracks.iter().any(|t| !t.uncovered.is_empty()) {
            "missing_action_goals"
        } else {
            stop
        };
        Ok((
            Trial {
                work: build.work().clone(),
                configured: !self.rules.is_empty(),
                tracks,
                joint_impacts: Default::default(),
                eligible: stop == "passed",
                before,
                after,
                candidate,
                mutations,
                attempts,
                stop: stop.into(),
            },
            build,
        ))
    }
}
