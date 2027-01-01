//! Evaluate a whole parameter vector against one isolated, compiled pose.
//! Times are independent clip seeks. No scene history is advanced or inferred.
mod binding;
mod joints;
mod knots;
mod layer;
mod sample;
#[cfg(test)]
mod tests;
mod worlds;

use crate::{calibration::FrozenCamera, playback::Marker, shape_math::multiview::Projection};
pub(super) use binding::Addresses;
use binding::Part;
pub use joints::Joint;
pub(super) use joints::Shared as SharedJoints;
pub(super) use knots::ParameterKnot;
pub(super) use layer::LayerMap;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Document, Product, SourceMap};
use voxlet_format::{ActorBehavior, RigDriverInput, RigDriverScope, RigDriverTarget, RigTemplate};
use voxlet_sim::{
    observation::{ActorPose, ObservedFrame},
    packet::JointSpring,
    CameraState, ParamValueSource, ViewCoverage, ViewSpec,
};
pub(super) use worlds::{charge_product, Worlds};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub rep: String,
    pub action: String,
    pub markers: BTreeMap<String, Marker>,
    /// Explicit local rotations by part, separate from declared host inputs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joints: BTreeMap<String, Joint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<FrozenCamera>,
    /// Explicit registration with other observations on the same pixel canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<String>,
    #[serde(default)]
    pub require_in_frame: bool,
}

#[derive(Debug, Serialize)]
pub(super) struct Observation {
    pub points: BTreeMap<String, Option<[f64; 3]>>,
    pub branch: Vec<String>,
    missing: BTreeMap<String, &'static str>,
    pub outside_canvas: Vec<String>,
    visibility: &'static str,
    clock_source: &'static str,
    time_ms: u32,
    scene_ms: u64,
    joint_springs: Vec<JointSpring>,
    joint_sources: BTreeMap<String, joints::Source>,
    sampled_ms: f64,
    direction: i8,
    base_camera_yaw_rad: f32,
    camera_yaw_rad: f32,
    resolved_clip: String,
    variant_basis: Option<String>,
    progress: f32,
    parameters: BTreeMap<String, Parameter>,
    active_position_morphs: BTreeMap<String, BTreeMap<String, f32>>,
    view_azimuth_deg: BTreeMap<String, Option<f32>>,
    view_uncovered: BTreeMap<String, String>,
}

impl Observation {
    /// The player's logical clip sample already accounts for the loop mode,
    /// art ticks and directional substitutions. Do not divide by the length
    /// of the displayed variant or the span of the requested sample times.
    pub(super) fn clip_progress(&self) -> Result<f32, String> {
        if !(0.0..=1.).contains(&self.progress) {
            return Err("invalid sampled clip progress".into());
        }
        Ok(self.progress)
    }

    pub(super) fn signal(&self, id: &str) -> Result<f32, String> {
        self.parameters
            .get(id)
            .map(|p| p.value)
            .ok_or_else(|| format!("missing signal parameter {id}"))
    }

    pub(super) fn has_uncovered(&self) -> bool {
        !self.view_uncovered.is_empty()
    }
}

#[derive(Debug, Serialize)]
struct Parameter {
    value: f32,
    source: ParamValueSource,
}

struct Input {
    name: String,
    axis: usize,
    parameter: usize,
}

struct Camera {
    state: CameraState,
    projection: Projection,
    size: [u32; 2],
    requested_snap: bool,
}

impl Camera {
    fn new(c: &FrozenCamera, live: bool) -> Result<Self, String> {
        // Live quads use the raw camera target, unlike the snapped surface
        // frustum. Match the actual per-representation renderer.
        let mut framing = c.clone();
        if live {
            framing.pixel_snap = false;
        }
        Ok(Self {
            projection: Projection::new(&framing)?,
            requested_snap: c.pixel_snap,
            state: CameraState {
                target: c.target.into(),
                yaw_rad: c.yaw_deg.to_radians(),
                pitch_rad: c.pitch_deg.to_radians(),
                ortho_height_voxels: c.ortho_height,
            },
            size: c.size,
        })
    }
}

