//! The original cast remains immutable. Small edits name changed instances
//! and assets only. The last published scene is selected by one atomic write.
use super::{files, storage, Archive, Scene};
use crate::scene::{Instance, Reference};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

mod compact;
mod delta;
mod live;
pub use delta::MountedWorld;
pub use live::{LiveWorld, PreparedEdit, PreviewEdit, WorldPaint};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    revisions: Vec<String>,
    drafts: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(tag = "mode", deny_unknown_fields)]
pub enum WorldEdit {
    #[serde(rename = "world_trial")]
    Trial {
        scene: String,
        base_revision: String,
        #[serde(default)]
        actors: BTreeMap<String, Instance>,
        #[serde(default)]
        assets: BTreeMap<String, Reference>,
        #[serde(default)]
        remove_actors: BTreeSet<String>,
    },
    #[serde(rename = "world_accept")]
    Accept {
        scene: String,
        base_revision: String,
        candidate_revision: String,
    },
    #[serde(rename = "world_discard")]
    Discard {
        scene: String,
        base_revision: String,
        candidate_revision: String,
    },
    #[serde(rename = "world_compact")]
    Compact {
        scene: String,
        base_revision: String,
    },
    #[serde(rename = "world_restore")]
    Restore {
        scene: String,
        base_revision: String,
        revision: String,
    },
}

impl History {
    fn read(root: &Path) -> Result<Self, String> {
        let path = files::path(root, "world.json")?;
        if path.try_exists().map_err(|e| e.to_string())? {
            let h: Self = files::read(&path)?;
            if h.revisions.is_empty() {
                return Err("empty world history".into());
            }
            Ok(h)
        } else {
            let meta: crate::scene::Manifest = files::read(&files::path(root, "cast.json")?)?;
            let id = meta.id;
            Ok(Self {
                revisions: vec![id],
                drafts: BTreeSet::new(),
            })
        }
    }

    fn path(&self, root: &Path, id: &str) -> Result<PathBuf, String> {
        if id.len() != 16 || !id.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err("invalid scene revision".into());
        }
        if id == self.revisions[0] {
            Ok(root.to_owned())
        } else {
            files::path(root, &format!("revisions/{id}"))
        }
    }

    fn archive(&self, root: &Path, id: &str) -> Result<Archive, String> {
        let archive = self.read_revision(root, id)?;
        if archive.manifest.id != id {
            return Err("world revision mismatch".into());
        }
        Ok(archive)
    }

    fn active(&self) -> &str {
        self.revisions.last().unwrap()
    }

    fn summary(&self, root: &Path) -> Result<Value, String> {
        let id = self.active();
        let archive = self.archive(root, id)?;
        let scene = archive.decode()?;
        Ok(
            json!({"base_revision":crate::digest(&self.revisions)?,"scene_id":id,
            "history":self.revisions,"drafts":self.drafts,"cast":scene.stage.cast,
            "vxc_bytes":archive.bytes.len(),"vxc_path":self.path(root,id)?.join("scene.vxc")}),
        )
    }
}

impl Scene {
    pub(super) fn open_identified(root: &Path) -> Result<(Self, String, usize), String> {
        let archive = if files::path(root, "world.json")?
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            let history = History::read(root)?;
            history.archive(root, history.active())?
        } else {
            Self::read_archive(root)?
        };
        Ok((archive.decode()?, archive.manifest.id, archive.bytes.len()))
    }

    pub fn world_history(root: &Path) -> Result<Value, String> {
        History::read(root)?.summary(root)
    }
}

