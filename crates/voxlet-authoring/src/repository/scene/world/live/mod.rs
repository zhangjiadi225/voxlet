//! Disposable preview plans over an already verified playback archive.
//! Only explicit staging crosses the repository's ordinary publication gates.
mod paint;
use super::{files, Instance, MountedWorld, WorldEdit};
use crate::scene::{Cast, WorldRegion};
pub use paint::WorldPaint;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{Arc, OnceLock},
};
use voxlet_compiler::entity::SourceMap;
use voxlet_format::{SceneActorSpec, VoxletLimits, VoxletWorldBundle};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewEdit {
    #[serde(default)]
    pub actors: BTreeMap<String, Instance>,
    #[serde(default)]
    pub remove_actors: BTreeSet<String>,
    pub paint: Option<WorldPaint>,
}

pub enum PreparedEdit {
    Actors {
        updates: BTreeMap<String, (Instance, SceneActorSpec)>,
        remove_actors: BTreeSet<String>,
    },
    Paint {
        stroke: WorldPaint,
        surface: usize,
        points: Vec<usize>,
    },
}

impl PreparedEdit {
    pub fn summary(&self) -> Value {
        match self {
            Self::Actors {
                updates,
                remove_actors,
            } => {
                json!({"kind":"actors","upserts":updates.keys().collect::<Vec<_>>(),"remove_actors":remove_actors})
            }
            Self::Paint { stroke, points, .. } => {
                json!({"kind":"paint","asset":stroke.asset,"part":stroke.part,"points":points.len()})
            }
        }
    }
}

/// Shared across background jobs. No renderer, mutable session or source
/// project is accessible from the preparation path.
#[derive(Clone)]
pub struct LiveWorld(Arc<Base>);

struct Base {
    mounted: MountedWorld,
    region: Option<WorldRegion>,
    initial: BTreeMap<String, Instance>,
    templates: Vec<SceneActorSpec>,
    durations: BTreeMap<String, BTreeMap<String, u32>>,
    surfaces: BTreeMap<String, (usize, usize)>,
    maps: OnceLock<Result<BTreeMap<String, SourceMap>, String>>,
}

impl LiveWorld {
    pub fn open(
        root: &Path,
        previous: Option<&MountedWorld>,
        update: Option<&Value>,
        region: Option<&WorldRegion>,
    ) -> Result<(Self, Cast, VoxletWorldBundle), String> {
        let (mounted, cast, bundle) = MountedWorld::open(root, previous, update, region)?;
        let live = Self(Arc::new(Base {
            mounted,
            region: region.cloned(),
            initial: cast.actors.clone(),
            templates: bundle.actors.clone(),
            durations: bundle
                .rigs
                .iter()
                .map(|r| {
                    (
                        r.id.clone(),
                        r.clips
                            .iter()
                            .map(|c| (c.id.clone(), c.duration_ms))
                            .collect(),
                    )
                })
                .collect(),
            surfaces: bundle
                .surfels
                .iter()
                .enumerate()
                .map(|(i, s)| (s.id.clone(), (i, s.points.len())))
                .collect(),
            maps: OnceLock::new(),
        }));
        Ok((live, cast, bundle))
    }

    pub fn mounted(&self) -> &MountedWorld {
        &self.0.mounted
    }

