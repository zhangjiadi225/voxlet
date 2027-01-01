//! Follow persistent material identities through two pre-view world poses.
//! A map entry identifies a sample, not its visibility in a registered image.
mod frame;
pub use frame::{FrameOutcome, MaterialFrame};
mod identity;
mod inverse;
mod observe;
pub use inverse::{Correction, CorrectionLimits};

use super::project;
use crate::playback::{particle, Replay};
use glam::{DVec3, Mat4, Vec3};
use observe::Observation;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Document, Product, SourceMap};
use voxlet_format::SurfelAsset;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub rep: String,
    pub action: String,
    pub part: String,
    pub patch: String,
    pub source_ms: u32,
    pub target_ms: u32,
    pub points: Vec<Pin>,
    #[serde(default)]
    pub correction_limits: CorrectionLimits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub point_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_world: Option<[f64; 3]>,
    /// Ordered neighbors in this request, from the same material sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangent_points: Option<[String; 2]>,
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub rep: String,
    pub actor: String,
    pub part: String,
    pub patch: String,
    pub revision: String,
    pub space: &'static str,
    pub control_space: &'static str,
    pub replay_order_ms: Vec<u32>,
    pub source_pose: Pose,
    pub target_pose: Pose,
    pub reports: Vec<Report>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pose {
    pub time_ms: u32,
    pub requested_clip: String,
    pub resolved_clip: Option<String>,
    pub variant_basis: Option<String>,
    pub progress: f32,
    pub clock_ms: f64,
    pub draw_status: &'static str,
    pub has_weight_ramp: Option<bool>,
    /// Per-part weights. Individual sparse targets need not affect every point.
    pub active_morphs: Option<BTreeMap<String, f32>>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub point_id: String,
    pub address_status: &'static str,
    pub source_visible: Option<bool>,
    pub target_visible: Option<bool>,
    pub rest_local: Option<[f64; 3]>,
    pub decoded_local: Option<[f32; 3]>,
    pub quantization_delta: Option<[f64; 3]>,
    pub joint_weights: Option<BTreeMap<String, f32>>,
    pub source: Option<Sample>,
    pub target: Option<Sample>,
    pub binding: Option<project::Binding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material_frame: Option<MaterialFrame>,
    pub correction: Option<Correction>,
}

#[derive(Debug, Serialize)]
pub struct Sample {
    pub world: [f64; 3],
    pub deformed_local: [f32; 3],
    pub active_morph_delta: [f64; 3],
    #[serde(skip)]
    transform: Mat4,
}

impl Request {
    fn validate(&self) -> Result<(), String> {
        if !(1..=128).contains(&self.points.len()) {
            return Err("transport needs 1..128 named points".into());
        }
        if self.source_ms.max(self.target_ms) > Replay::MAX_TIME_MS {
            return Err("transport exceeds the isolated replay window".into());
        }
        self.correction_limits.validate()?;
        let mut names = BTreeSet::new();
        let mut vertices = BTreeSet::new();
        for pin in &self.points {
            let id = &pin.point_id;
            if id.trim().is_empty() || !names.insert(id) {
                return Err("transport requires distinct nonempty point IDs".into());
            }
            if let Some(vertex) = pin.vertex {
                if id.len() > 128 || id.chars().any(char::is_control) {
                    return Err(
                        "project binding IDs must be printable and at most 128 bytes".into(),
                    );
                }
                if !vertices.insert(vertex) {
                    return Err("transport points must bind to distinct mesh vertices".into());
                }
            }
            if pin
                .goal_world
                .is_some_and(|p| !DVec3::from(p).as_vec3().is_finite())
            {
                return Err(format!("{id}: expected a finite goal within world range"));
            }
        }
        Ok(())
    }
}