pub(super) struct Prepared<'a> {
    rep: String,
    actor: String,
    action: String,
    camera: Option<Camera>,
    locations: &'a SourceMap,
    times: Vec<u32>,
    axis_count: usize,
    inputs: Vec<Input>,
    joints: Vec<joints::Bound>,
    read: BTreeSet<String>,
    parts: Vec<Part<'a>>,
    curves: Vec<knots::Curve<'a>>,
    work: u64,
}

// A document-wide declaration alone does not establish a consumer. The
// compiler filters drivers per representation; the player also gates views.
fn consumers(
    rig: &RigTemplate,
    axes: &[String],
    doc: &Document,
    view: bool,
) -> Result<Vec<Input>, String> {
    let Some(ext) = &rig.extensions else {
        return Ok(Vec::new());
    };
    let mut names = BTreeMap::new();
    for driver in &ext.drivers {
        if (!view && driver.scope == RigDriverScope::ViewRelative)
            || matches!(driver.target, RigDriverTarget::PartMaterial { .. })
        {
            continue;
        }
        if let RigDriverInput::Param { param_index } = driver.input {
            let index = usize::from(param_index);
            let p = ext
                .params
                .get(index)
                .ok_or("invalid driver parameter index")?;
            names.insert(&p.id, index);
        }
    }
    let mut result = Vec::new();
    for (axis, name) in axes.iter().enumerate() {
        let Some(&parameter) = names.get(name) else {
            continue;
        };
        let p = &ext.params[parameter];
        let source = doc.params.get(name).ok_or("missing source parameter")?;
        if !p.allow_host || !source.allow_host {
            return Err(format!("{name}: host write disabled for coordination"));
        }
        if p.min != source.min
            || p.max != source.max
            || p.kind != source.kind
            || p.allow_action != source.allow_action
            || p.default_value != source.default_value
        {
            return Err(format!("{name}: compiled and source parameters disagree"));
        }
        result.push(Input {
            name: name.clone(),
            axis,
            parameter,
        });
    }
    Ok(result)
}

impl Addresses<'_> {
    pub(super) fn prepare<'a>(
        &self,
        group: &Group,
        axes: &[String],
        doc: &Document,
        product: &'a Product,
        times: &[u32],
        worlds: &mut Worlds,
    ) -> Result<Prepared<'a>, String> {
        if !(1..=32).contains(&times.len()) || !(1..=256).contains(&group.markers.len()) {
            return Err("coordination pose needs 1..32 times and 1..256 markers per group".into());
        }
        if axes.iter().collect::<BTreeSet<_>>().len() != axes.len() {
            return Err("duplicate pose parameter".into());
        }
        if (group.canvas.is_some() || group.require_in_frame) && group.camera.is_none() {
            return Err("a registered canvas or require_in_frame needs a camera".into());
        }
        if matches!(&product.locations, SourceMap::Pixels { .. }) {
            return Err(
                "baked pixels have no runtime part drivers; use live layers or a surface".into(),
            );
        }
        let bundle = &product.bundle;
        let [actor] = bundle.actors.as_slice() else {
            return Err("coordination needs an isolated preview actor".into());
        };
        if !matches!(actor.behavior, ActorBehavior::Stationary { .. })
            || !bundle.director_cues.is_empty()
            || !bundle.environment.interactions.is_empty()
        {
            return Err("isolated clip seeks cannot evaluate scene history".into());
        }
        let rig = bundle
            .rigs
            .iter()
            .find(|r| r.id == actor.rig_id)
            .ok_or("missing coordination preview rig")?;
        if !rig.clips.iter().any(|c| c.id == group.action) {
            return Err(format!("{}: unknown action {}", group.rep, group.action));
        }
        let live = matches!(&product.locations, SourceMap::LiveLayers { .. });
        let camera = group
            .camera
            .as_ref()
            .map(|c| Camera::new(c, live))
            .transpose()?;
        let inputs = consumers(rig, axes, doc, camera.is_some())?;
        let joints = joints::bind(group, axes, doc, rig)?;
        let inactive = doc.inactive_parts(&Default::default())?;
        let parts = binding::bind(group, product, rig, worlds, self, &inactive)?;
        worlds.load(&group.rep, bundle)?;
        worlds.validate_joints(&group.rep, &actor.id, &joints)?;
        let curves = knots::bind(rig, bundle, group, &parts, &inputs, worlds)?;
        let work = worlds::frame_work(rig, bundle, group, &parts, inputs.len())
            + curves.iter().map(knots::Curve::work).sum::<u64>();
        Ok(Prepared {
            rep: group.rep.clone(),
            actor: actor.id.clone(),
            action: group.action.clone(),
            camera,
            locations: &product.locations,
            times: times.to_vec(),
            axis_count: axes.len(),
            inputs,
            joints,
            read: BTreeSet::new(),
            parts,
            curves,
            work,
        })
    }
}

