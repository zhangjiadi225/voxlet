//! A portable entity directory. The only mutable publication point is
//! entity-build.json. All paths inside records are relative to the directory.
pub mod catalog;
mod files;
mod scene;
mod transaction;

use crate::guard::{Mutation, Policy, Report};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};
use voxlet_compiler::entity::{Document, EntityBuildReport};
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub build: EntityBuildReport,
    pub report: Report,
    #[serde(default)]
    pub review: Option<Review>,
}

/// The caller attests to looking at these particular renderings. File integrity
/// can be verified locally. The aesthetic assessment belongs to the reviewer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub reviewer: String,
    pub images: BTreeMap<String, Vec<ImageProof>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageProof {
    pub artifact: String,
    pub path: String,
    pub image_id: String,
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
    Trial {
        changes: Vec<Mutation>,
    },
    Repair {
        budget: u16,
    },
    Accept {
        candidate_revision: String,
        #[serde(default)]
        review: Option<Review>,
    },
    Discard,
    Restore {
        revision: String,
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
        if files::digest(&active.build)? != files::digest(&self.build)?
            || active.report.policy_id != self.repository.policy.id()?
        {
            return Err("index or policy differs from the active snapshot".into());
        }
        Ok(active)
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

    pub fn trial_result(&self, root: &Path, id: &str) -> Result<serde_json::Value, String> {
        let hash = self
            .repository
            .operations
            .get(id)
            .and_then(|e| e.trial.as_ref())
            .ok_or("missing trial")?;
        files::record(root, hash)
    }

    pub fn create(root: &Path, doc: &Document, policy: Policy) -> Result<Self, String> {
        let _lock = files::lock(root)?;
        if files::index_path(root)?.exists() {
            return Err("entity directory already exists".into());
        }
        let report = policy.inspect(doc)?;
        let build = doc.materialize(root, None, None)?;
        let snapshot = Snapshot {
            build,
            report,
            review: None,
        };
        snapshot.verify(root)?;
        let id = files::store(root, &snapshot)?;
        let index = Self {
            build: snapshot.build,
            repository: Ledger {
                policy,
                history: vec![id],
                operations: BTreeMap::new(),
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
    pub fn source(&self, root: &Path) -> Result<Document, String> {
        let path = files::path(root, &format!("sources/{}.json", self.report.revision))?;
        let doc: Document = files::read(&path)?;
        if doc.revision()? != self.report.revision || doc.entity_id != self.build.entity_id {
            return Err("source revision mismatch".into());
        }
        Ok(doc)
    }

    pub fn verify(&self, root: &Path) -> Result<(), String> {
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
            rep.verify(root).map_err(|e| e.to_string())?;
        }
        if let Some(review) = &self.review {
            review.verify(root, &self.report)?;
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
    let a = rep.asset.as_ref().ok_or("missing v2 metadata")?;
    let read = |p: &str| std::fs::read(files::path(root, p)?).map_err(|e| e.to_string());
    Encoded {
        preview: read(&rep.vxc_path)?,
        locations: read(&a.locations_path)?,
        pack: read(&a.pack_path)?,
        report: rep.clone(),
    }
    .decode()
}
