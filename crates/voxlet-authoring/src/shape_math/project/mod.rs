//! Transport confirmed material correspondences between two registered views.
//! A silhouette extremum need not follow any one material point.
mod bindings;
mod tangent;

use super::{multiview::Projection, warp};
use crate::calibration::FrozenCamera;
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use bindings::{Binding, Issue, Kind, Report};
pub use tangent::TangentBasis;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub source_camera: FrozenCamera,
    pub target_camera: FrozenCamera,
    /// Fixed vertices may be supplied here. Projected handles are appended.
    pub mesh: warp::Request,
    pub bindings: Vec<Binding>,
    #[serde(default)]
    pub joints: Vec<Joint>,
    #[serde(default = "keep")]
    pub preserve_residual: bool,
    /// Optional Euclidean source registration tolerance in original pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_residual_px: Option<f64>,
    /// Largest permitted tangent magnification in pixels. Defaults to 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tangent_gain: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_transported_residual_px: Option<f64>,
}

fn keep() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub id: String,
    pub source: Rigid,
    pub target: Rigid,
}

/// Absolute joint-to-world transform, composed ancestors included.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rigid {
    pub rotation_xyzw: [f64; 4],
    pub translation: [f64; 3],
}

impl Rigid {
    fn validate(&self) -> Result<(), String> {
        let q = DQuat::from_array(self.rotation_xyzw);
        if !q.is_finite()
            || (q.length() - 1.).abs() > 1e-5
            || !DVec3::from(self.translation).is_finite()
        {
            return Err(
                "project joint expects a unit xyzw quaternion and finite translation".into(),
            );
        }
        Ok(())
    }

    fn direction(&self, v: DVec3) -> DVec3 {
        DQuat::from_array(self.rotation_xyzw).normalize() * v
    }

    fn world(&self, p: DVec3) -> DVec3 {
        self.direction(p) + DVec3::from(self.translation)
    }
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub reports: Vec<Report>,
    pub warp: Option<warp::Request>,
    pub solution: Option<warp::Output>,
    pub warp_error: Option<String>,
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 128 && !id.chars().any(char::is_control)
}

struct Context<'a> {
    input: &'a Request,
    source: Projection,
    target: Projection,
    joints: BTreeMap<&'a str, &'a Joint>,
    duplicate_ids: BTreeSet<&'a str>,
    duplicate_vertices: BTreeSet<usize>,
    fixed: BTreeSet<usize>,
}

impl<'a> Context<'a> {
    fn new(input: &'a Request) -> Result<Self, String> {
        if input.mesh.drawing.is_some() {
            return Err("project takes a geometric mesh; attach drawing to the returned warp request separately".into());
        }
        if input.source_camera.size != input.target_camera.size {
            return Err("project requires both cameras registered to the same canvas size".into());
        }
        if input
            .mesh
            .registered_canvas
            .is_some_and(|size| size != input.source_camera.size)
        {
            return Err("project mesh registration differs from the camera canvas".into());
        }
        for (name, value) in [
            ("max_residual_px", input.max_residual_px),
            ("max_tangent_gain", input.max_tangent_gain),
            (
                "max_transported_residual_px",
                input.max_transported_residual_px,
            ),
        ] {
            if value.is_some_and(|r| !r.is_finite() || r < 0.) {
                return Err(format!("project {name} must be finite and nonnegative"));
            }
        }
        if input.bindings.is_empty()
            || input.bindings.len() > 8192
            || input.joints.len() > 8192
            || input.mesh.positions.len() > 8192
            || input.mesh.handles.len() > 8192
            || input.mesh.triangles.len() > 16384
            || input.mesh.stiffness.len() > 16384
            || input.mesh.anchors.len() > 2048
        {
            return Err("project needs 1..8192 bindings and a mesh within warp budgets".into());
        }
        let mut joints = BTreeMap::new();
        for joint in &input.joints {
            if !valid_id(&joint.id) || joints.insert(joint.id.as_str(), joint).is_some() {
                return Err("project requires distinct nonempty joint IDs".into());
            }
            joint.source.validate()?;
            joint.target.validate()?;
        }
        let mut ids = BTreeSet::new();
        let mut vertices = BTreeSet::new();
        let mut duplicate_ids = BTreeSet::new();
        let mut duplicate_vertices = BTreeSet::new();
        for binding in &input.bindings {
            if !valid_id(&binding.id) {
                return Err(
                    "project requires nonempty material point IDs of at most 128 bytes".into(),
                );
            }
            if !ids.insert(binding.id.as_str()) {
                duplicate_ids.insert(binding.id.as_str());
            }
            if !vertices.insert(binding.vertex) {
                duplicate_vertices.insert(binding.vertex);
            }
        }
        Ok(Self {
            input,
            source: Projection::new(&input.source_camera)?,
            target: Projection::new(&input.target_camera)?,
            joints,
            duplicate_ids,
            duplicate_vertices,
            fixed: input.mesh.handles.iter().map(|h| h.vertex).collect(),
        })
    }
}

