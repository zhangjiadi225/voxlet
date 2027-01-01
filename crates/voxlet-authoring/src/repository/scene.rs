//! A scene is an independent playback and observation directory. Revision
//! references are resolved while composing, never while opening a saved take.
use super::{files, load_product, Index, Snapshot};
use crate::scene::{Archive, Cast, Perform, Provenance, Scene};
use std::{fs, path::Path};
use voxlet_compiler::{
    entity::EntityBuildReport,
    media::storage::{self, ScratchDir},
};

mod preview;
mod world;
pub use preview::{ScenePreview, SceneView};
pub use world::{
    IdentityScope, LiveWorld, MountedWorld, PreparedEdit, PreviewEdit, WorldEdit, WorldIdentity,
    WorldPaint,
};

impl Index {
    /// Only committed history is reusable. A draft needs explicit acceptance.
    pub fn at_revision(&self, root: &Path, revision: &str) -> Result<Snapshot, String> {
        for id in self.repository.history.iter().rev() {
            let snapshot: Snapshot = files::record(root, id)?;
            if snapshot.report.revision == revision {
                snapshot.verify(root)?;
                return Ok(snapshot);
            }
        }
        Err(format!("no published revision {revision}"))
    }
}

impl Cast {
    pub fn resolve(self, library: &Path) -> Result<Scene, String> {
        self.compose(library, None).map(|(scene, _)| scene)
    }

    /// Resolve the pinned cast, apply the optional opening action and return
    /// the scene with the selected actor ID, if any.
    pub fn compose(
        self,
        library: &Path,
        perform: Option<Perform>,
    ) -> Result<(Scene, Option<String>), String> {
        self.resolve_with_draft(library, None, perform)
    }

    fn resolve_with_draft(
        self,
        library: &Path,
        mut draft: Option<(&str, Snapshot)>,
        perform: Option<Perform>,
    ) -> Result<(Scene, Option<String>), String> {
        self.compile_fitted(
            perform,
            |alias, reference| {
                let root = files::path(library, &reference.directory)?;
                let (build, approved_actions, calibration_revision) =
                    if draft.as_ref().is_some_and(|(target, _)| *target == alias) {
                        let (_, pending) = draft.take().ok_or("missing preview draft")?;
                        (pending.build, vec![], pending.calibration_revision)
                    } else {
                        let raw: serde_json::Value = files::read(&files::index_path(&root)?)?;
                        if raw.get("repository").is_some() {
                            let index: Index =
                                serde_json::from_value(raw).map_err(|e| e.to_string())?;
                            let snapshot = if let Some(id) = &reference.revision {
                                index.at_revision(&root, id)?
                            } else {
                                let current = index.current(&root)?;
                                current.verify(&root)?;
                                current
                            };
                            let actions = snapshot
                                .approved_actions()
                                .remove(&reference.rep)
                                .unwrap_or_default();
                            (snapshot.build, actions, snapshot.calibration_revision)
                        } else {
                            (
                                serde_json::from_value::<EntityBuildReport>(raw)
                                    .map_err(|e| e.to_string())?,
                                vec![],
                                None,
                            )
                        }
                    };
                let rep = build.representations.get(&reference.rep).ok_or_else(|| {
                    format!("missing {} in {}", reference.rep, reference.directory)
                })?;
                let a = rep.asset.as_ref().ok_or("missing asset identity")?;
                let product = load_product(&root, rep)?;
                if rep.key != reference.rep
                    || product
                        .bundle
                        .actors
                        .first()
                        .is_none_or(|p| p.id != a.actor_id || p.rig_id != a.rig_id)
                {
                    return Err("mismatched representation or preview actor".into());
                }
                Ok((
                    Provenance {
                        entity_id: build.entity_id,
                        license: build.license,
                        revision: a.revision.clone(),
                        artifact: a.artifact.clone(),
                        parts: a.parts.clone(),
                        sockets: a.sockets.clone(),
                        approved_actions,
                        calibration_revision,
                    },
                    product,
                ))
            },
            |reference| {
                let root = files::path(library, &reference.directory)?;
                let revision = reference
                    .revision
                    .as_ref()
                    .ok_or("missing pinned revision")?;
                voxlet_compiler::entity::Document::read_source(&root, revision)
            },
        )
    }
}

impl Scene {
    pub fn save(self, root: &Path) -> Result<String, String> {
        Self::save_archive(root, self.encode()?)
    }

    fn save_archive(root: &Path, archive: Archive) -> Result<String, String> {
        let scratch = ScratchDir::new(root.parent().ok_or("missing output parent")?)
            .map_err(|e| e.to_string())?;
        let out = scratch.path();
        fs::write(out.join("scene.vxc"), archive.bytes).map_err(|e| e.to_string())?;
        fs::write(out.join("locations.json"), archive.maps).map_err(|e| e.to_string())?;
        storage::write_json(&out.join("cast.json"), &archive.manifest)
            .map_err(|e| e.to_string())?;
        let decoded = Self::read_archive(out)?.decode()?;
        decoded.inspect(&Default::default())?;
        scratch.publish(root).map_err(|e| e.to_string())?;
        Ok(archive.manifest.id)
    }

    pub fn open(root: &Path) -> Result<Self, String> {
        Ok(Self::open_identified(root)?.0)
    }

    fn read_archive(root: &Path) -> Result<Archive, String> {
        let read = |p: &str| fs::read(files::path(root, p)?).map_err(|e| e.to_string());
        Ok(Archive {
            manifest: files::read(&files::path(root, "cast.json")?)?,
            bytes: read("scene.vxc")?,
            maps: read("locations.json")?,
        })
    }
}