impl WorldEdit {
    pub fn apply(self, library: &Path) -> Result<Value, String> {
        let (scene, base) = match &self {
            Self::Trial {
                scene,
                base_revision,
                ..
            }
            | Self::Accept {
                scene,
                base_revision,
                ..
            }
            | Self::Discard {
                scene,
                base_revision,
                ..
            }
            | Self::Compact {
                scene,
                base_revision,
            }
            | Self::Restore {
                scene,
                base_revision,
                ..
            } => (scene, base_revision),
        };
        let root = files::path(library, scene)?;
        if !root.join("cast.json").is_file() {
            return Err("expected a composed scene under the library".into());
        }
        let _lock = files::lock(&root)?;
        let mut h = History::read(&root)?;
        if *base != crate::digest(&h.revisions)? {
            return Err("stale world base_revision, query world_history".into());
        }
        let mut candidate = None;
        match self {
            Self::Trial {
                actors,
                assets,
                remove_actors,
                ..
            } => {
                let (original, cache) = h.archive(&root, h.active())?.reusable()?;
                let mut cast = original.stage.cast.clone();
                for id in remove_actors {
                    if actors.contains_key(&id) || cast.actors.remove(&id).is_none() {
                        return Err(format!("conflicting or missing actor {id}"));
                    }
                    if let Some(stage) = cast
                        .environment
                        .as_mut()
                        .and_then(|env| env.staging.as_mut())
                    {
                        stage.surfaces.retain(|track| track.actor != id);
                        if stage.projection(&id).is_some() {
                            stage.backdrop = None;
                        }
                    }
                }
                cast.actors.extend(actors);
                let used: BTreeSet<_> = cast.actors.values().map(|a| a.asset.clone()).collect();
                cast.assets.retain(|id, _| used.contains(id));
                for (alias, reference) in &assets {
                    if reference.revision.is_none() {
                        return Err(format!("{alias}: pin the requested entity revision"));
                    }
                    if cast.assets.get(alias).is_some_and(|r| r.require_approved)
                        && !reference.require_approved
                    {
                        return Err(format!("{alias}: cannot drop required approval"));
                    }
                }
                cast.assets.extend(assets);
                if crate::digest(&cast)? == crate::digest(&original.stage.cast)? {
                    return Err("world edit is unchanged".into());
                }
                // Freeze even auto-fitted cameras for meaningful comparisons.
                cast.cameras = original.world.camera_presets;
                let next = cast.resolve(library)?;
                for (name, source) in &next.stage.sources {
                    if let Some(old) = original.stage.sources.get(name) {
                        if old.revision == source.revision
                            && original.stage.cast.assets[name].rep
                                == next.stage.cast.assets[name].rep
                            && (old.artifact != source.artifact
                                || old.calibration_revision != source.calibration_revision)
                        {
                            return Err(format!("{name}: pinned evidence changed"));
                        }
                    }
                }
                let archive = next.encode_cached(Some(&cache))?;
                let id = archive.manifest.id.clone();
                if id == h.active() {
                    return Err("world edit is unchanged".into());
                }
                if id == h.revisions[0] {
                    return Err("use world_restore for the initial scene".into());
                }
                let dest = h.path(&root, &id)?;
                if dest.try_exists().map_err(|e| e.to_string())? {
                    h.materialize(&root, &id)?;
                } else {
                    Scene::save_archive(&dest, archive)?;
                }
                h.drafts.insert(id.clone());
                candidate = Some((id, dest));
            }
            Self::Discard {
                candidate_revision, ..
            } => {
                if !h.drafts.remove(&candidate_revision) {
                    return Err("unknown world draft".into());
                }
            }
            Self::Accept {
                candidate_revision, ..
            } => {
                if !h.drafts.contains(&candidate_revision) {
                    return Err("unknown world draft".into());
                }
                let (pending, cache) = h.archive(&root, &candidate_revision)?.reusable()?;
                // Re-resolve source pins and acceptance checks before switching the pointer.
                if pending
                    .stage
                    .cast
                    .resolve(library)?
                    .encode_cached(Some(&cache))?
                    .manifest
                    .id
                    != candidate_revision
                {
                    return Err("world candidate no longer matches the verified inputs".into());
                }
                h.revisions.push(candidate_revision);
                h.drafts.clear();
            }
            Self::Compact { .. } => {
                let mut reply = h.summary(&root)?;
                reply["compact"] = h.compact(&root)?;
                return Ok(reply);
            }
            Self::Restore { revision, .. } => {
                if !h.revisions.contains(&revision) {
                    return Err("unpublished world revision".into());
                }
                h.materialize(&root, &revision)?;
                h.revisions.push(revision);
                h.drafts.clear();
            }
        }
        let mut reply = h.summary(&root)?;
        if let Some((id, path)) = candidate {
            reply["candidate_revision"] = json!(id);
            reply["candidate_path"] = json!(path);
        }
        storage::write_json(&files::path(&root, "world.json")?, &h).map_err(|e| e.to_string())?;
        Ok(reply)
    }
}
