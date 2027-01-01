//! Independent meshes registered in one pixel canvas. Measure free
//! endpoints after their own mesh deforms, then join the requested seams.
mod bind;
mod components;
mod follow;
mod layer;
mod solve;
#[cfg(test)]
mod tests;

use super::{one, pose};
use crate::shape_math::warp;
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_compiler::entity::Document;

pub use follow::{Follow, FollowReport};
pub use layer::{Layer, LayerReport};

/// Registered source action at the requested reference time and current
/// candidate projection. The scene owns camera, frame and visibility checks.
pub(super) type Projection<'a> = dyn Fn(&str, u32) -> Result<([f64; 2], [f64; 2]), String> + 'a;
pub(super) type LayerProjection<'a> =
    dyn Fn(&str, u32, &warp::Drawing) -> Result<(pose::LayerMap, pose::LayerMap), String> + 'a;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub canvas: String,
    pub size: [u32; 2],
    pub pieces: Vec<Piece>,
    #[serde(default)]
    pub seams: Vec<Seam>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub id: String,
    /// Anchor IDs identify measurements across the whole coordination request.
    /// Existing handle targets are the initial positions for the controls.
    pub mesh: warp::Request,
    /// With a layer, all source positions and controls are in projected pixels.
    /// Only a drawing proposal maps the solved mesh back into the original art.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<Layer>,
    /// Transport selected handles from known projected landmarks before controls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follow: Vec<Follow>,
    #[serde(default)]
    pub controls: Vec<Control>,
}

/// Applied in list order. Each control rotates first, then translates, with
/// both angle and displacement multiplied by the product of the named inputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub vertices: Vec<usize>,
    /// Repetition expresses a power, e.g. ["a", "a", "b"] is a² b.
    pub factors: Vec<String>,
    #[serde(default)]
    pub translate: [f64; 2],
    /// Clockwise in a canvas with Y pointing down.
    #[serde(default)]
    pub rotate_deg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seam {
    pub id: String,
    pub points: Vec<Pin>,
    /// 1 welds the vertices. 0 measures the independent positions without pinning.
    #[serde(default = "one")]
    pub strength: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub piece: String,
    pub vertex: usize,
    /// Influence on the common position. A zero-weight vertex follows it.
    #[serde(default = "one")]
    pub weight: f64,
}

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub canvas: String,
    /// Original mesh options and solved handles, indexed by piece ID.
    /// Only requests with a drawing are eligible for a shape trial.
    pub warps: BTreeMap<String, warp::Request>,
    /// Source identity and loop linkage, also for unchanged drawings.
    pub drawings: BTreeMap<String, DrawingScope>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layer_maps: BTreeMap<String, LayerReport>,
    pub unchanged: Vec<String>,
    pub seams: Vec<Residual>,
    pub pieces: BTreeMap<String, PieceReport>,
}

#[derive(Debug, Serialize)]
pub(super) struct Diagnostics {
    pub anchors: Vec<[f64; 2]>,
    pub seams: Vec<Residual>,
    pub pieces: BTreeMap<String, PieceReport>,
}

#[derive(Debug, Serialize)]
pub struct PieceReport {
    #[serde(flatten)]
    pub solved: StageReport,
    /// Independent pass used to locate a free seam point before the join.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independent: Option<StageReport>,
    /// Measured before the optional control and seam corrections.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub follow: Vec<FollowReport>,
}

#[derive(Debug, Serialize)]
pub struct StageReport {
    pub worst_linear_triangle: Triangle,
    /// None means the optional swept contact test was not requested.
    pub linear_contact: Option<warp::Contact>,
    /// Actual global fits, in the component order returned by warp.
    pub component_alignments: Vec<warp::Alignment>,
    #[serde(skip)]
    free_branch: String,
}

#[derive(Debug, Serialize)]
pub struct Triangle {
    pub triangle: usize,
    /// Minimum signed area ratio along straight rest-to-target vertex paths.
    pub area_ratio: f64,
    pub t: f64,
    /// Endpoint measurements of that same triangle.
    pub final_area_ratio: f64,
    pub final_stretch: [f64; 2],
}

impl PieceReport {
    /// One entry per piece in stable map order. Pinned components are reported,
    /// but their fit cannot move a vertex and must not split a local model.
    pub(super) fn append_branch(&self, out: &mut Vec<String>) {
        let before = self
            .independent
            .as_ref()
            .map_or("-", |s| s.free_branch.as_str());
        out.push(format!("{before}|{}", self.solved.free_branch));
    }