#[cfg(test)]
fn prepare<'a>(
    group: &Group,
    axes: &[String],
    doc: &Document,
    product: &'a Product,
    times: &[u32],
    worlds: &mut Worlds,
) -> Result<Prepared<'a>, String> {
    Addresses::collect([group], |_| Some(product), worlds)?
        .prepare(group, axes, doc, product, times, worlds)
}

struct Evaluation<'a> {
    bundle: &'a voxlet_format::VoxletWorldBundle,
    frame: ObservedFrame,
    observation: Observation,
}

impl Prepared<'_> {
    pub(super) fn read_unforced(&mut self, param: &str) {
        self.read.insert(param.to_owned());
    }

    pub(super) fn used(&self) -> Vec<String> {
        self.inputs.iter().map(|i| i.name.clone()).collect()
    }

    pub(super) fn dimension(&self) -> usize {
        if self.camera.is_some() {
            2
        } else {
            3
        }
    }

    pub(super) fn units(&self) -> &'static str {
        if self.camera.is_some() {
            "screen_px"
        } else {
            "world"
        }
    }

    pub(super) fn work(&self) -> u64 {
        self.work
    }

    fn parameters(
        &self,
        pose: &ActorPose,
        values: Option<&[f32]>,
    ) -> Result<BTreeMap<String, Parameter>, String> {
        let expected = if values.is_some() {
            self.inputs.len()
        } else {
            0
        };
        if pose
            .resolved_params
            .iter()
            .filter(|p| p.source == ParamValueSource::HostOverride)
            .count()
            != expected
        {
            return Err("unexpected host overrides in isolated pose".into());
        }
        let mut result = BTreeMap::new();
        for input in &self.inputs {
            let p = pose
                .resolved_params
                .get(input.parameter)
                .filter(|p| p.id == input.name && p.value.is_finite())
                .ok_or("missing or invalid resolved pose parameter")?;
            if values.is_some_and(|v| {
                p.source != ParamValueSource::HostOverride || p.value != v[input.axis]
            }) {
                return Err(format!(
                    "{}: host parameter did not reach the pose",
                    input.name
                ));
            }
            result.insert(
                input.name.clone(),
                Parameter {
                    value: p.value,
                    source: p.source,
                },
            );
        }
        if values.is_none() && !self.read.is_empty() {
            for p in &pose.resolved_params {
                if self.read.contains(&p.id) {
                    if p.kind != voxlet_format::RigParamKind::Scalar || !p.value.is_finite() {
                        return Err(format!("{}: signal needs a finite scalar", p.id));
                    }
                    result.insert(
                        p.id.clone(),
                        Parameter {
                            value: p.value,
                            source: p.source,
                        },
                    );
                }
            }
        }
        Ok(result)
    }

    pub(super) fn observe(
        &mut self,
        index: usize,
        values: Option<&[f32]>,
        worlds: &mut Worlds,
    ) -> Result<Observation, String> {
        let Evaluation {
            bundle,
            frame,
            mut observation,
        } = self.evaluate(index, values, worlds)?;
        let pose = frame.actor(&self.actor)?;
        for part in &self.parts {
            part.sample(bundle, &frame, pose, self.camera.as_ref(), &mut observation)?;
        }
        Ok(observation)
    }

    /// Both marker measurements and the final inverse drawing placement must
    /// use the same isolated clock, view, parameter checks and evaluated frame.
    fn evaluate<'w>(
        &self,
        index: usize,
        values: Option<&[f32]>,
        worlds: &'w mut Worlds,
    ) -> Result<Evaluation<'w>, String> {
        let time_ms = *self.times.get(index).ok_or("invalid pose time index")?;
        if values.is_some_and(|v| v.len() != self.axis_count) {
            return Err("expected a complete coordination parameter vector".into());
        }
        let (sim, joint_springs) = worlds.seek(self, time_ms, values)?;
        let base = sim.peek_world();
        // Even an unprojected world pose can select a directional variant
        // using the preview's original camera.
        let base_camera_yaw_rad = base.frame.camera.yaw_rad;
        let mut view_azimuth_deg = BTreeMap::new();
        let mut view_uncovered = BTreeMap::new();
        let frame = if let Some(camera) = &self.camera {
            let view = sim.evaluate_view(
                &base,
                &ViewSpec {
                    view_id: self.rep.clone(),
                    camera: camera.state,
                    camera_version: base.frame.camera_version,
                    parallax_strength: 0.,
                    lod_bias: base.frame.surfel_lod_bias,
                },
            );
            if let Some(diagnostics) = view.diagnostics.get(&self.actor) {
                for diag in diagnostics {
                    view_azimuth_deg.insert(diag.driver_id.clone(), diag.azimuth_deg);
                    if let ViewCoverage::Uncovered { reason } = &diag.coverage {
                        view_uncovered.insert(diag.driver_id.clone(), reason.clone());
                    }
                }
            }
            ObservedFrame {
                frame: view.frame,
                actors: view.actors,
            }
        } else {
            base
        };
        let pose = frame.actor(&self.actor)?;
        if pose.transitioning
            || pose.clock_ms != f64::from(time_ms)
            || frame.frame.time_ms != self.scene_ms(time_ms)
            || !sim.matches_action(pose, &self.action, frame.frame.camera.yaw_rad)
        {
            return Err(format!("{}: unexpected pose at {time_ms} ms", self.rep));
        }
        let resolved_clip = pose.resolved.clone().ok_or("unresolved pose")?;
        let sampled = pose.sampled.as_ref().ok_or("missing clip sample")?;
        let mut branch = vec![
            resolved_clip.clone(),
            pose.variant_basis.clone().unwrap_or_default(),
        ];
        // Both ends of the wrapped azimuth can be covered with very
        // different endpoint poses. Never differentiate across that cut.
        // Keep a front sector so small turns around zero stay together.
        for (id, angle) in &view_azimuth_deg {
            let sector = match angle {
                None => "unknown",
                Some(a) if *a < -90. => "rear_negative",
                Some(a) if *a > 90. => "rear_positive",
                Some(_) => "front",
            };
            branch.push(format!("view:{id}:{sector}"));
        }
        for (id, reason) in &view_uncovered {
            branch.push(format!("uncovered:{id}:{reason}"));
        }
        for curve in &self.curves {
            curve.append_branch(pose, &view_azimuth_deg, &mut branch)?;
        }
        let observation = Observation {
            points: BTreeMap::new(),
            branch,
            missing: BTreeMap::new(),
            outside_canvas: Vec::new(),
            visibility: "geometric_markers_without_pixel_occlusion",
            clock_source: "isolated_clip_seek",
            time_ms,
            scene_ms: frame.frame.time_ms,
            joint_springs,
            joint_sources: self
                .joints
                .iter()
                .map(|joint| (joint.spec.bone_id.clone(), joint.source.clone()))
                .collect(),
            sampled_ms: sampled.sampled_ms,
            direction: sampled.direction,
            base_camera_yaw_rad,
            camera_yaw_rad: frame.frame.camera.yaw_rad,
            resolved_clip,
            variant_basis: pose.variant_basis.clone(),
            progress: pose.progress,
            parameters: self.parameters(pose, values)?,
            active_position_morphs: BTreeMap::new(),
            view_azimuth_deg,
            view_uncovered,
        };
        Ok(Evaluation {
            bundle: &sim.bundle,
            frame,
            observation,
        })
    }
}
