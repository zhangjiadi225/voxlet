//! One host-owned editing context. A session is neither a persistent project
//! nor an approval mechanism. An edit can only replace its named base.
use super::{Cast, Document, Inspection, Mutation, Output, Perform, Policy, Query, Trial};
use crate::{
    calibration::{CalibrationProject, ReferenceImageRef},
    guard::Report,
    identity::{
        migration::BindingMigration, ActionMatch, Bindings, Group, NamedEdit, NamedTarget, Table,
    },
    scene::{Provenance, Reference, Scene},
    shape_math::form::FormTrace,
};
use serde::{Deserialize, Deserializer};
use serde_json::json;
use std::collections::BTreeMap;
use voxlet_compiler::entity::Compilation;
use voxlet_format::VoxletLimits;

// Reject explicit `target: null` while still allowing omitted `target`.
fn present_target<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<NamedTarget>, D::Error> {
    NamedTarget::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionCommand {
    Append {
        sequence: u32,
        text: String,
        block: Option<String>,
    },
    Open {
        revision: Option<String>,
        #[serde(default)]
        policy: Policy,
    },
    Query {
        revision: String,
        request: Query,
    },
    ShapeTrial {
        base_revision: String,
        tasks: Vec<crate::shape_math::Task>,
        #[serde(default)]
        add_goals: Policy,
    },
    Trial {
        base_revision: String,
        changes: Vec<Mutation>,
        #[serde(default)]
        add_goals: Policy,
    },
    Repair {
        base_revision: String,
        budget: u16,
    },
    Discard {
        candidate_revision: String,
    },
    Accept {
        base_revision: String,
        candidate_revision: String,
    },
    IdentityDraft(Box<crate::identity::migration::DraftRequest>),
    SaveIdentity {
        base_revision: String,
        name: String,
        table: Box<Table>,
    },
    IdentityPartition {
        base_revision: String,
        identity_id: String,
        target: NamedTarget,
        groups: Vec<Group>,
    },
    IdentityLink {
        base_revision: String,
        matching: ActionMatch,
        match_id: String,
    },
    RestoreIdentity {
        base_revision: String,
        identity_id: String,
        bindings: Box<Bindings>,
    },
    IdentityBindings {
        revision: String,
    },
    IdentityCatalog {
        revision: String,
        #[serde(default, deserialize_with = "present_target")]
        target: Option<NamedTarget>,
    },
    IdentityMatch {
        revision: String,
        matching: ActionMatch,
    },
    IdentityTrial {
        base_revision: String,
        identity_id: String,
        target: NamedTarget,
        edit: NamedEdit,
        #[serde(default)]
        add_goals: Policy,
    },
    Export {
        revision: String,
    },
    Scene {
        revision: String,
        directory: String,
        cast: Box<Cast>,
        perform: Option<Perform>,
        #[serde(default)]
        inspection: Inspection,
        #[serde(default)]
        export: bool,
    },
    SaveCalibration {
        project: CalibrationProject,
    },
    RelinkCalibration {
        view_id: String,
        image: ReferenceImageRef,
    },
    GetCalibration,
    ProposeCalibration {
        spec: crate::guard::CalibrationProposalSpec,
        #[serde(default)]
        base_deviation: Option<Box<crate::scene::measure::DeviationReport>>,
        #[serde(default)]
        candidate_deviation: Option<Box<crate::scene::measure::DeviationReport>>,
    },
}

#[derive(Default)]
struct Upload {
    sequence: u32,
    bytes: usize,
    source: Vec<u8>,
    blocks: BTreeMap<String, Vec<u8>>,
}

impl Upload {
    fn append(
        &mut self,
        sequence: u32,
        block: Option<String>,
        text: String,
    ) -> Result<Output, String> {
        if sequence != self.sequence || text.is_empty() {
            return Err("expected a nonempty chunk in sequence".into());
        }
        let total = self
            .bytes
            .checked_add(text.len())
            .filter(|n| *n <= VoxletLimits::default().max_uncompressed_bytes)
            .ok_or("upload exceeds the workspace budget")?;
        let dest = if let Some(key) = block {
            if key.len() != 16 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid source content ID".into());
            }
            self.blocks.entry(key).or_default()
        } else {
            &mut self.source
        };
        dest.extend_from_slice(text.as_bytes());
        self.bytes = total;
        self.sequence += 1;
        Ok(Output::report(
            json!({"next_sequence":self.sequence,"received_bytes":total}),
        ))
    }
}

