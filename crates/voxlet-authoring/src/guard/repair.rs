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
        self.trial_observing(original, changes, base, before, |_, _| Ok(()))
    }

    pub(crate) fn trial_observing(
        &self,
        original: &Document,
        changes: &[Mutation],
        base: &Compilation,
        before: Report,
        observe: impl FnMut(
            usize,
            voxlet_compiler::pipelines::surface::Midpoint<'_>,
        ) -> Result<(), String>,
    ) -> Result<(Trial, Compilation), String> {
        if changes.is_empty() {
            return Err("missing changes".into());
        }
        let (candidate, build) = base.edited_observing(
            original,
            changes.iter().map(|m| (m.rep.as_str(), m.ops.as_slice())),
            observe,
        )?;
        let trial = self.assess(original, before, changes, candidate, &build)?;
        Ok((trial, build))
    }

    pub(crate) fn revalidate(
        &self,
        base: &Document,
        before: &Report,
        changes: &[Mutation],
        observe: impl FnMut(
            usize,
            voxlet_compiler::pipelines::surface::Midpoint<'_>,
        ) -> Result<(), String>,
    ) -> Result<(Report, Compilation), String> {
        let (candidate, build) = Compilation::replay_observing(
            base,
            changes.iter().map(|m| (m.rep.as_str(), m.ops.as_slice())),
            observe,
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

impl CalibrationProposalSpec {
    // Recheck the exact operations on disk when accepting drafts created by older tools.
    pub(crate) fn validate_scope(
        &self,
        original: &Document,
        base_revision: &str,
        base_deviation: Option<&crate::scene::measure::DeviationReport>,
    ) -> Result<(), String> {
        if self.base_revision != base_revision {
            return Err("stale proposal base_revision".into());
        }
        if self.allowed_reps.is_empty()
            || self.allowed_parts.is_empty()
            || self.allowed_ops.is_empty()
            || self.reason.trim().is_empty()
            || self.expected_improvement.trim().is_empty()
            || self.ai_audit.as_ref().is_some_and(|a| {
                a.model.trim().is_empty()
                    || a.input_revision != self.base_revision
                    || a.calls == 0
                    || a.retries >= a.calls
            })
        {
            return Err("proposal requires explicit scope, rationale and valid provenance".into());
        }
        if self.mutations.is_empty() {
            return Err("proposal contains no mutations".into());
        }
        let op_count: usize = self.mutations.iter().map(|m| m.ops.len()).sum();
        if op_count > self.max_budget as usize {
            return Err(format!(
                "proposal exceeds mutation budget ({op_count} > {})",
                self.max_budget
            ));
        }
        let shared_motion_allowed = original
            .representations
            .keys()
            .all(|rep| self.allowed_reps.contains(rep));
        for m in &self.mutations {
            if !self.allowed_reps.contains(&m.rep) {
                return Err(format!("proposal touches unauthorized rep '{}'", m.rep));
            }
            for edit in &m.ops {
                use voxlet_compiler::entity::{Change, DriverTargetSpec};
                match &edit.change {
                    Change::UpsertDriver {
                        driver_id,
                        spec: driver,
                    } => {
                        let part = match &driver.target {
                            DriverTargetSpec::BoneAngle { part, .. }
                            | DriverTargetSpec::BoneTrs { part }
                            | DriverTargetSpec::MorphWeight { part, .. } => part,
                            _ => return Err("unsupported calibration target".into()),
                        };
                        if driver.rep.as_ref() != Some(&m.rep)
                            || part != &edit.part
                            || original
                                .drivers
                                .get(driver_id)
                                .is_some_and(|d| d.target != driver.target || d.rep != driver.rep)
                        {
                            return Err("driver crosses authorized scope".into());
                        }
                    }
                    Change::UpsertMorphTarget { name, spec: target } => {
                        let Some(voxlet_compiler::entity::Representation::Surface(surface)) =
                            original.representations.get(&m.rep)
                        else {
                            return Err("expected a particle surface".into());
                        };
                        if target.part != edit.part
                            || surface
                                .morph_targets
                                .get(name)
                                .is_some_and(|old| old.part != edit.part)
                        {
                            return Err("morph crosses authorized scope".into());
                        }
                    }
                    Change::Angle { action, .. }
                    | Change::ShiftLayer { action, .. }
                    | Change::InsertKey { action, .. }
                    | Change::UpdateKey { action, .. }
                    | Change::RemoveKey { action, .. } => {
                        if !shared_motion_allowed
                            && matches!(
                                edit.change,
                                Change::Angle { .. }
                                    | Change::InsertKey { local: false, .. }
                                    | Change::UpdateKey { local: false, .. }
                                    | Change::RemoveKey { local: false, .. }
                            )
                        {
                            return Err("shared motion touches an unauthorized representation; use local keys".into());
                        }
                        if base_deviation.is_some_and(|d| d.action != *action) {
                            return Err("unexpected action in calibration edit".into());
                        }
                    }
                    _ => return Err("unsupported calibration operation".into()),
                }
                if !self.allowed_parts.contains(&edit.part) {
                    return Err(format!(
                        "proposal touches unauthorized part '{}'",
                        edit.part
                    ));
                }
                if let Some(part) = original.parts.get(&edit.part) {
                    let field = edit.change.field();
                    if part.locked.contains(&field) {
                        return Err(format!(
                            "proposal touches locked field {field:?} on '{}'",
                            edit.part
                        ));
                    }
                }
                let op_val = serde_json::to_value(&edit.change).map_err(|e| e.to_string())?;
                let op_name = op_val["op"].as_str().unwrap_or("");
                if !self.allowed_ops.iter().any(|a| a == op_name) {
                    return Err(format!("proposal uses disallowed op '{op_name}'"));
                }
            }
        }
        Ok(())
    }
}

impl Policy {
    /// Guarded calibration proposal validation & staging (N2/N3).
    ///
    /// Enforces locked parts, allowed parts/ops, stale base revision, budget caps,
    /// occlusion regressions, neighbor-angle regressions, and strict improvement
    /// without ever auto-accepting a candidate.
    pub(crate) fn propose_calibration_using(
        &self,
        original: &Document,
        spec: &CalibrationProposalSpec,
        base: &Compilation,
        before: Report,
        base_deviation: Option<&crate::scene::measure::DeviationReport>,
        candidate_deviation: Option<&crate::scene::measure::DeviationReport>,
    ) -> Result<(Trial, Compilation, CalibrationCandidateAudit), String> {
        spec.validate_scope(original, &before.revision, base_deviation)?;
        let (mut trial, compiled) = self.trial_using(original, &spec.mutations, base, before)?;

        let mut holdout_passed: Option<bool> = None;
        let mut neighbor_regressed = false;
        let mut stop_reason = trial.stop.clone();

        if let (Some(bd), Some(cd)) = (base_deviation, candidate_deviation) {
            if bd.entity_revision != spec.base_revision
                || cd.entity_revision != trial.after.revision
                || bd.rep != cd.rep
                || bd.action != cd.action
                || bd.time_ms != cd.time_ms
                || !original.actions.contains_key(&bd.action)
                || spec.mutations.iter().any(|m| m.rep != bd.rep)
            {
                return Err("deviation evidence does not match the base and candidate".into());
            }
            if cd.has_occlusion_failure() {
                neighbor_regressed = true;
                stop_reason = "occlusion_regression".into();
                trial.eligible = false;
            } else {
                for cv in &cd.views {
                    if let Some(bv) = bd.views.iter().find(|v| v.view_id == cv.view_id) {
                        let b_max = bv
                            .anchor_errors
                            .iter()
                            .map(|a| a.px_error)
                            .fold(0.0f32, f32::max);
                        let c_max = cv
                            .anchor_errors
                            .iter()
                            .map(|a| a.px_error)
                            .fold(0.0f32, f32::max);
                        if c_max > b_max + 0.5
                            || cv.contour_iou < bv.contour_iou
                            || bv
                                .fine_line_breaks
                                .is_some_and(|old| cv.fine_line_breaks.is_none_or(|n| n > old))
                            || bv.round_trip_flicker.is_some_and(|old| {
                                cv.round_trip_flicker.is_none_or(|n| n > old + 1e-6)
                            })
                            || bv.occlusion_checks.iter().any(|o| {
                                o.ok == Some(true)
                                    && !cv
                                        .occlusion_checks
                                        .iter()
                                        .any(|c| c.pair == o.pair && c.ok == Some(true))
                            })
                            || bv.anchor_errors.iter().any(|a| {
                                cv.anchor_errors.iter().any(|c| {
                                    c.anchor_id == a.anchor_id && c.px_error > a.px_error + 0.5
                                })
                            })
                        {
                            neighbor_regressed = true;
                            stop_reason = format!("neighbor_regressed:{}", cv.view_id);
                            trial.eligible = false;
                            break;
                        }
                    }
                }
            }
            if !neighbor_regressed {
                // A holdout can veto a change, but it cannot be the only
                // reason to prefer the candidate over the confirmed source.
                for role in [Some(crate::calibration::CalibrationRole::Fit), None] {
                    match (
                        bd.mean_anchor_error_for(role),
                        cd.mean_anchor_error_for(role),
                    ) {
                        (Some(before), Some(after)) if after + 1e-4 < before => continue,
                        (Some(_), Some(_)) => stop_reason = "no_improvement".into(),
                        _ => stop_reason = "insufficient_evidence".into(),
                    }
                    trial.eligible = false;
                    break;
                }
            }
            let has_holdout = cd
                .views
                .iter()
                .any(|v| v.role == crate::calibration::CalibrationRole::Holdout);
            if has_holdout {
                holdout_passed = Some(!cd.has_occlusion_failure() && !neighbor_regressed);
            }
        } else {
            trial.eligible = false;
            stop_reason = "insufficient_evidence".into();
        }
        trial.stop = stop_reason.clone();
        let audit = CalibrationCandidateAudit {
            proposal: spec.clone(),
            base_deviation: base_deviation.cloned(),
            candidate_deviation: candidate_deviation.cloned(),
            holdout_passed,
            neighbor_regressed,
            stop_reason,
            eligible_for_human_review: trial.eligible,
        };
        Ok((trial, compiled, audit))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiCallAudit {
    pub model: String,
    pub input_revision: String,
    pub duration_ms: u64,
    pub calls: u32,
    pub retries: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CalibrationProposalSpec {
    pub base_revision: String,
    pub calibration_revision: String,
    #[serde(default)]
    pub allowed_reps: Vec<String>,
    #[serde(default)]
    pub allowed_parts: Vec<String>,
    #[serde(default)]
    pub allowed_ops: Vec<String>,
    pub reason: String,
    pub expected_improvement: String,
    pub max_budget: u16,
    pub mutations: Vec<Mutation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_audit: Option<AiCallAudit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationCandidateAudit {
    pub proposal: CalibrationProposalSpec,
    pub base_deviation: Option<crate::scene::measure::DeviationReport>,
    pub candidate_deviation: Option<crate::scene::measure::DeviationReport>,
    pub holdout_passed: Option<bool>,
    pub neighbor_regressed: bool,
    pub stop_reason: String,
    pub eligible_for_human_review: bool,
}
impl CalibrationProposalSpec {
    pub(crate) fn validate_project(
        &self,
        project: &crate::calibration::CalibrationProject,
        base: Option<&crate::scene::measure::DeviationReport>,
        candidate: Option<&crate::scene::measure::DeviationReport>,
    ) -> Result<(), String> {
        use crate::calibration::{AnchorRole, CalibrationRole};
        if self.calibration_revision != project.revision_id()?
            || project.entity_revision != self.base_revision
        {
            return Err("proposal calibration or entity revision is stale".into());
        }
        for report in [base, candidate].into_iter().flatten() {
            if report.calibration_revision != self.calibration_revision
                || report.fitting_mode
                || report.views.len() != project.views.len()
                || !self.allowed_reps.contains(&report.rep)
            {
                return Err(
                    "expected full evidence for this calibration and representation".into(),
                );
            }
            let mut seen = std::collections::BTreeSet::new();
            for v in &report.views {
                let view = project
                    .views
                    .get(&v.view_id)
                    .ok_or("unknown calibration view")?;
                if !seen.insert(&v.view_id)
                    || view.role != v.role
                    || report.point_budget != view.render.particle_budget
                {
                    return Err("duplicate view or changed role or point budget".into());
                }
                let mut anchors = std::collections::BTreeSet::new();
                for err in &v.anchor_errors {
                    if !err.visible
                        || !anchors.insert(&err.anchor_id)
                        || !view.anchors.iter().any(|a| {
                            a.visible && a.role == AnchorRole::Validation && a.id == err.anchor_id
                        })
                        || !err.px_error.is_finite()
                        || (err.px_error - err.px_delta[0].hypot(err.px_delta[1])).abs() > 1e-3
                    {
                        return Err("invalid or non-independent validation anchor".into());
                    }
                }
                if view.reference.is_none()
                    || v.contour_iou.is_none_or(|x| !(0.0..=1.0).contains(&x))
                    || v.round_trip_flicker
                        .is_some_and(|x| !(0.0..=1.0).contains(&x))
                    || anchors.is_empty()
                    || view.anchors.iter().any(|a| {
                        a.visible && a.role == AnchorRole::Validation && !anchors.contains(&a.id)
                    })
                {
                    return Err("incomplete view evidence".into());
                }
            }
        }
        if base.is_some()
            && candidate.is_some()
            && ![CalibrationRole::Fit, CalibrationRole::Holdout]
                .into_iter()
                .all(|role| project.views.values().any(|v| v.role == role))
        {
            return Err("calibration verification requires both fit and holdout views".into());
        }
        // A different view id does not make a repeated crop or a full turn
        // independent. Multiple angles on the same atlas are still valid.
        let holdouts = || {
            project
                .views
                .values()
                .filter(|v| v.role == CalibrationRole::Holdout)
        };
        let same_angle = |a: f32, b: f32| {
            let gap = (a.rem_euclid(360.0) - b.rem_euclid(360.0)).abs();
            gap.min(360.0 - gap) < 1e-4
        };
        for fit in project
            .views
            .values()
            .filter(|v| v.role == CalibrationRole::Fit)
        {
            if holdouts().any(|test| {
                same_angle(fit.yaw_deg, test.yaw_deg)
                    || fit
                        .reference
                        .as_ref()
                        .zip(test.reference.as_ref())
                        .is_some_and(|(a, b)| {
                            a.content_id.eq_ignore_ascii_case(&b.content_id)
                                && a.crop_rect == b.crop_rect
                        })
            }) {
                return Err("a holdout must have an independent angle and reference crop".into());
            }
        }
        for edit in self.mutations.iter().flat_map(|m| &m.ops) {
            if let voxlet_compiler::entity::Change::UpsertDriver { spec, .. } = &edit.change {
                if matches!(
                    spec.input,
                    voxlet_compiler::entity::DriverInputSpec::ViewAzimuthDeg { .. }
                ) && spec
                    .samples
                    .iter()
                    .any(|s| holdouts().any(|v| same_angle(s.input, v.yaw_deg)))
                {
                    return Err("a holdout angle cannot be a correction key".into());
                }
            }
        }
        Ok(())
    }
}
