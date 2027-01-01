//! Only a checked source transition can carry bindings to a new revision.
//! Keep the report next to the host's table. Neither is a playback artifact.
mod addresses;
mod bindings;
mod drawing;
mod lineage;
mod origin;

use super::{Links, Table};
use crate::guard::{Mutation, Policy, Report as Checks, Trial};
use crate::playback::Particle;
use crate::shape_math::form::FormTrace;
use addresses::Snapshot;
pub(crate) use bindings::BindingMigration;
pub(super) use drawing::same_beat;
use lineage::History;
pub use lineage::{AddressStatus, Collapse, Derivation, Inheritance, PatchReport, Tracked};
use origin::Origin;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::{
    entity::{Compilation, Document},
    pipelines::mesh::TopologyDiff,
};

/// Shared signed-zero-normalized particle address key across patches.
pub(super) fn particle_address(p: &Particle) -> impl Ord + '_ {
    (addresses::patch(p), addresses::Key::of(p))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub scope: Scope,
    pub transition: Transition,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    Bindings {
        table: Table,
    },
    /// A 3D-only source needs no dummy drawing or binding table.
    Surface {
        entity_id: String,
        revision: String,
        surface: String,
        part: String,
        patch: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        track: Vec<Particle>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Transition {
    Edits {
        changes: Vec<Mutation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidate_revision: Option<String>,
    },
    /// Compare two independently imported sources. This does not stage a replacement.
    Reimport { candidate: Box<Document> },
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub entity_id: String,
    pub base_revision: String,
    pub candidate_revision: String,
    /// Distinguish different edit histories with the same pair of source revisions.
    pub transition_id: String,
    pub surface: String,
    pub part: String,
    pub patches: BTreeMap<String, PatchReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trial: Option<Decision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topology: Option<TopologyDiff>,
    pub issues: Vec<Issue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_table: Option<Table>,
}

#[derive(Debug, Serialize)]
pub struct Decision {
    pub configured: bool,
    pub eligible: bool,
    pub requires_visual_review: bool,
    pub stop: String,
}

#[derive(Debug, Serialize)]
pub struct Issue {
    pub reason: &'static str,
    pub patch: Option<String>,
    pub group: Option<String>,
    pub particle: Option<crate::playback::Particle>,
}

impl Issue {
    fn scope(reason: &'static str) -> Self {
        Self {
            reason,
            patch: None,
            group: None,
            particle: None,
        }
    }
}

struct Target<'a> {
    surface: &'a str,
    part: &'a str,
    patches: BTreeSet<&'a str>,
    table: Option<&'a Table>,
    track: &'a [Particle],
}

struct Replay<'a> {
    compiled: Option<&'a Compilation>,
    expected: Option<&'a str>,
    recorded: Option<(&'a Checks, bool)>,
    form_traces: &'a [FormTrace],
}

