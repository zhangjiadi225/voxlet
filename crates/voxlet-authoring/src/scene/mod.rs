//! Reusable, revision-pinned casts. The document owns placement and the initial
//! action. One compiled asset and one address map serve every actor of a type.
mod sites;
pub use sites::{Site, SiteEdit, SiteQuery};
mod residency;
pub use residency::WorldRegion;
mod acceptance;
pub use acceptance::Expect;
mod archive;
mod fittings;
mod interactions;
pub use fittings::Fitting;
pub mod measure;
pub(crate) use measure::{posed_hit, Frame};
mod observation;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use archive::{Archive, Manifest};
use glam::Vec3;
pub use measure::{DeviationReport, ObservedViewMeasurement, Probe, Region, Subject};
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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sites: BTreeMap<String, Site>,
    #[serde(default)]
    pub cameras: Vec<CameraPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<voxlet_format::EnvironmentSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance: Option<Inspection>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub directory: String,
    pub rep: String,
    /// An omitted revision resolves once, when composing. Saved casts are pinned.
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_approved: bool,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_group: Option<String>,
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
    /// Per-source authoring reference. A cast can contain multiple calibrated actors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_revision: Option<String>,
    pub parts: BTreeMap<String, Part>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sockets: voxlet_compiler::entity::Sockets,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approved_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage {
    pub cast: Cast,
    pub sources: BTreeMap<String, Provenance>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fittings: BTreeMap<String, Fitting>,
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
        self.compose_sources(sources, None).map(|(scene, _)| scene)
    }

    pub(crate) fn compose_sources(
        self,
        sources: &BTreeMap<String, Document>,
        perform: Option<Perform>,
    ) -> Result<(Scene, Option<String>), String> {
        self.compile_fitted(
            perform,
            |_, reference| {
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
                        calibration_revision: None,
                        parts: asset.parts,
                        sockets: asset.sockets,
                        approved_actions: vec![],
                    },
                    product,
                ))
            },
            |reference| {
                sources
                    .get(&reference.directory)
                    .cloned()
                    .ok_or("missing source".into())
            },
        )
    }

    pub fn compile(
        self,
        mut resolve: impl FnMut(&Reference) -> Result<(Provenance, Product), String>,
    ) -> Result<Scene, String> {
        self.compile_fitted(
            None,
            |_, reference| resolve(reference),
            |_| Err("changing equipment requires the pinned editable source".into()),
        )
        .map(|(scene, _)| scene)
    }

    pub(crate) fn compile_fitted(
        mut self,
        perform: Option<Perform>,
        mut resolve: impl FnMut(&str, &Reference) -> Result<(Provenance, Product), String>,
        mut document: impl FnMut(&Reference) -> Result<Document, String>,
    ) -> Result<(Scene, Option<String>), String> {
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
        let mut fittings = fittings::Fittings::default();
        let mut templates = BTreeMap::new();
        let mut world = None;
        for (key, reference) in &mut self.assets {
            if key.trim().is_empty() || !self.actors.values().any(|a| a.asset == *key) {
                return Err(format!("empty or unused asset alias {key}"));
            }
            let (source, product) = resolve(key, reference)?;
            if reference
                .revision
                .as_ref()
                .is_some_and(|id| *id != source.revision)
            {
                return Err(format!("{key}: requested revision unavailable"));
            }
            reference.revision = Some(source.revision.clone());
            let Product {
                mut bundle,
                mut locations,
            } = fittings.add(key, product, &self.actors, &source, &reference.rep, || {
                document(reference)
            })?;
            if bundle.actors.len() != 1
                || !bundle.chunks.is_empty()
                || !bundle.placed_cards.is_empty()
                || !bundle.bricks.is_empty()
            {
                return Err(format!("{key}: expected a single v5 preview"));
            }
            let mut template = bundle.actors.remove(0);
            // Namespace rebasing touches asset IDs only. Part, socket and clip
            // identities are local to the entity. The alias length disambiguates separators.
            let prefix = residency::namespace(key);
            template.rig_id.insert_str(0, &prefix);
            for (id, fit) in &mut fittings.actors {
                if self.actors[id].asset == *key {
                    fit.rig.insert_str(0, &prefix);
                }
            }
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
                environment: self.environment.clone().unwrap_or_else(|| {
                    voxlet_format::EnvironmentSpec {
                        base_ground_z: 0.,
                        ..Default::default()
                    }
                }),
                chunks: vec![],
                bricks: vec![],
                cards: vec![],
                placed_cards: vec![],
                rigs: vec![],
                splines: vec![],
                actors: vec![],
                director_cues: vec![],
                camera_presets: self.cameras.clone(),
                scroll_tour: vec![],
                surfels: vec![],
                surfel_bindings: vec![],
            });
            let view = bundle.camera_presets.first().cloned().unwrap_or_default();
            world = Some(Assets::from(bundle).merge(base, &prefix, &limits)?.0);
            templates.insert(key.clone(), (template, radius, view));
            if fittings.maps.insert(key.clone(), locations).is_some() {
                return Err(format!("alias conflicts with a variant map: {key}"));
            }
            sources.insert(key.clone(), source);
        }
        let mut world = world.ok_or("scene requires at least one asset")?;
        let mut choices = BTreeMap::new();
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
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
            let (template, radius, view) = templates
                .get(&instance.asset)
                .ok_or_else(|| format!("{id}: unknown asset {}", instance.asset))?;
            if self.assets[&instance.asset].require_approved
                && !sources[&instance.asset]
                    .approved_actions
                    .contains(&instance.action)
            {
                return Err(format!(
                    "{id}: no project approval for {}/{}",
                    instance.asset, instance.action
                ));
            }
            let mut actor = template.clone();
            if let Some(fit) = fittings.actors.get(id) {
                actor.rig_id.clone_from(&fit.rig);
            }
            actor.id.clone_from(id);
            actor.initial_position = instance.position;
            actor.initial_yaw = instance.yaw_deg.to_radians();
            actor.scale = instance.scale;
            set_action(
                &world.rigs,
                &mut actor,
                &instance.action,
                instance.phase_ms,
                instance.sync_group.as_deref(),
            )?;
            if !fittings.actors.contains_key(id) && !instance.equipment.is_empty() {
                choices.insert(id.clone(), instance.equipment.clone());
            }
            let extent = Vec3::splat(radius * actor.scale);
            let position = Vec3::from(instance.position);
            if self.environment.is_none() {
                let env = &mut world.environment;
                env.world_min = Vec3::from(env.world_min).min(position - extent).to_array();
                env.world_max = Vec3::from(env.world_max).max(position + extent).to_array();
            }
            let center = position
                + glam::Quat::from_rotation_z(actor.initial_yaw)
                    * Vec3::from(view.target)
                    * actor.scale;
            let half = Vec3::splat(0.5 * view.ortho_height_voxels * actor.scale);
            min = min.min(center - half);
            max = max.max(center + half);
            world.actors.push(actor);
        }
        if world.camera_presets.is_empty() {
            world.camera_presets.push(CameraPreset {
                target: ((min + max) * 0.5).to_array(),
                ortho_height_voxels: (max - min).length().max(16.),
                pitch_rad: if world.surfels.is_empty() { 0. } else { 0.16 },
                yaw_rad: 0.,
                ..Default::default()
            });
        }
        bind_equipment(&mut world, &choices)?;
        self.bind_interactions(&mut world.environment.interactions, &fittings, &sources)?;
        let mut report = validate_world_bundle(&world, &limits);
        report
            .errors
            .extend(voxlet_compiler::validate_world_spatial(&world, false).errors);
        if !report.is_valid() {
            return Err(report.errors.join(", "));
        }
        let mut scene = Scene {
            stage: Stage {
                cast: self,
                sources,
                fittings: fittings.actors,
            },
            world,
            maps: fittings.maps,
        };
        // Selection may need the fitted camera. Only the final opening pose
        // determines whether all site markers resolve at time zero.
        let selected = if let Some(p) = perform {
            Some(scene.perform(&p.selection, &p.action)?)
        } else {
            scene.validate_sites()?;
            None
        };
        Ok((scene, selected))
    }
}

fn set_action(
    rigs: &[voxlet_format::RigTemplate],
    actor: &mut SceneActorSpec,
    action: &str,
    phase_ms: u32,
    group: Option<&str>,
) -> Result<(), String> {
    let clip = rigs
        .iter()
        .find(|r| r.id == actor.rig_id)
        .and_then(|r| r.clips.iter().find(|c| c.id == action))
        .ok_or_else(|| format!("{}: missing clip {action}", actor.id))?;
    bind_clock(actor, action, phase_ms, group, clip.duration_ms)
}

pub(crate) fn bind_clock(
    actor: &mut SceneActorSpec,
    action: &str,
    phase_ms: u32,
    group: Option<&str>,
    duration_ms: u32,
) -> Result<(), String> {
    if phase_ms > duration_ms {
        return Err(format!("{}: phase exceeds {action}", actor.id));
    }
    actor.behavior = match group {
        Some(group) => ActorBehavior::Synced {
            group: group.into(),
            clip_id: action.into(),
            phase_offset_ms: phase_ms,
        },
        None => ActorBehavior::Stationary {
            clip_id: action.into(),
            phase_offset_ms: phase_ms,
        },
    };
    Ok(())
}