struct Version {
    source: Document,
    policy: Policy,
    report: Report,
    build: Compilation,
}

impl Version {
    fn query(&self, request: Query) -> Result<Output, String> {
        let value = request.evaluate(
            &self.source,
            &self.policy,
            self.build.revision(),
            Some(&self.report),
            |key| {
                Ok(self
                    .build
                    .product(key)
                    .map(|product| (self.report.artifacts[key].clone(), product)))
            },
        )?;
        Ok(Output::report(value))
    }

    fn compose(
        &self,
        directory: &str,
        cast: Cast,
        perform: Option<Perform>,
        calibration_revision: Option<&str>,
    ) -> Result<(Scene, Option<String>), String> {
        let check = |r: &Reference| {
            if r.directory != directory {
                return Err("unknown session source");
            }
            Ok(&self.source)
        };
        cast.compile_fitted(
            perform,
            |_, r| {
                let doc = check(r)?;
                let product = self.build.product(&r.rep).ok_or("unknown representation")?;
                let provenance = Provenance {
                    entity_id: doc.entity_id.clone(),
                    license: doc.license.clone(),
                    revision: self.build.revision().into(),
                    artifact: self.report.artifacts[&r.rep].clone(),
                    parts: doc.parts.clone(),
                    sockets: doc.sockets.clone(),
                    approved_actions: vec![],
                    calibration_revision: calibration_revision.map(str::to_owned),
                };
                Ok((provenance, product.clone()))
            },
            |r| Ok(check(r)?.clone()),
        )
    }

    fn summary(&self) -> Output {
        Output::report(
            json!({"revision":self.build.revision(),"schema_version":self.source.schema_version,
            "capabilities":super::capabilities(),"work":self.build.work(),
            "checks":self.report,"policy":self.policy,"requires_visual_review":self.policy.needs_review()}),
        )
    }
}

struct Draft {
    version: Version,
    changes: Vec<Mutation>,
    /// Private form rasterization traces (nearest-neighbor or opt-in linear coverage) captured during `ShapeTrial`.
    form_traces: Vec<FormTrace>,
    eligibility: Result<(), &'static str>,
}

#[derive(Default)]
pub struct Session {
    upload: Upload,
    active: Option<Version>,
    draft: Option<Draft>,
    calibration: Option<(String, CalibrationProject)>,
    bindings: Option<Bindings>,
    /// Only a freshly opened source may restore host-pinned bindings, before any
    /// save, restore, or accepted edit alters this session's identity lineage.
    can_restore_identity: bool,
}

impl Session {
    fn base(&self, revision: &str) -> Result<&Version, String> {
        self.active
            .as_ref()
            .filter(|v| v.build.revision() == revision)
            .ok_or("stale or missing base revision".into())
    }

    fn pending(&self, revision: &str) -> Result<&Draft, String> {
        self.draft
            .as_ref()
            .filter(|d| d.version.build.revision() == revision)
            .ok_or("stale or missing draft".into())
    }

    fn version(&self, revision: &str) -> Result<&Version, String> {
        self.base(revision)
            .or_else(|_| Ok(&self.pending(revision)?.version))
    }

    fn identity_output(version: &Version, bindings: Option<&Bindings>) -> Result<Output, String> {
        let identity_id = bindings.map(Bindings::id).transpose()?;
        Ok(Output::report(json!({
            "entity_id": version.source.entity_id,
            "revision": version.build.revision(),
            "identity_id": identity_id,
            "bindings": bindings,
        })))
    }

    fn save_calibration(&mut self, project: CalibrationProject) -> Result<String, String> {
        let id = project.revision_id()?;
        self.calibration = Some((id.clone(), project));
        // As in the native project, saving calibration supersedes pending
        // approvals even when the entity bytes (and its revision) stay the same.
        if let Some(draft) = &mut self.draft {
            draft.eligibility = Err("draft superseded by calibration update");
        }
        Ok(id)
    }