impl Scope {
    fn resolve(&self, doc: &Document) -> Result<Target<'_>, String> {
        let (entity, revision, target) = match self {
            Self::Surface {
                entity_id,
                revision,
                surface,
                part,
                patch,
                track,
            } => {
                if track.iter().any(|p| addresses::patch(p) != patch) {
                    return Err("tracked particles must belong to the selected patch".into());
                }
                (
                    entity_id,
                    revision,
                    Target {
                        surface,
                        part,
                        patches: BTreeSet::from([patch.as_str()]),
                        table: None,
                        track,
                    },
                )
            }
            Self::Bindings { table } => {
                (&table.entity_id, &table.revision, Target::bindings(table)?)
            }
        };
        if entity != &doc.entity_id || *revision != doc.revision()? {
            return Err("migration scope belongs to a different entity or revision".into());
        }
        Ok(target)
    }

    /// Integration boundary for ordinary and solver-generated trials. Replaying
    /// the exact operations also checks the candidate, without solving geometry.
    pub fn for_trial(
        &self,
        doc: &Document,
        policy: &Policy,
        trial: &Trial,
    ) -> Result<Report, String> {
        if doc.revision()? != trial.before.revision || policy.id()? != trial.before.policy_id {
            return Err("migration trial has a different base or policy".into());
        }
        self.edits(
            doc,
            policy,
            &trial.mutations,
            Replay {
                compiled: None,
                expected: Some(&trial.after.revision),
                recorded: Some((&trial.after, trial.eligible)),
                form_traces: &[],
            },
        )
    }

    fn edits(
        &self,
        doc: &Document,
        policy: &Policy,
        changes: &[Mutation],
        replay: Replay<'_>,
    ) -> Result<Report, String> {
        validate_traces(changes.len(), replay.form_traces)?;
        let target = self.resolve(doc)?;
        let fresh;
        let base = match replay.compiled {
            Some(base) => base,
            None => {
                fresh = Compilation::new(doc)?;
                &fresh
            }
        };
        let before = policy.inspect_compilation(doc, base)?;
        let mut history = History::new(&target, changes);
        let (trial, build) =
            policy.trial_observing(doc, changes, base, before, |i, mid| history.observe(i, mid))?;
        if replay.expected.is_some_and(|v| v != build.revision()) {
            return Err("migration candidate revision mismatch".into());
        }
        if replay.recorded.is_some_and(|(stored, _)| {
            stored.revision != trial.after.revision
                || stored.artifacts != trial.after.artifacts
                || stored.policy_id != trial.after.policy_id
        }) {
            return Err("migration replay differs from the recorded candidate".into());
        }
        let mut report = target.compare(
            Snapshot::new(doc, base, &target)?,
            Snapshot::new(&trial.candidate, &build, &target)?,
            history,
            Origin::Edits(changes),
            replay.form_traces,
        )?;
        let rejected = replay.recorded.is_some_and(|(_, eligible)| !eligible);
        let eligible = trial.eligible && !rejected;
        if !eligible {
            report.next_table = None;
        }
        report.trial = Some(Decision {
            configured: trial.configured,
            eligible,
            stop: if rejected && trial.eligible {
                "draft_ineligible".into()
            } else {
                trial.stop
            },
            requires_visual_review: policy.needs_review(),
        });
        Ok(report)
    }
}

/// The host supplies the pinned revisions, never the solver's edit payload.
/// The session or repository looks up the real pending changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftRequest {
    pub base_revision: String,
    pub candidate_revision: String,
    pub scope: Scope,
}

impl DraftRequest {
    pub(crate) fn inspect(
        &self,
        doc: &Document,
        policy: &Policy,
        changes: &[Mutation],
        base: &Compilation,
        recorded: (&Checks, bool),
        form_traces: &[FormTrace],
    ) -> Result<serde_json::Value, String> {
        if base.revision() != self.base_revision || recorded.0.revision != self.candidate_revision {
            return Err("stale identity draft".into());
        }
        let report = self.scope.edits(
            doc,
            policy,
            changes,
            Replay {
                compiled: Some(base),
                expected: Some(&self.candidate_revision),
                recorded: Some(recorded),
                form_traces,
            },
        )?;
        Ok(
            serde_json::json!({"entity_id":doc.entity_id,"revision":self.base_revision,"evidence":{"identity_migration":report}}),
        )
    }
}

impl Request {
    pub fn run(&self, doc: &Document, policy: &Policy) -> Result<Report, String> {
        match &self.transition {
            Transition::Edits {
                changes,
                candidate_revision,
            } => self.scope.edits(
                doc,
                policy,
                changes,
                Replay {
                    compiled: None,
                    expected: candidate_revision.as_deref(),
                    recorded: None,
                    form_traces: &[],
                },
            ),
            Transition::Reimport { candidate } => {
                let target = self.scope.resolve(doc)?;
                if doc.entity_id != candidate.entity_id {
                    return Err("reimport belongs to another entity".into());
                }
                let base = Compilation::new(doc)?;
                let build = Compilation::new(candidate)?;
                let origin = Origin::compare_import(doc, candidate, target.part)?;
                target.compare(
                    Snapshot::new(doc, &base, &target)?,
                    Snapshot::new(candidate, &build, &target)?,
                    History::new(&target, &[]),
                    origin,
                    &[],
                )
            }
        }
    }
}

