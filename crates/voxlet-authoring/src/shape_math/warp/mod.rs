//! Constrained deformation of a fixed planar mesh in original canvas pixels.
//! The solver never advances playback or writes a source document.
mod alignment;
mod contact;
pub use contact::{Contact, ContactPolicy};
mod drawing;
mod geometry;
mod raster;
pub(super) use raster::Ink;
mod solver;

use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use voxlet_compiler::entity::Document;

pub use alignment::{Alignment, ComponentFit};
pub use drawing::{Drawing, DrawingProposal};
pub use geometry::Deformation;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weighting {
    Uniform,
    /// Signed finite-element weights. Only for harmonic deformation.
    Cotangent,
    #[default]
    PositiveCotangent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub positions: Vec<[f32; 2]>,
    pub triangles: Vec<[usize; 3]>,
    pub handles: Vec<Handle>,
    /// The original image registration, preserved when transferring a projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_canvas: Option<[u32; 2]>,
    #[serde(default)]
    pub alignment: Alignment,
    #[serde(default)]
    pub weighting: Weighting,
    /// Relative stiffness per triangle, applied before summing edge weights.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stiffness: Vec<f32>,
    #[serde(default)]
    pub anchors: Vec<Anchor>,
    /// Zero requests the aligned harmonic solution only.
    #[serde(default)]
    pub arap_steps: u8,
    /// Check local face orientation along linear paths, not inter-face collisions.
    #[serde(default)]
    pub require_linear_orientation: bool,
    /// Include non-incident vertex/edge contacts during the linear path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear_contact: Option<ContactPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<Drawing>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handle {
    pub vertex: usize,
    pub target: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub id: String,
    pub source: [f32; 2],
}

#[derive(Debug, Serialize)]
pub struct Attachment {
    pub id: String,
    pub triangle: usize,
    pub barycentric: [f64; 3],
    pub position: [f64; 2],
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub positions: Vec<[f32; 2]>,
    pub anchors: Vec<Attachment>,
    pub deformation: Vec<Deformation>,
    /// Vertex to connected component. IDs follow the first vertex in each component.
    pub components: Vec<usize>,
    /// Actual global fit for each component, in component ID order.
    pub component_fits: Vec<ComponentFit>,
    pub weighting: Weighting,
    pub regularized_edges: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linear_contact: Option<Contact>,
    pub linear_solver_steps: usize,
    pub last_linear_residual: f64,
    pub last_pose_update: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drawing: Option<DrawingProposal>,
}

fn point([x, y]: [f32; 2]) -> DVec2 {
    DVec2::new(f64::from(x), f64::from(y))
}

pub(super) fn inside(p: DVec2, size: [u32; 2]) -> bool {
    (0.0..=size[0] as f64).contains(&p.x) && (0.0..=size[1] as f64).contains(&p.y)
}

// Inverse projection must use the exact same boundary and interpolation rules
// as a later drawing trial, including shared-edge ownership.
pub(super) fn weights(face: [DVec2; 3], point: DVec2) -> Option<[f64; 3]> {
    geometry::weights(face, point)
}

pub(super) fn interpolate(face: [DVec2; 3], weights: [f64; 3]) -> DVec2 {
    geometry::interpolate(face, weights)
}

fn check_canvas(vertices: &[DVec2], canvas: Option<[u32; 2]>, stage: &str) -> Result<(), String> {
    if let Some(size) = canvas {
        if size.contains(&0) {
            return Err("warp registered canvas needs nonzero width and height".into());
        }
        if let Some(i) = vertices.iter().position(|&p| !inside(p, size)) {
            return Err(format!("warp {stage} vertex {i} outside registered canvas"));
        }
    }
    Ok(())
}

pub fn solve(input: &Request) -> Result<Output, String> {
    if input.drawing.is_some() {
        return Err("warp drawing requires the source document".into());
    }
    deform(input)
}