    pub(super) fn warning(&self) -> bool {
        // Keep the threshold consistent with warp's orientation guard.
        let flagged = |r: &StageReport| {
            r.worst_linear_triangle.area_ratio <= 1e-10
                || !matches!(&r.linear_contact, None | Some(warp::Contact::Clear))
        };
        flagged(&self.solved) || self.independent.as_ref().is_some_and(flagged)
    }
}

#[derive(Debug, Serialize)]
pub struct DrawingScope {
    #[serde(flatten)]
    pub source: warp::Drawing,
    /// A loop's last beat samples the first one.
    pub sampled_beat: usize,
    /// One ordinary beat or both keys of a loop boundary.
    pub linked_beats: Vec<usize>,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Residual {
    pub id: String,
    /// Diameter of the requested handles and independently solved free points.
    pub pre_join_gap_px: f64,
    /// Largest change from a request to its own solved endpoint, including rounding.
    pub max_adjustment_px: f64,
    /// Diameter of the seam in the actual f32 output of the warp solvers.
    pub max_gap_px: f64,
}

#[derive(Debug)]
pub(super) struct Prepared {
    canvas: String,
    axis_count: usize,
    used: Vec<String>,
    pieces: Vec<BoundPiece>,
    seams: Vec<BoundSeam>,
    drawing_keys: Vec<(String, String)>,
    work: u64,
    drawing_work: u64,
}

#[derive(Debug)]
struct BoundPiece {
    id: String,
    mesh: warp::Request,
    layer: Option<Layer>,
    follow: Vec<Follow>,
    controls: Vec<Transform>,
    component_sizes: Vec<usize>,
    independent: Option<Independent>,
}

#[derive(Debug)]
struct Independent {
    handles: Vec<warp::Handle>,
    free_points: Vec<usize>,
}

#[derive(Debug)]
struct Transform {
    vertices: Vec<usize>,
    factors: Vec<usize>,
    translate: DVec2,
    pivot: DVec2,
    rotate_deg: f64,
}

#[derive(Debug)]
struct BoundSeam {
    id: String,
    points: Vec<Endpoint>,
    strength: f64,
}

#[derive(Debug)]
struct Endpoint {
    piece: usize,
    vertex: usize,
    influence: f64,
}

pub(super) fn prepare(
    group: &Group,
    axes: &[String],
    doc: Option<&Document>,
) -> Result<Prepared, String> {
    bind::prepare(group, axes, doc)
}

impl Prepared {
    pub(super) fn ids(&self) -> Vec<String> {
        self.pieces
            .iter()
            .flat_map(|p| p.mesh.anchors.iter().map(|a| a.id.clone()))
            .collect()
    }

    pub(super) fn used(&self) -> Vec<String> {
        self.used.clone()
    }

    pub(super) fn work(&self) -> u64 {
        self.work
    }

    pub(super) fn component_count(&self) -> usize {
        self.pieces
            .iter()
            .map(|p| p.component_sizes.len() * (1 + usize::from(p.independent.is_some())))
            .sum()
    }

    pub(super) fn drawing_work(&self) -> u64 {
        self.drawing_work
    }

    pub(super) fn drawing_keys(&self) -> Vec<(String, String)> {
        self.drawing_keys.clone()
    }

    pub(super) fn diagnostics(
        &self,
        values: &[f32],
        projection: &Projection<'_>,
    ) -> Result<Diagnostics, String> {
        self.solve(values, projection, None, None)
    }

    pub(super) fn proposal(
        &self,
        values: &[f32],
        doc: Option<&Document>,
        projection: &Projection<'_>,
        layer_projection: &LayerProjection<'_>,
    ) -> Result<Proposal, String> {
        let mut proposal = Proposal {
            canvas: self.canvas.clone(),
            warps: BTreeMap::new(),
            drawings: BTreeMap::new(),
            layer_maps: BTreeMap::new(),
            unchanged: Vec::new(),
            seams: Vec::new(),
            pieces: BTreeMap::new(),
        };
        let report = self.solve(
            values,
            projection,
            doc,
            Some((&mut proposal, layer_projection)),
        )?;
        proposal.seams = report.seams;
        proposal.pieces = report.pieces;
        Ok(proposal)
    }
}