    fn stage(
        &mut self,
        policy: Policy,
        (mut trial, build): (Trial, Compilation),
        form_traces: Option<Vec<FormTrace>>,
    ) -> Output {
        let changed = trial.before.revision != trial.after.revision;
        // `Some(_)` marks a generated trial with a compact receipt, even when empty.
        let compact = form_traces.is_some();
        // Keep the approved edit payload for replay, without first encoding a
        // second copy of every generated particle into the session response.
        let changes = compact.then(|| std::mem::take(&mut trial.mutations));
        let mut report = json!({"trial":trial, "requires_visual_review":policy.needs_review(),
            "candidate_schema_version":changed.then_some(trial.candidate.schema_version),
            "candidate_revision":changed.then_some(&trial.after.revision)});
        if let Some(changes) = changes {
            if let Some(summary) = report["trial"].as_object_mut() {
                summary.remove("mutations");
                summary.insert(
                    "generated_ops".into(),
                    json!(changes.iter().map(|m| m.ops.len()).sum::<usize>()),
                );
            }
            trial.mutations = changes;
        }
        if changed {
            self.draft = Some(Draft {
                version: Version {
                    source: trial.candidate,
                    policy,
                    report: trial.after,
                    build,
                },
                changes: trial.mutations,
                form_traces: form_traces.unwrap_or_default(),
                eligibility: trial.eligible.then_some(()).ok_or("unmet checks"),
            });
        }
        Output::report(report)
    }

    fn stage_changes(
        &mut self,
        revision: &str,
        changes: Vec<Mutation>,
        add_goals: Policy,
        form_traces: Option<Vec<FormTrace>>,
    ) -> Result<Output, String> {
        let base = self.base(revision)?;
        let policy = base.policy.extend(&add_goals)?;
        // Only an immutable in-session version owns both the checked report
        // and the exact products it measured. New goals need a fresh baseline.
        let before = if add_goals.rules.is_empty() && !add_goals.needs_review() {
            base.report.clone()
        } else {
            policy.inspect_compilation(&base.source, &base.build)?
        };
        let (mut trial, build) = policy.trial_using(&base.source, &changes, &base.build, before)?;
        if form_traces.is_some() {
            // Generated trials can expand into a much larger source. A later
            // export must fit back through the host's normal upload path.
            drop(changes);
            trial.candidate = trial
                .candidate
                .check_portable_source(&trial.after.revision)?;
        }
        Ok(self.stage(policy, (trial, build), form_traces))
    }

