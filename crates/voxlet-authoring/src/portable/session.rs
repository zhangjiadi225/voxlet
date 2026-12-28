//! One host-owned editing context. A session is neither a persistent project
//! nor an approval mechanism. An edit can only replace its named base.
use super::{Cast, Document, Inspection, Mutation, Output, Perform, Policy, Query, Trial};
use crate::{
    calibration::{CalibrationProject, ReferenceImageRef},
    guard::Report,
    scene::{Provenance, Reference, Scene},
};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use voxlet_compiler::entity::Compilation;
use voxlet_format::VoxletLimits;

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
    eligibility: Result<(), &'static str>,
}

#[derive(Default)]
pub struct Session {
    upload: Upload,
    active: Option<Version>,
    draft: Option<Draft>,
    calibration: Option<(String, CalibrationProject)>,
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

    fn stage(&mut self, policy: Policy, (trial, build): (Trial, Compilation)) -> Output {
        let changed = trial.before.revision != trial.after.revision;
        let output = Output::report(
            json!({"trial":trial, "requires_visual_review":policy.needs_review(),
            "candidate_schema_version":changed.then_some(trial.candidate.schema_version),
            "candidate_revision":changed.then_some(&trial.after.revision)}),
        );
        if changed {
            self.draft = Some(Draft {
                version: Version {
                    source: trial.candidate,
                    policy,
                    report: trial.after,
                    build,
                },
                changes: trial.mutations,
                eligibility: trial.eligible.then_some(()).ok_or("unmet checks"),
            });
        }
        output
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
                self.upload = Upload::default();
                Ok(output)
            }
            Query { revision, request } => self.version(&revision)?.query(request),
            Trial { .. } | Repair { .. } | ProposeCalibration { .. } if self.draft.is_some() => {
                Err("accept or discard the current draft first".into())
            }
            Trial {
                base_revision,
                changes,
                add_goals,
            } => {
                let base = self.base(&base_revision)?;
                let policy = base.policy.extend(&add_goals)?;
                // Only an immutable in-session version owns both the checked report
                // and the exact products it measured. New goals need a fresh baseline.
                let before = if add_goals.rules.is_empty() && !add_goals.needs_review() {
                    base.report.clone()
                } else {
                    policy.inspect_compilation(&base.source, &base.build)?
                };
                let result = policy.trial_using(&base.source, &changes, &base.build, before)?;
                Ok(self.stage(policy, result))
            }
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
                Ok(self.stage(base.policy.clone(), result))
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
                let (replay, build) =
                    policy.revalidate(&base.source, &base.report, &draft.changes)?;
                if replay.revision != candidate_revision
                    || replay.policy_id != draft.version.report.policy_id
                    || replay.artifacts != draft.version.report.artifacts
                {
                    return Err("candidate failed independent replay".into());
                }
                let mut next = self.draft.take().ok_or("missing candidate")?.version;
                next.report = replay;
                next.build = build;
                let output = next.summary();
                self.active = Some(next);
                Ok(output)
            }
            Export { revision } => {
                let v = self.version(&revision)?;
                let archive = v.build.archive(&v.source)?;
                Ok(Output {
                    result: json!({"revision":revision,"schema_version":v.source.schema_version,
                    "capabilities":super::capabilities(),"policy":v.policy,"checks":v.report,"build":archive.report,
                    "requires_visual_review":v.policy.needs_review()}),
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
                let mut staged = self.stage(base.policy.clone(), (trial, build));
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