pub fn solve(input: &Request) -> Result<Output, String> {
    let context = Context::new(input)?;
    let reports = input
        .bindings
        .iter()
        .map(|binding| context.report(binding))
        .collect::<Result<Vec<_>, _>>()?;
    let mut output = Output {
        reports,
        warp: None,
        solution: None,
        warp_error: None,
    };
    // Never drop an unobserved or contradictory handle to get a plausible shape.
    if output.reports.iter().any(|r| !r.issues.is_empty()) {
        return Ok(output);
    }
    let mut mesh = input.mesh.clone();
    mesh.registered_canvas = Some(input.source_camera.size);
    for r in &output.reports {
        mesh.handles.push(warp::Handle {
            vertex: r.vertex,
            target: r.handle_px.ok_or("missing projected handle")?,
        });
    }
    match warp::solve(&mesh) {
        Ok(solution) => {
            output.warp = Some(mesh);
            output.solution = Some(solution);
        }
        Err(e) => output.warp_error = Some(e),
    }
    Ok(output)
}

pub fn example() -> Request {
    let camera = FrozenCamera {
        target: [0.; 3],
        yaw_deg: 0.,
        pitch_deg: 0.,
        ortho_height: 64.,
        size: [256, 256],
        parallax: 0.,
        pixel_snap: false,
    };
    let rigid = |z| Rigid {
        rotation_xyzw: [0., 0., 0., 1.],
        translation: [0., 0., z],
    };
    Request {
        source_camera: camera.clone(),
        target_camera: FrozenCamera {
            yaw_deg: 30.,
            ..camera
        },
        mesh: warp::Request {
            registered_canvas: None,
            weighting: warp::Weighting::PositiveCotangent,
            alignment: warp::Alignment::Rigid,
            positions: vec![[110., 100.], [146., 120.], [110., 145.]],
            triangles: vec![[0, 1, 2]],
            handles: vec![
                warp::Handle {
                    vertex: 0,
                    target: [110., 100.],
                },
                warp::Handle {
                    vertex: 2,
                    target: [110., 145.],
                },
            ],
            anchors: vec![warp::Anchor {
                id: "mark".into(),
                source: [125., 120.],
            }],
            stiffness: vec![],
            arap_steps: 0,
            require_linear_orientation: true,
            linear_contact: Some(warp::ContactPolicy::Report),
            drawing: None,
        },
        bindings: vec![Binding {
            id: "pin".into(),
            kind: Kind::Material,
            vertex: 1,
            point: Some([4., 4., 2.]),
            target_point: None,
            joint: Some("segment".into()),
            source_visible: Some(true),
            target_visible: Some(true),
            tangent_basis: None,
            offset_px: [0., 1.],
        }],
        joints: vec![Joint {
            id: "segment".into(),
            source: rigid(0.),
            target: rigid(1.),
        }],
        preserve_residual: true,
        max_residual_px: Some(3.),
        max_tangent_gain: Some(4.),
        max_transported_residual_px: Some(6.),
    }
}
