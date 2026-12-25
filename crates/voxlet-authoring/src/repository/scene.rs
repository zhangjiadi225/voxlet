//! A scene is an independent playback and observation directory. Revision
//! references are resolved while composing, never while opening a saved take.
use super::{files, load_product, Index, Snapshot};
use crate::scene::{Cast, Provenance, Scene, Stage};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
use voxlet_compiler::{
    entity::EntityBuildReport,
    media::storage::{self, ScratchDir},
};
use voxlet_format::{fnv1a_64, VoxletLimits, VoxletWorldBundle};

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
        self.compile(|reference| {
            let root = files::path(library, &reference.directory)?;
            let raw: serde_json::Value = files::read(&files::index_path(&root)?)?;
            let build: EntityBuildReport = if raw.get("repository").is_some() {
                let index: Index = serde_json::from_value(raw).map_err(|e| e.to_string())?;
                if let Some(id) = &reference.revision {
                    index.at_revision(&root, id)?.build
                } else {
                    let current = index.current(&root)?;
                    current.verify(&root)?;
                    current.build
                }
            } else {
                serde_json::from_value(raw).map_err(|e| e.to_string())?
            };
            let rep = build
                .representations
                .get(&reference.rep)
                .ok_or_else(|| format!("missing {} in {}", reference.rep, reference.directory))?;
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
                },
                product,
            ))
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    stage: Stage,
    id: String,
}

fn digest(stage: &Stage, world: &[u8], maps: &[u8]) -> Result<String, String> {
    files::digest(&(stage, fnv1a_64(world), fnv1a_64(maps)))
}

impl Scene {
    pub fn save(self, root: &Path) -> Result<String, String> {
        let bytes = self.world.encode_vxc().map_err(|e| e.to_string())?;
        let maps = serde_json::to_vec(&self.maps).map_err(|e| e.to_string())?;
        let id = digest(&self.stage, &bytes, &maps)?;
        let scratch = ScratchDir::new(root.parent().ok_or("missing output parent")?)
            .map_err(|e| e.to_string())?;
        let out = scratch.path();
        fs::write(out.join("scene.vxc"), bytes).map_err(|e| e.to_string())?;
        fs::write(out.join("locations.json"), maps).map_err(|e| e.to_string())?;
        storage::write_json(
            &out.join("cast.json"),
            &Manifest {
                stage: self.stage,
                id: id.clone(),
            },
        )
        .map_err(|e| e.to_string())?;
        let decoded = Self::open(out)?;
        decoded.inspect(&Default::default())?;
        scratch.publish(root).map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn open(root: &Path) -> Result<Self, String> {
        let Manifest { stage, id } = files::read(&files::path(root, "cast.json")?)?;
        let read = |p: &str| fs::read(files::path(root, p)?).map_err(|e| e.to_string());
        let bytes = read("scene.vxc")?;
        let maps = read("locations.json")?;
        if id != digest(&stage, &bytes, &maps)? {
            return Err("stale scene, cast or source map".into());
        }
        Ok(Self {
            world: VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default())
                .map_err(|e| e.to_string())?,
            stage,
            maps: serde_json::from_slice(&maps).map_err(|e| e.to_string())?,
        })
    }
}
