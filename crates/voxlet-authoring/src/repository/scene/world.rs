//! The original cast remains immutable. Small edits name changed instances
//! and assets only. The last published scene is selected by one atomic write.
use super::{files, storage, Archive, Scene};
use crate::scene::{Cast, Instance, Reference};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

mod batch;
mod compact;
mod context;
mod delta;
mod live;
pub use delta::MountedWorld;
pub use live::{LiveWorld, PreparedEdit, PreviewEdit, WorldPaint};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    revisions: Vec<String>,
    drafts: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    batches: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityScope {
    Actor,
    Asset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldIdentity {
    pub actor: String,
    pub scope: IdentityScope,
    pub base_generation: usize,
    pub identity_id: String,
    pub target: crate::identity::NamedTarget,
    pub edit: crate::identity::NamedEdit,
}

impl WorldIdentity {
    fn source_alias<'a>(&self, cast: &'a Cast) -> Result<&'a str, String> {
        cast.actors
            .get(&self.actor)
            .map(|actor| actor.asset.as_str())
            .ok_or_else(|| format!("unknown actor {}", self.actor))
    }

    /// Select the destination asset alias for this scope and update `cast`,
    /// cloning the source reference when an actor-scoped edit shares its alias.
    fn apply_scope(&self, cast: &mut Cast) -> Result<String, String> {
        let source_alias = self.source_alias(cast)?.to_owned();
        let source_ref = cast
            .assets
            .get(&source_alias)
            .ok_or_else(|| format!("unknown asset alias {source_alias}"))?
            .clone();
        match self.scope {
            IdentityScope::Asset => Ok(source_alias),
            IdentityScope::Actor => {
                let shared = cast
                    .actors
                    .iter()
                    .any(|(id, actor)| *id != self.actor && actor.asset == source_alias);
                if !shared {
                    return Ok(source_alias);
                }
                let cloned = clone_alias(&cast.assets, &source_alias, &self.actor);
                cast.assets.insert(cloned.clone(), source_ref);
                cast.actors
                    .get_mut(&self.actor)
                    .ok_or_else(|| format!("unknown actor {}", self.actor))?
                    .asset
                    .clone_from(&cloned);
                Ok(cloned)
            }
        }
    }
}

struct IdentityReply {
    summary: Value,
    scope: IdentityScope,
    actor: String,
    asset: String,
}

impl IdentityReply {
    fn attach(self, reply: &mut Value) {
        reply["identity_summary"] = self.summary;
        reply["scope"] = json!(self.scope);
        reply["actor"] = json!(self.actor);
        reply["asset"] = json!(self.asset);
    }
}