    pub fn prepare(
        &self,
        current: &BTreeMap<String, Instance>,
        edit: PreviewEdit,
    ) -> Result<PreparedEdit, String> {
        let PreviewEdit {
            actors,
            remove_actors,
            paint,
        } = edit;
        if let Some(paint) = paint {
            if !actors.is_empty() || !remove_actors.is_empty() {
                return Err("prepare actor changes and paint separately".into());
            }
            return self.prepare_paint(paint);
        }
        let base = &self.0;
        let stage = &base.mounted.archive.manifest.stage;
        let mut count = stage.cast.actors.len() - base.initial.len() + current.len();
        let staging = stage
            .cast
            .environment
            .as_ref()
            .and_then(|e| e.staging.as_ref());
        for id in &remove_actors {
            if !current.contains_key(id) || actors.contains_key(id) {
                return Err(format!("conflicting or missing resident actor {id}"));
            }
            if staging.is_some_and(|s| {
                s.projection(id).is_some() || s.surfaces.iter().any(|t| t.actor == *id)
            }) {
                return Err(format!(
                    "use world_trial to remove staging bindings on {id}"
                ));
            }
            count -= 1;
        }
        let mut updates = BTreeMap::new();
        for (id, actor) in actors {
            if id.trim().is_empty()
                || id == "*"
                || !actor.position.iter().all(|v| v.is_finite())
                || !actor.scale.is_finite()
                || actor.scale <= 0.
                || !actor.yaw_deg.is_finite()
                || actor
                    .sync_group
                    .as_deref()
                    .is_some_and(|g| g.trim().is_empty() || g == "*")
            {
                return Err(format!("invalid actor or transform {id}"));
            }
            if stage.cast.actors.contains_key(&id) && !base.initial.contains_key(&id) {
                return Err(format!("{id} is not resident"));
            }
            if base.region.as_ref().is_some_and(|r| {
                !r.contains(actor.position)
                    && !r.always_loaded.contains(&id)
                    && !staging.is_some_and(|s| s.projection(&id).is_some())
            }) {
                return Err(format!("{id} lies outside the mounted region"));
            }
            if let Some(old) = current.get(&id) {
                if crate::digest(old)? == crate::digest(&actor)? {
                    continue;
                }
                if old.asset != actor.asset
                    && staging.is_some_and(|s| {
                        s.projection(&id).is_some() || s.surfaces.iter().any(|t| t.actor == id)
                    })
                {
                    return Err(format!(
                        "use world_trial to change staging bindings on {id}"
                    ));
                }
            } else {
                count += 1;
            }
            let mut spec=base.templates.iter().find(|spec|base.initial.get(&spec.id).is_some_and(|instance|
                instance.asset==actor.asset && instance.equipment==actor.equipment)).cloned()
                .ok_or_else(||format!("{id}: use a resident asset and equipment combination or stage a world_trial"))?;
            let source = stage
                .sources
                .get(&actor.asset)
                .ok_or("missing pinned provenance")?;
            if stage.cast.assets[&actor.asset].require_approved
                && !source.approved_actions.contains(&actor.action)
            {
                return Err(format!("{id}: no approval for {}", actor.action));
            }
            let duration = base
                .durations
                .get(&spec.rig_id)
                .and_then(|clips| clips.get(&actor.action))
                .ok_or_else(|| format!("{id}: unknown action {}", actor.action))?;
            spec.id.clone_from(&id);
            spec.initial_position = actor.position;
            spec.initial_yaw = actor.yaw_deg.to_radians();
            spec.scale = actor.scale;
            crate::scene::bind_clock(
                &mut spec,
                &actor.action,
                actor.phase_ms,
                actor.sync_group.as_deref(),
                *duration,
            )?;
            updates.insert(id, (actor, spec));
        }
        if count == 0 || count > VoxletLimits::default().max_actors {
            return Err("invalid world actor count".into());
        }
        if updates.is_empty() && remove_actors.is_empty() {
            return Err("preview is unchanged".into());
        }
        Ok(PreparedEdit::Actors {
            updates,
            remove_actors,
        })
    }

    /// Resolve the caller's library-relative scene and prevent an accidental
    /// write to an unrelated project with identical content.
    pub fn stage(
        &self,
        root: &Path,
        library: &Path,
        scene: &str,
        current: &BTreeMap<String, Instance>,
        paint: &[&WorldPaint],
        operation_id: Option<&str>,
    ) -> Result<Value, String> {
        let path = files::path(library, scene)?;
        if path.canonicalize().map_err(|e| e.to_string())?
            != root.canonicalize().map_err(|e| e.to_string())?
        {
            return Err("stage requires the mounted scene under the specified library".into());
        }
        if !paint.is_empty() {
            let id = operation_id.ok_or("paint staging requires operation_id")?;
            return self
                .mounted()
                .with_current(root, || self.stage_paint(library, scene, paint, id));
        }
        if operation_id.is_some() {
            return Err("operation_id only applies to entity paint trials".into());
        }
        let mut actors = BTreeMap::new();
        for (id, item) in current {
            if self.0.initial.get(id).map(crate::digest).transpose()? != Some(crate::digest(item)?)
            {
                actors.insert(id.clone(), item.clone());
            }
        }
        let remove_actors = self
            .0
            .initial
            .keys()
            .filter(|id| !current.contains_key(*id))
            .cloned()
            .collect();
        let trial = WorldEdit::Trial {
            scene: scene.into(),
            base_revision: self.mounted().revision().into(),
            actors,
            remove_actors,
            assets: BTreeMap::new(),
        }
        .apply(library)?;
        Ok(json!({"kind":"world_trial","trial":trial}))
    }
}