fn validate_traces(changes_len: usize, form_traces: &[FormTrace]) -> Result<(), String> {
    let mut prev: Option<usize> = None;
    for trace in form_traces {
        let ordinal = trace.mutation();
        if ordinal >= changes_len {
            return Err("form trace mutation index out of range".into());
        }
        if prev.is_some_and(|p| ordinal <= p) {
            return Err("form traces must be in strictly increasing mutation order".into());
        }
        prev = Some(ordinal);
    }
    Ok(())
}

fn edits_transition_id(
    before: &str,
    after: &str,
    ops: &[Mutation],
    form_traces: &[FormTrace],
) -> Result<String, String> {
    if form_traces.is_empty() {
        crate::digest(&("edits", before, after, ops))
    } else {
        crate::digest(&("edits", before, after, ops, form_traces))
    }
}

impl<'a> Target<'a> {
    fn bindings(table: &'a Table) -> Result<Self, String> {
        let patches = match &table.links {
            Links::Grid { patch } => BTreeSet::from([patch.as_str()]),
            Links::Groups { groups } => {
                Links::validate_groups(groups)?;
                groups
                    .iter()
                    .flat_map(|g| g.particles.iter().map(addresses::patch))
                    .collect()
            }
        };
        Ok(Self {
            surface: &table.surface,
            part: &table.part,
            patches,
            table: Some(table),
            track: &[],
        })
    }

    fn compare(
        &self,
        before: Snapshot<'_>,
        after: Snapshot<'_>,
        history: History<'_>,
        origin: Origin<'_>,
        form_traces: &[FormTrace],
    ) -> Result<Report, String> {
        self.compare_with_transition(before, after, history, origin, form_traces, None)
    }

    fn compare_with_transition(
        &self,
        before: Snapshot<'_>,
        after: Snapshot<'_>,
        mut history: History<'_>,
        origin: Origin<'_>,
        form_traces: &[FormTrace],
        transition_id: Option<&str>,
    ) -> Result<Report, String> {
        let mut issues = Vec::new();
        if let Origin::Import {
            compatible: false, ..
        } = &origin
        {
            issues.push(Issue::scope("import_origin_changed"));
        }
        let mut next = self.table.cloned();
        if let Some(t) = next.as_mut() {
            drawing::check(t, before.doc, after.doc, &origin, &mut issues, form_traces)?;
        }
        let mut patches = BTreeMap::new();
        for &patch in &self.patches {
            let old = before
                .index
                .get(patch)
                .ok_or_else(|| format!("unknown source patch {patch}"))?;
            let new = after.index.get(patch);
            let report =
                history.compare_patch(patch, old, new, &origin, next.as_mut(), &mut issues)?;
            patches.insert(patch.to_owned(), report);
        }
        if !issues.is_empty() {
            next = None;
        }
        if let Some(t) = &mut next {
            t.revision = after.revision.into();
            if let Links::Groups { groups } = &t.links {
                Links::validate_groups(groups)?;
            }
        }
        let transition_id = match (transition_id, &origin) {
            (Some(id), _) => id.to_owned(),
            (None, Origin::Edits(ops)) => {
                edits_transition_id(before.revision, after.revision, ops, form_traces)?
            }
            (None, Origin::Import { .. }) => {
                crate::digest(&("reimport", before.revision, after.revision))?
            }
        };
        Ok(Report {
            entity_id: before.doc.entity_id.clone(),
            base_revision: before.revision.into(),
            candidate_revision: after.revision.into(),
            transition_id,
            surface: self.surface.into(),
            part: self.part.into(),
            patches,
            trial: None,
            topology: origin.topology(),
            issues,
            next_table: next,
        })
    }
}