fn clone_alias(assets: &BTreeMap<String, Reference>, source: &str, actor: &str) -> String {
    let base = format!("{source}__{actor}");
    if !assets.contains_key(&base) {
        return base;
    }
    let mut index = 2usize;
    loop {
        let candidate = format!("{base}_{index}");
        if !assets.contains_key(&candidate) {
            return candidate;
        }
        index += 1;
    }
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
        site_edits: BTreeMap<String, crate::scene::SiteEdit>,
        #[serde(default)]
        assets: BTreeMap<String, Reference>,
        #[serde(default)]
        remove_actors: BTreeSet<String>,
        #[serde(default)]
        asset_edits: BTreeMap<String, Vec<crate::guard::Mutation>>,
        interactions: Option<voxlet_format::interactions::Interactions>,
        operation_id: Option<String>,
    },
    #[serde(rename = "world_identity_trial")]
    IdentityTrial {
        scene: String,
        base_revision: String,
        operation_id: String,
        identity_edit: Box<WorldIdentity>,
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
                batches: BTreeMap::new(),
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
        let (edit, identity_edit) = match self {
            Self::IdentityTrial {
                scene,
                base_revision,
                operation_id,
                identity_edit,
            } => (
                Self::Trial {
                    scene,
                    base_revision,
                    actors: BTreeMap::new(),
                    site_edits: BTreeMap::new(),
                    assets: BTreeMap::new(),
                    remove_actors: BTreeSet::new(),
                    asset_edits: BTreeMap::new(),
                    interactions: None,
                    operation_id: Some(operation_id),
                },
                Some(identity_edit),
            ),
            other => (other, None),
        };
        let (scene, base) = match &edit {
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
            Self::IdentityTrial { .. } => unreachable!(),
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
        let mut asset_trials = None;
        let mut identity_reply = None;
        // Hold all participating project locks through the single world pointer write.
        let mut locks = batch::Locks::default();
        match edit {
            Self::Trial {
                actors,
                site_edits,
                assets,
                remove_actors,
                scene,
                mut asset_edits,
                interactions,
                operation_id,
                base_revision,
            } => {
                let (original, cache) = h.archive(&root, h.active())?.reusable()?;
                let mut cast = original.stage.cast.clone();
                for id in remove_actors {
                    if actors.contains_key(&id) || cast.actors.remove(&id).is_none() {
                        return Err(format!("conflicting or missing actor {id}"));
                    }
                    if let Some(env) = &mut cast.environment {
                        env.interactions.retain(|actor| actor != id);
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
                cast.edit_sites(site_edits)?;
                if let Some(links) = interactions {
                    cast.environment
                        .get_or_insert_with(|| original.world.environment.clone())
                        .interactions = links;
                }
                let used: BTreeSet<_> = cast.actors.values().map(|a| a.asset.clone()).collect();
                cast.assets.retain(|id, _| used.contains(id));
                for (alias, reference) in &assets {
                    if reference.revision.is_none() {
                        return Err(format!("{alias}: pin the requested entity revision"));
                    }
                    let previous = cast.assets.get(alias);
                    // A branch may already contain a complete project while another
                    // member is awaiting review. Only its batch can introduce it.
                    // Once published the same alias can advance its own revision.
                    if previous.is_none_or(|r| r.directory != reference.directory)
                        && reference
                            .directory
                            .split('/')
                            .any(|part| part.eq_ignore_ascii_case(files::WORLD_ASSETS))
                    {
                        return Err(format!("{alias}: private branch requires its world batch"));
                    }
                    if previous.is_some_and(|r| r.require_approved) && !reference.require_approved {
                        return Err(format!("{alias}: cannot drop required approval"));
                    }
                }
                if assets.keys().any(|alias| asset_edits.contains_key(alias)) {
                    return Err("cannot replace and edit the same asset alias".into());
                }
                cast.assets.extend(assets);
                if let Some(spec) = identity_edit.as_deref() {
                    if operation_id
                        .as_deref()
                        .is_none_or(|id| id.trim().is_empty())
                    {
                        return Err("asset_edits requires operation_id".into());
                    }
                    let (mutations, summary) =
                        batch::plan_identity(library, &original.stage, spec, &mut locks)?;
                    let dest_alias = spec.apply_scope(&mut cast)?;
                    asset_edits.insert(dest_alias.clone(), mutations);
                    identity_reply = Some(IdentityReply {
                        summary,
                        scope: spec.scope,
                        actor: spec.actor.clone(),
                        asset: dest_alias,
                    });
                }
                let mut batch_id = None;
                if !asset_edits.is_empty() {
                    let op = operation_id
                        .as_deref()
                        .filter(|id| !id.trim().is_empty())
                        .ok_or("asset_edits requires operation_id")?;
                    if asset_edits
                        .keys()
                        .any(|alias| !cast.assets.contains_key(alias))
                    {
                        return Err("asset_edits requires a retained alias".into());
                    }
                    let key = crate::digest(&(&base_revision, op))?;
                    let request = match identity_edit.as_deref() {
                        Some(spec) => crate::digest(&(&cast, &asset_edits, spec))?,
                        None => crate::digest(&(&cast, &asset_edits))?,
                    };
                    let batch = batch::Batch::prepare(
                        library,
                        &scene,
                        &original.stage,
                        &asset_edits,
                        &key,
                        &request,
                        &mut locks,
                        identity_edit.as_deref(),
                    )?;
                    if !batch.ready() {
                        let mut reply = json!({"review_required":true, "base_revision":base_revision,
                        "asset_trials": batch, "operation_id":op});
                        if let Some(info) = identity_reply {
                            info.attach(&mut reply);
                        }
                        return Ok(reply);
                    }
                    batch.pin(&mut cast)?;
                    batch_id = Some(files::store(&root, &batch)?);
                    asset_trials = Some(batch);
                } else if operation_id.is_some() {
                    return Err("operation_id requires asset_edits".into());
                }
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
                if let Some(batch) = batch_id {
                    h.batches.insert(id.clone(), batch);
                }
                candidate = Some((id, dest));
            }
            Self::Discard {
                candidate_revision, ..
            } => {
                if !h.drafts.remove(&candidate_revision) {
                    return Err("unknown world draft".into());
                }
                h.batches.remove(&candidate_revision);
            }
            Self::Accept {
                candidate_revision, ..
            } => {
                if !h.drafts.contains(&candidate_revision) {
                    return Err("unknown world draft".into());
                }
                let (pending, cache) = h.archive(&root, &candidate_revision)?.reusable()?;
                if let Some(record) = h.batches.get(&candidate_revision) {
                    let batch: batch::Batch = files::record(&root, record)?;
                    let original = h.archive(&root, h.active())?.decode()?;
                    batch.verify(library, &original.stage, &pending.stage, &mut locks)?;
                }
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
                h.batches.clear();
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
                h.batches.clear();
            }
            Self::IdentityTrial { .. } => unreachable!(),
        }
        let mut reply = h.summary(&root)?;
        if let Some((id, path)) = candidate {
            reply["candidate_revision"] = json!(id);
            reply["candidate_path"] = json!(path);
        }
        if let Some(trials) = asset_trials {
            reply["asset_trials"] = json!(trials);
        }
        if let Some(info) = identity_reply {
            info.attach(&mut reply);
        }
        storage::write_json(&files::path(&root, "world.json")?, &h).map_err(|e| e.to_string())?;
        Ok(reply)
    }
}
