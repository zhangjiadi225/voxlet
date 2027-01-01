//! A portable entity directory. The only mutable publication point is
//! entity-build.json. All paths inside records are relative to the directory.
pub use crate::calibration;
pub mod catalog;
mod evidence;
mod files;
mod identity;
pub use calibration::{
    AnchorRole, CalibrationAnchor, CalibrationEvidenceStatus, CalibrationProject, CalibrationRole,
    CalibrationView, FrozenCamera, FrozenRenderSettings, LockedTransform, ReferenceImageRef,
    CALIBRATION_SCHEMA_VERSION,
};
pub use evidence::{Allocation, Capture, ImageProof, Review};
mod scene;
pub use scene::{
    IdentityScope, LiveWorld, MountedWorld, PreparedEdit, PreviewEdit, ScenePreview, SceneView,
    WorldEdit, WorldIdentity, WorldPaint,
};
mod transaction;
mod trial;
pub use trial::TrialSummary;

use crate::guard::{Mutation, Policy, Report};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};
use voxlet_compiler::entity::{Compilation, Document, EntityBuildReport};
use voxlet_compiler::media::storage;

#[derive(Debug, Serialize, Deserialize)]
pub struct Index {
    #[serde(flatten)]
    pub build: EntityBuildReport,
    pub repository: Ledger,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Ledger {
    pub policy: Policy,
    /// Append-only list of immutable snapshot references. Restoration adds a new entry.
    pub history: Vec<String>,
    pub operations: BTreeMap<String, Entry>,
    /// Append-only calibration project revision IDs (never stored inside runtime packs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calibration_history: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub build: EntityBuildReport,
    pub report: Report,
    #[serde(default)]
    pub review: Option<Review>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goals: Option<Policy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_revision: Option<String>,
    #[serde(default)]
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub request_id: String,
    pub base_revision: String,
    pub generation: usize,
    pub candidate: String,
    pub candidate_revision: String,
    pub state: State,
    pub eligible: bool,
    pub trial: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Draft,
    Accepted,
    Discarded,
    Restored,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    ShapeTrial {
        tasks: Vec<crate::shape_math::Task>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add_goals: Option<Policy>,
    },
    Trial {
        changes: Vec<Mutation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add_goals: Option<Policy>,
    },
    /// Stage a guarded named identity edit pinned to accepted bindings.
    IdentityTrial {
        base_generation: usize,
        identity_id: String,
        target: crate::identity::NamedTarget,
        edit: crate::identity::NamedEdit,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add_goals: Option<Policy>,
    },
    Repair {
        budget: u16,
    },
    Accept {
        candidate_revision: String,
        #[serde(default)]
        review: Option<Review>,
    },
    Approve {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        add_goals: Option<Policy>,
        #[serde(default)]
        review: Option<Review>,
    },
    Discard,
    Restore {
        revision: String,
    },
    /// Restore a specific 1-based history generation matching the expected revision.
    RestoreHistory {
        base_generation: usize,
        generation: usize,
        revision: String,
    },
    /// Save a confirmed named identity binding table on the active generation.
    SaveIdentity {
        base_generation: usize,
        name: String,
        table: Box<crate::identity::Table>,
    },
    /// Partition one confirmed named identity group into explicit disjoint subgroups.
    IdentityPartition {
        base_generation: usize,
        identity_id: String,
        target: crate::identity::NamedTarget,
        groups: Vec<crate::identity::Group>,
    },
    /// Link confirmed cross-action identity bindings matched from one accepted seed.
    IdentityLink {
        base_generation: usize,
        matching: crate::identity::ActionMatch,
        match_id: String,
    },
    /// Save an independent calibration revision without rebuilding playback bundles.
    SaveCalibration {
        project: CalibrationProject,
    },
    /// Relink a single view's reference image. Playback artifacts stay untouched.
    RelinkCalibration {
        view_id: String,
        image: ReferenceImageRef,
    },
    /// Submit a guarded calibration proposal (never auto-accepts; requires human review).
    ProposeCalibration {
        spec: crate::guard::CalibrationProposalSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_deviation: Option<Box<crate::scene::measure::DeviationReport>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidate_deviation: Option<Box<crate::scene::measure::DeviationReport>>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Command {
    pub operation_id: String,
    pub base_revision: String,
    #[serde(flatten)]
    pub request: Request,
}

impl Index {
    pub fn open(root: &Path) -> Result<Self, String> {
        files::read(&files::index_path(root)?)
    }

    pub fn current(&self, root: &Path) -> Result<Snapshot, String> {
        let id = self
            .repository
            .history
            .last()
            .ok_or("missing active revision")?;
        let active: Snapshot = files::record(root, id)?;
        if crate::digest(&active.build)? != crate::digest(&self.build)?
            || active.report.policy_id != self.policy_for(&active)?.id()?
        {
            return Err("index or policy differs from the active snapshot".into());
        }
        Ok(active)
    }

    pub fn policy_for(&self, snapshot: &Snapshot) -> Result<Policy, String> {
        if let Some(goals) = &snapshot.goals {
            goals.preserves(&self.repository.policy)?;
            Ok(goals.clone())
        } else {
            Ok(self.repository.policy.clone())
        }
    }

    pub fn draft(&self, root: &Path, id: &str) -> Result<Snapshot, String> {
        let entry = self
            .repository
            .operations
            .get(id)
            .ok_or("missing operation")?;
        if entry.state != State::Draft {
            return Err("operation has no active draft".into());
        }
        files::record(root, &entry.candidate)
    }

    pub fn calibration(&self, root: &Path, id: &str) -> Result<CalibrationProject, String> {
        files::read_calibration(root, id)
    }

    pub fn active_calibration(
        &self,
        root: &Path,
    ) -> Result<Option<(String, CalibrationProject)>, String> {
        let Some(id) = self.current(root)?.calibration_revision else {
            return Ok(None);
        };
        Ok(Some((id.clone(), files::read_calibration(root, &id)?)))
    }

    /// Import a source-only directory or an ordinary export into a new
    /// history. The source identity is pinned before any output is written.
    pub fn adopt(
        source: &Path,
        revision: &str,
        dest: &Path,
        policy: Policy,
    ) -> Result<Self, String> {
        let file = files::index_path(source)?;
        let doc: Document = if file.try_exists().map_err(|e| e.to_string())? {
            let raw: serde_json::Value = files::read(&file)?;
            if raw.get("repository").is_some() {
                return Err("already a versioned project".into());
            }
            let build: EntityBuildReport =
                serde_json::from_value(raw).map_err(|e| e.to_string())?;
            if build.representations.is_empty()
                || !build
                    .representations
                    .values()
                    .all(|r| r.asset.as_ref().is_some_and(|a| a.revision == revision))
            {
                return Err("stale export revision".into());
            }
            let doc = Document::read_source(source, revision)?;
            if doc.schema_version != build.schema_version || doc.entity_id != build.entity_id {
                return Err("export and source identities disagree".into());
            }
            doc
        } else {
            files::read(&files::path(source, "entity.json")?)?
        };
        doc.validate()?;
        if doc.revision()? != revision {
            return Err("stale adoption source".into());
        }
        if dest.try_exists().map_err(|e| e.to_string())? {
            return Err("adoption requires a new project directory".into());
        }
        let scratch = storage::ScratchDir::new(dest.parent().ok_or("missing parent")?)
            .map_err(|e| e.to_string())?;
        let index = Self::create(scratch.path(), &doc, policy)?;
        scratch.publish(dest).map_err(|e| e.to_string())?;
        Ok(index)
    }

    pub fn create(root: &Path, doc: &Document, policy: Policy) -> Result<Self, String> {
        let _lock = files::lock(root)?;
        if files::index_path(root)?.exists() {
            return Err("entity directory already exists".into());
        }
        let compiled = Compilation::new(doc)?;
        let report = policy.inspect_compilation(doc, &compiled)?;
        let build = compiled.materialize(doc, root)?;
        let snapshot = Snapshot {
            build,
            report,
            review: None,
            goals: None,
            calibration_revision: None,
            approved: false,
        };
        snapshot.verify(root)?;
        let id = files::store(root, &snapshot)?;
        let index = Self {
            build: snapshot.build,
            repository: Ledger {
                policy,
                history: vec![id],
                operations: BTreeMap::new(),
                calibration_history: Vec::new(),
            },
        };
        index.publish(root)?;
        Ok(index)
    }

    fn publish(&self, root: &Path) -> Result<(), String> {
        storage::write_json(&files::index_path(root)?, self).map_err(|e| e.to_string())
    }
}

impl Snapshot {
    pub fn approved_actions(&self) -> BTreeMap<String, Vec<String>> {
        if !self.approved || !self.report.passed() {
            return BTreeMap::new();
        }
        self.report
            .coverage
            .iter()
            .map(|(rep, actions)| (rep.clone(), actions.keys().cloned().collect()))
            .collect()
    }

    pub fn source(&self, root: &Path) -> Result<Document, String> {
        let doc = Document::read_source(root, &self.report.revision)?;
        if doc.entity_id != self.build.entity_id || doc.schema_version != self.build.schema_version
        {
            return Err("source revision mismatch".into());
        }
        Ok(doc)
    }

    pub fn verify(&self, root: &Path) -> Result<(), String> {
        self.verify_except(root, &[])
    }

    fn reopen_for_edit(&self, root: &Path, doc: &Document) -> Result<Compilation, String> {
        let base = Compilation::reopen(doc, root, &self.build)?;
        // Reopen already checked the bytes and clip inventory of every imported
        // representation. A rebuild (e.g. compiler upgrade) did not read its old files.
        self.verify_except(root, &base.work().reused_representations)?;
        Ok(base)
    }

    fn verify_except(&self, root: &Path, checked_files: &[String]) -> Result<(), String> {
        if self
            .build
            .representations
            .keys()
            .ne(self.report.artifacts.keys())
        {
            return Err("incomplete representation set".into());
        }
        for (key, rep) in &self.build.representations {
            let asset = rep.asset.as_ref().ok_or("missing artifact identity")?;
            if rep.key != *key
                || asset.revision != self.report.revision
                || self.report.artifacts[key] != asset.artifact
            {
                return Err(format!("{key}: snapshot does not match the evidence"));
            }
            // Compilation visits representation keys in source map order.
            if checked_files.binary_search(key).is_err() {
                rep.verify(root).map_err(|e| e.to_string())?;
            }
        }
        if let Some(review) = &self.review {
            if review.calibration_revision != self.calibration_revision {
                return Err("stored review no longer matches calibration".into());
            }
            review.verify(root, self)?;
        }
        Ok(())
    }
}

/// Load only checked, archived products. Kept independent of the editing source
/// so a playback-only collection can still be composed.
pub fn load_product(
    root: &Path,
    rep: &voxlet_compiler::entity::CompiledRepresentation,
) -> Result<voxlet_compiler::entity::Product, String> {
    use voxlet_compiler::entity::Encoded;
    Encoded::read(root, rep)?.decode()
}