    pub fn execute(&mut self, command: SessionCommand) -> Result<Output, String> {
        use SessionCommand::*;
        match command {
            Append { .. } | Open { .. } if self.active.is_some() => {
                Err("source already opened".into())
            }
            Append {
                sequence,
                block,
                text,
            } => self.upload.append(sequence, block, text),
            Open { revision, policy } => {
                let source =
                    Document::decode_source(&self.upload.source, revision.as_deref(), |id| {
                        self.upload
                            .blocks
                            .get(id)
                            .cloned()
                            .ok_or_else(|| format!("missing source block {id}"))
                    })?;
                let build = Compilation::new(&source)?;
                let report = policy.inspect_compilation(&source, &build)?;
                let version = Version {
                    source,
                    policy,
                    report,
                    build,
                };
                let output = version.summary();
                self.active = Some(version);
                self.bindings = None;
                self.can_restore_identity = true;
                self.upload = Upload::default();
                Ok(output)
            }
            Query { revision, request } => self.version(&revision)?.query(request),
            Trial { .. }
            | ShapeTrial { .. }
            | IdentityTrial { .. }
            | Repair { .. }
            | ProposeCalibration { .. }
            | SaveIdentity { .. }
            | IdentityPartition { .. }
            | IdentityLink { .. }
            | RestoreIdentity { .. }
                if self.draft.is_some() =>
            {
                Err("accept or discard the current draft first".into())
            }
            ShapeTrial {
                base_revision,
                tasks,
                add_goals,
            } => {
                let base = self.base(&base_revision)?;
                let expansion = crate::shape_math::expand(&base.source, &base_revision, &tasks)?;
                let mut staged = self.stage_changes(
                    &base_revision,
                    expansion.changes,
                    add_goals,
                    Some(expansion.form_traces),
                )?;
                staged.result["shape_summary"] = serde_json::Value::Array(expansion.summary);
                Ok(staged)
            }
            Trial {
                base_revision,
                changes,
                add_goals,
            } => self.stage_changes(&base_revision, changes, add_goals, None),
            Repair {
                base_revision,
                budget,
            } => {
                let base = self.base(&base_revision)?;
                let result = base.policy.repair_using(
                    &base.source,
                    budget,
                    base.build.clone(),
                    base.report.clone(),
                )?;
                Ok(self.stage(base.policy.clone(), result, None))
            }
            Discard { candidate_revision } => {
                self.pending(&candidate_revision)?;
                self.draft = None;
                Ok(Output::report(json!({"discarded":candidate_revision})))
            }
            Accept {
                base_revision,
                candidate_revision,
            } => {
                let base = self.base(&base_revision)?;
                let draft = self.pending(&candidate_revision)?;
                let policy = &draft.version.policy;
                draft.eligibility?;
                if policy.needs_review() {
                    return Err("external visual review required".into());
                }
                let mut migration = BindingMigration::new(
                    self.bindings.as_ref(),
                    &draft.changes,
                    &draft.form_traces,
                )?;
                let (replay, build) =
                    policy.revalidate(&base.source, &base.report, &draft.changes, |i, mid| {
                        migration.observe(i, mid)
                    })?;
                if replay.revision != candidate_revision
                    || replay.policy_id != draft.version.report.policy_id
                    || replay.artifacts != draft.version.report.artifacts
                {
                    return Err("candidate failed independent replay".into());
                }
                let next_bindings = migration.finish(
                    &base.source,
                    || Ok(&base.build),
                    &draft.version.source,
                    &build,
                )?;
                let identity_id = next_bindings.as_ref().map(Bindings::id).transpose()?;
                let mut next = self.draft.take().ok_or("missing candidate")?.version;
                next.report = replay;
                next.build = build;
                let mut output = next.summary();
                if let Some(id) = identity_id {
                    output.result["identity_id"] = json!(id);
                }
                self.active = Some(next);
                self.bindings = next_bindings;
                self.can_restore_identity = false;
                Ok(output)
            }
            IdentityDraft(request) => {
                let base = self.base(&request.base_revision)?;
                let draft = self.pending(&request.candidate_revision)?;
                Ok(Output::report(request.inspect(
                    &base.source,
                    &draft.version.policy,
                    &draft.changes,
                    &base.build,
                    (&draft.version.report, draft.eligibility.is_ok()),
                    &draft.form_traces,
                )?))
            }
            SaveIdentity {
                base_revision,
                name,
                table,
            } => {
                let base = self.base(&base_revision)?;
                let mut next = self
                    .bindings
                    .clone()
                    .unwrap_or_else(|| Bindings::new(&base.source, &base.build));
                next.save(name, *table, &base.source, &base.build)?;
                let output = Self::identity_output(base, Some(&next))?;
                self.bindings = Some(next);
                self.can_restore_identity = false;
                Ok(output)
            }
            IdentityPartition {
                base_revision,
                identity_id,
                target,
                groups,
            } => {
                let base = self.base(&base_revision)?;
                let mut next = self
                    .bindings
                    .clone()
                    .ok_or("no accepted identity bindings exist for this revision")?;
                next.partition(&identity_id, &target, &groups, &base.source, &base.build)?;
                let output = Self::identity_output(base, Some(&next))?;
                self.bindings = Some(next);
                self.can_restore_identity = false;
                Ok(output)
            }
            IdentityLink {
                base_revision,
                matching,
                match_id,
            } => {
                let base = self.base(&base_revision)?;
                let bindings = self
                    .bindings
                    .as_ref()
                    .ok_or("no accepted identity bindings exist for this revision")?;
                let next = matching.apply(&base.source, &base.build, bindings, &match_id)?;
                let output = Self::identity_output(base, Some(&next))?;
                self.bindings = Some(next);
                self.can_restore_identity = false;
                Ok(output)
            }
            RestoreIdentity {
                base_revision,
                identity_id,
                bindings,
            } => {
                let base = self.base(&base_revision)?;
                if !self.can_restore_identity {
                    return Err(
                        "identity bindings can only be restored on a freshly opened source".into(),
                    );
                }
                if bindings.id()? != identity_id {
                    return Err("identity_id does not match bindings digest".into());
                }
                bindings.validate(&base.source, &base.build)?;
                let output = Self::identity_output(base, Some(bindings.as_ref()))?;
                self.bindings = Some(*bindings);
                self.can_restore_identity = false;
                Ok(output)
            }
            IdentityBindings { revision } => {
                let base = self.base(&revision)?;
                Self::identity_output(base, self.bindings.as_ref())
            }
            IdentityCatalog { revision, target } => {
                let base = self.base(&revision)?;
                let value = match target.as_ref() {
                    Some(target) => crate::identity::inspect_target(
                        &base.source,
                        &base.build,
                        self.bindings.as_ref(),
                        target,
                    )?,
                    None => crate::identity::catalog(
                        &base.source.entity_id,
                        base.build.revision(),
                        self.bindings.as_ref(),
                    )?,
                };
                Ok(Output::report(value))
            }
            IdentityMatch { revision, matching } => {
                let base = self.base(&revision)?;
                let value = matching.inspect(&base.source, &base.build, self.bindings.as_ref())?;
                Ok(Output::report(value))
            }
            IdentityTrial {
                base_revision,
                identity_id,
                target,
                edit,
                add_goals,
            } => {
                let base = self.base(&base_revision)?;
                let (changes, identity_summary, form_traces) = crate::identity::plan_edit(
                    &base.source,
                    &base.build,
                    self.bindings.as_ref(),
                    &identity_id,
                    &target,
                    &edit,
                )?;
                let mut staged =
                    self.stage_changes(&base_revision, changes, add_goals, Some(form_traces))?;
                staged.result["identity_summary"] = identity_summary;
                Ok(staged)
            }
            Export { revision } => {
                let v = self.version(&revision)?;
                let archive = v.build.archive(&v.source)?;
                let identity_id = self
                    .bindings
                    .as_ref()
                    .filter(|bindings| bindings.revision == revision)
                    .map(Bindings::id)
                    .transpose()?;
                let mut result = json!({"revision":revision,"schema_version":v.source.schema_version,
                "capabilities":super::capabilities(),"policy":v.policy,"checks":v.report,"build":archive.report,
                "requires_visual_review":v.policy.needs_review()});
                if let Some(id) = identity_id {
                    result["identity_id"] = json!(id);
                }
                Ok(Output {
                    result,
                    files: archive.files,
                })
            }
            Scene {
                revision,
                directory,
                cast,
                perform,
                inspection,
                export,
            } => {
                let calibration = self
                    .calibration
                    .as_ref()
                    .filter(|(_, project)| project.entity_revision == revision)
                    .map(|(id, _)| id.as_str());
                let scene =
                    self.version(&revision)?
                        .compose(&directory, *cast, perform, calibration)?;
                Output::scene(scene, &inspection, export)
            }
            SaveCalibration { project } => {
                let active = self.active.as_ref().ok_or("no active source opened")?;
                if project.entity_id != active.source.entity_id
                    || project.entity_revision != active.build.revision()
                {
                    return Err("calibration entity or revision mismatch".into());
                }
                let id = self.save_calibration(project)?;
                Ok(Output::report(json!({"calibration_revision": id})))
            }
            RelinkCalibration { view_id, image } => {
                let (_, existing) = self
                    .calibration
                    .as_ref()
                    .ok_or("no calibration project loaded")?;
                let next = existing.with_relinked_reference(&view_id, image)?;
                let id = self.save_calibration(next)?;
                Ok(Output::report(
                    json!({"calibration_revision": id, "view_id": view_id}),
                ))
            }
            GetCalibration => {
                let value = match &self.calibration {
                    Some((id, project)) => {
                        json!({"calibration_revision": id, "project": project})
                    }
                    None => json!({"calibration_revision": null, "project": null}),
                };
                Ok(Output::report(value))
            }
            ProposeCalibration {
                spec,
                base_deviation,
                candidate_deviation,
            } => {
                let base = self.base(&spec.base_revision)?;
                let (_, project) = self
                    .calibration
                    .as_ref()
                    .ok_or("no calibration project loaded")?;
                spec.validate_project(
                    project,
                    base_deviation.as_deref(),
                    candidate_deviation.as_deref(),
                )?;
                let (trial, build, audit) = base.policy.propose_calibration_using(
                    &base.source,
                    &spec,
                    &base.build,
                    base.report.clone(),
                    base_deviation.as_deref(),
                    candidate_deviation.as_deref(),
                )?;
                let needs_handoff = base.policy.needs_review();
                let audit = serde_json::to_value(&audit).map_err(|e| e.to_string())?;
                let mut staged = self.stage(base.policy.clone(), (trial, build), None);
                staged.result["calibration_audit"] = audit;
                staged.result["handoff_required"] = json!(needs_handoff);
                if needs_handoff {
                    staged.result["handoff_reason"] =
                        json!("visual_review_requires_native_project_accept");
                }
                Ok(staged)
            }
        }
    }
}