pub fn solve_document(input: &Request, doc: &Document) -> Result<Output, String> {
    let mut result = deform(input)?;
    if let Some(drawing) = &input.drawing {
        result.drawing = Some(drawing.propose(doc, input, &result)?);
    }
    Ok(result)
}

fn deform(input: &Request) -> Result<Output, String> {
    let n = input.positions.len();
    if !(3..=8192).contains(&n)
        || !(1..=16384).contains(&input.triangles.len())
        || !(1..=n).contains(&input.handles.len())
        || input.anchors.len() > 2048
        || input.arap_steps > 16
    {
        return Err("warp needs 3..8192 vertices, 1..16384 triangles, 1..N handles, at most 2048 anchors and 16 ARAP steps".into());
    }
    let source: Vec<_> = input.positions.iter().copied().map(point).collect();
    check_canvas(&source, input.registered_canvas, "source")?;
    if input.weighting == Weighting::Cotangent && input.arap_steps > 0 {
        return Err("signed cotangent weights require arap_steps=0; use positive_cotangent for rotation fitting".into());
    }
    let (edges, regularized_edges) =
        geometry::validate(&source, &input.triangles, &input.stiffness, input.weighting)?;
    let solution = solver::solve(input, &source, &edges)?;
    // Report and rasterize the exact f32 positions being handed to the caller.
    let positions: Vec<_> = solution
        .positions
        .iter()
        .map(|p| [p.x as f32, p.y as f32])
        .collect();
    let target: Vec<_> = positions.iter().copied().map(point).collect();
    check_canvas(&target, input.registered_canvas, "target")?;
    let deformation = geometry::measure(input, &source, &target)?;
    let linear_contact =
        contact::evaluate(input.linear_contact, &deformation, &source, &target, &edges)?;

    let mut ids = BTreeSet::new();
    let mut anchors = Vec::with_capacity(input.anchors.len());
    for a in &input.anchors {
        let p = point(a.source);
        if a.id.trim().is_empty() || !ids.insert(&a.id) || !p.is_finite() {
            return Err("warp anchors must be finite with unique nonempty IDs".into());
        }
        let (triangle, barycentric) = input
            .triangles
            .iter()
            .enumerate()
            .find_map(|(i, t)| geometry::weights(t.map(|v| source[v]), p).map(|w| (i, w)))
            .ok_or_else(|| format!("warp anchor '{}' lies outside the mesh or in a hole", a.id))?;
        let position =
            geometry::interpolate(input.triangles[triangle].map(|v| target[v]), barycentric);
        anchors.push(Attachment {
            id: a.id.clone(),
            triangle,
            barycentric,
            position: position.to_array(),
        });
    }
    Ok(Output {
        positions,
        anchors,
        deformation,
        components: solution.components,
        component_fits: solution.fits,
        linear_contact,
        weighting: input.weighting,
        regularized_edges,
        linear_solver_steps: solution.steps,
        last_linear_residual: solution.residual,
        last_pose_update: solution.update,
        drawing: None,
    })
}

pub fn example() -> Request {
    Request {
        registered_canvas: None,
        alignment: Alignment::Rigid,
        weighting: Weighting::PositiveCotangent,
        positions: vec![[2., 4.], [18., 2.], [26., 12.], [6., 16.], [12., 8.]],
        triangles: vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]],
        stiffness: vec![4., 1., 1., 4.],
        handles: vec![
            Handle {
                vertex: 0,
                target: [2., 4.],
            },
            Handle {
                vertex: 2,
                target: [26., 17.],
            },
            Handle {
                vertex: 3,
                target: [6., 16.],
            },
        ],
        anchors: vec![Anchor {
            id: "mark".into(),
            source: [15., 8.],
        }],
        arap_steps: 4,
        require_linear_orientation: true,
        linear_contact: Some(ContactPolicy::Report),
        drawing: None,
    }
}
