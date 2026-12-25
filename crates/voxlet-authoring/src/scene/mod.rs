//! Reusable, revision-pinned casts. The document owns placement and the initial
//! action. One compiled asset and one address map serve every actor of a type.
mod archive;
mod measure;
mod observation;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use archive::Archive;
use glam::Vec3;
pub use measure::{Probe, Subject};
pub use observation::{Inspection, Selection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::{
    entity::{Document, Part, Product, SourceMap, REST},
    recipe::{bind_equipment, Assets, Equipment},
    validate_world_bundle,
};
use voxlet_format::{ActorBehavior, CameraPreset, SceneActorSpec, VoxletLimits, VoxletWorldBundle};

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Perform {
    pub selection: Selection,
    pub action: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Cast {
    pub id: String,
    pub assets: BTreeMap<String, Reference>,
    pub actors: BTreeMap<String, Instance>,
    #[serde(default)]
    pub cameras: Vec<CameraPreset>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub directory: String,
    pub rep: String,
    /// An omitted revision resolves once, when composing. Saved casts are pinned.
    #[serde(default)]
    pub revision: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub asset: String,
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default)]
    pub yaw_deg: f32,
    #[serde(default = "one")]
    pub scale: f32,
    #[serde(default = "rest")]
    pub action: String,
    #[serde(default)]
    pub phase_ms: u32,
    #[serde(default)]
    pub equipment: Equipment,
}
fn rest() -> String {
    REST.into()
}
fn one() -> f32 {
    1.
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provenance {
    pub entity_id: String,
    pub license: String,
    pub revision: String,
    pub artifact: String,
    pub parts: BTreeMap<String, Part>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage {
    pub cast: Cast,
    pub sources: BTreeMap<String, Provenance>,
}

pub struct Scene {
    pub stage: Stage,
    pub world: VoxletWorldBundle,
    pub maps: BTreeMap<String, SourceMap>,
}

impl Cast {
    /// Compose from editable sources without a filesystem. Reference keys
    /// address a host-owned library. The normal revision checks still apply.
    pub fn compile_sources(self, sources: &BTreeMap<String, Document>) -> Result<Scene, String> {
        self.compile(|reference| {
            let source = sources
                .get(&reference.directory)
                .ok_or_else(|| format!("missing source {}", reference.directory))?;
            let encoded = source.encode(&reference.rep)?;
            let product = encoded.decode()?;
            let asset = encoded.report.asset.ok_or("missing asset identity")?;
            Ok((
                Provenance {
                    entity_id: source.entity_id.clone(),
                    license: source.license.clone(),
                    revision: asset.revision,
                    artifact: asset.artifact,
                    parts: asset.parts,
                },
                product,
            ))
        })
    }

    pub fn compile(
        mut self,
        mut resolve: impl FnMut(&Reference) -> Result<(Provenance, Product), String>,
    ) -> Result<Scene, String> {
        let limits = VoxletLimits::default();
        if self.id.trim().is_empty()
            || self.actors.is_empty()
            || self.actors.len() > limits.max_actors
        {
            return Err("expected a named scene and a valid number of instances".into());
        }
        let mut camera_ids = BTreeSet::new();
        for view in &self.cameras {
            if view.id.trim().is_empty()
                || !camera_ids.insert(&view.id)
                || !view.target.iter().all(|v| v.is_finite())
                || !view.yaw_rad.is_finite()
                || !view.pitch_rad.is_finite()
                || !view.ortho_height_voxels.is_finite()
                || view.ortho_height_voxels < 16.
            {
                return Err("invalid or duplicate orthographic camera".into());
            }
        }
        let mut sources = BTreeMap::new();
        let mut maps = BTreeMap::new();
        let mut templates = BTreeMap::new();
        let mut world = None;
        for (key, reference) in &mut self.assets {
            if key.trim().is_empty() || !self.actors.values().any(|a| a.asset == *key) {
                return Err(format!("empty or unused asset alias {key}"));
            }
            let (
                source,
                Product {
                    mut bundle,
                    mut locations,
                },
            ) = resolve(reference)?;
            if reference
                .revision
                .as_ref()
                .is_some_and(|id| *id != source.revision)
            {
                return Err(format!("{key}: requested revision unavailable"));
            }
            reference.revision = Some(source.revision.clone());
            if bundle.actors.len() != 1
                || !bundle.chunks.is_empty()
                || !bundle.placed_cards.is_empty()
                || !bundle.bricks.is_empty()
            {
                return Err(format!("{key}: expected a single v2 preview"));
            }
            let mut template = bundle.actors.remove(0);
            // Namespace rebasing touches asset IDs only. Part, socket and clip
            // identities are local to the entity. The alias length disambiguates separators.
            let prefix = format!("{}_{}.", key.len(), key);
            template.rig_id.insert_str(0, &prefix);
            if let SourceMap::Surface { parts } = &mut locations {
                for item in parts.values_mut() {
                    if let Some(id) = &mut item.surfel_id {
                        id.insert_str(0, &prefix);
                    }
                }
            }
            // Each preview describes a single actor around the origin. Its
            // envelope bounds scene navigation, not contact or visibility.
            let radius = Vec3::from(bundle.environment.world_min)
                .abs()
                .max(Vec3::from(bundle.environment.world_max).abs())
                .length();
            let base = world.unwrap_or_else(|| VoxletWorldBundle {
                meta: voxlet_format::BundleMetadata {
                    id: self.id.clone(),
                    title: self.id.clone(),
                    author: String::new(),
                    description: "Compiled entity cast".into(),
                },
                palette: Default::default(),
                environment: bundle.environment.clone(),
                chunks: vec![],
                bricks: vec![],
                cards: vec![],
                placed_cards: vec![],
                rigs: vec![],
                splines: vec![],
                actors: vec![],
                director_cues: vec![],
                camera_presets: if self.cameras.is_empty() {
                    bundle.camera_presets.clone()
                } else {
                    self.cameras.clone()
                },
                scroll_tour: vec![],
                surfels: vec![],
                surfel_bindings: vec![],
            });
            world = Some(Assets::from(bundle).merge(base, &prefix, &limits)?.0);
            templates.insert(key.clone(), (template, radius));
            maps.insert(key.clone(), locations);
            sources.insert(key.clone(), source);
        }
        let mut world = world.ok_or("scene requires at least one asset")?;
        let mut choices = BTreeMap::new();
        for (id, instance) in &self.actors {
            if id.trim().is_empty()
                || id == "*"
                || !instance.position.iter().all(|x| x.is_finite())
                || !instance.yaw_deg.is_finite()
                || !instance.scale.is_finite()
                || instance.scale <= 0.
            {
                return Err(format!("invalid actor or transform {id}"));
            }
            let (template, radius) = templates
                .get(&instance.asset)
                .ok_or_else(|| format!("{id}: unknown asset {}", instance.asset))?;
            let mut actor = template.clone();
            actor.id.clone_from(id);
            actor.initial_position = instance.position;
            actor.initial_yaw = instance.yaw_deg.to_radians();
            actor.scale = instance.scale;
            set_action(&world.rigs, &mut actor, &instance.action, instance.phase_ms)?;
            if !instance.equipment.is_empty() {
                choices.insert(id.clone(), instance.equipment.clone());
            }
            let extent = Vec3::splat(radius * actor.scale);
            let position = Vec3::from(instance.position);
            let env = &mut world.environment;
            env.world_min = Vec3::from(env.world_min).min(position - extent).to_array();
            env.world_max = Vec3::from(env.world_max).max(position + extent).to_array();
            world.actors.push(actor);
        }
        bind_equipment(&mut world, &choices)?;
        let mut report = validate_world_bundle(&world, &limits);
        report
            .errors
            .extend(voxlet_compiler::validate_world_spatial(&world, false).errors);
        if !report.is_valid() {
            return Err(report.errors.join(", "));
        }
        Ok(Scene {
            stage: Stage {
                cast: self,
                sources,
            },
            world,
            maps,
        })
    }
}

fn set_action(
    rigs: &[voxlet_format::RigTemplate],
    actor: &mut SceneActorSpec,
    action: &str,
    phase_ms: u32,
) -> Result<(), String> {
    let clip = rigs
        .iter()
        .find(|r| r.id == actor.rig_id)
        .and_then(|r| r.clips.iter().find(|c| c.id == action))
        .ok_or_else(|| format!("{}: missing clip {action}", actor.id))?;
    if phase_ms > clip.duration_ms {
        return Err(format!("{}: phase exceeds {action}", actor.id));
    }
    actor.behavior = ActorBehavior::Stationary {
        clip_id: action.into(),
        phase_offset_ms: phase_ms,
    };
    Ok(())
}