impl Pin {
    fn report(
        &self,
        part: &str,
        address: identity::Address,
        asset: Option<&SurfelAsset>,
        source: &Observation<'_>,
        target: &Observation<'_>,
        limits: &CorrectionLimits,
    ) -> Result<Report, String> {
        let mut report = Report {
            point_id: self.point_id.clone(),
            address_status: address.status,
            source_visible: self.source_visible,
            target_visible: self.target_visible,
            rest_local: address.rest.map(|p| p.to_array()),
            decoded_local: None,
            quantization_delta: None,
            joint_weights: None,
            source: None,
            target: None,
            binding: None,
            material_frame: None,
            correction: None,
        };
        let Some(index) = address.index else {
            return Ok(report);
        };
        let rest = address
            .rest
            .ok_or("missing rest geometry for mapped particle")?;
        // Static positions and influences exist even if visibility tracks
        // suppress the draw in both poses. They cannot stand in for either pose.
        let asset = asset.ok_or("mapped transport point without a compiled surface")?;
        let word = *asset
            .points
            .get(index)
            .ok_or("transport point missing from compiled surface")?;
        let decoded = Vec3::from(asset.unpack_point(word).pos);
        if !decoded.is_finite() {
            return Err("non-finite decoded transport point".into());
        }
        report.decoded_local = Some(decoded.to_array());
        report.quantization_delta = Some((decoded.as_dvec3() - rest).to_array());
        report.joint_weights = Some(particle::weights(asset, index, target.part.rig, part)?);
        report.source = source.sample(index, decoded)?;
        report.target = target.sample(index, decoded)?;
        if let (Some(vertex), Some(from), Some(to)) = (self.vertex, &report.source, &report.target)
        {
            report.binding = Some(project::Binding {
                id: self.point_id.clone(),
                kind: project::Kind::Material,
                vertex,
                point: Some(from.world),
                target_point: Some(to.world),
                joint: None,
                source_visible: self.source_visible,
                target_visible: self.target_visible,
                tangent_basis: None,
                offset_px: [0.; 2],
            });
        }
        // A world-space goal is independent of camera visibility. Never
        // replace an observed projection target with a hypothetical goal.
        if let (Some(goal), Some(to)) = (self.goal_world, &report.target) {
            report.correction = Some(Correction::solve(rest, to, goal, limits));
        }
        Ok(report)
    }
}

// The entity query binds the source revision to its checked product. Equal
// point names alone cannot prove that geometry and motion come from that source.
pub(crate) fn solve(
    input: &Request,
    doc: &Document,
    revision: &str,
    product: &Product,
) -> Result<Output, String> {
    input.validate()?;
    let SourceMap::Surface { parts } = &product.locations else {
        return Err("transport requires a compiled particle representation".into());
    };
    let map = parts.get(&input.part).ok_or("missing transport part")?;
    let bound = identity::bind(input, doc, revision, map)?;
    let world = &product.bundle;
    let asset = map
        .surfel_id
        .as_ref()
        .map(|id| {
            let asset = world
                .surfels
                .iter()
                .find(|asset| asset.id == *id)
                .ok_or("missing compiled transport surface")?;
            if asset.point_count() != map.points.len() {
                return Err("inconsistent transport point count");
            }
            Ok(asset)
        })
        .transpose()?;
    let actor = &world
        .actors
        .first()
        .ok_or("missing transport preview actor")?
        .id;
    let mut replay = Replay::new(world);
    replay.play(actor, &input.action)?;
    let first = input.source_ms.min(input.target_ms);
    let last = input.source_ms.max(input.target_ms);
    let mut replay_order_ms = vec![first];
    let early = replay.at(first)?;
    let late = if first == last {
        None
    } else {
        replay_order_ms.push(last);
        Some(replay.at(last)?)
    };
    let a = Observation::new(world, map, &early, actor, &input.part, first)?;
    let b = late
        .as_ref()
        .map(|f| Observation::new(world, map, f, actor, &input.part, last))
        .transpose()?;
    let b = b.as_ref().unwrap_or(&a);
    let (source, target) = if input.source_ms <= input.target_ms {
        (&a, b)
    } else {
        (b, &a)
    };
    if source.part.rig.id != target.part.rig.id {
        return Err("transport poses do not share a rig".into());
    }
    let mut reports = input
        .points
        .iter()
        .zip(bound)
        .map(|(pin, address)| {
            pin.report(
                &input.part,
                address,
                asset,
                source,
                target,
                &input.correction_limits,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    frame::populate(&input.points, &mut reports)?;
    Ok(Output {
        rep: input.rep.clone(),
        actor: actor.clone(),
        part: input.part.clone(),
        patch: input.patch.clone(),
        revision: revision.to_owned(),
        space: "world_pre_view",
        control_space: "part_local_pre_skin",
        replay_order_ms,
        source_pose: source.info.clone(),
        target_pose: target.info.clone(),
        reports,
    })
}
