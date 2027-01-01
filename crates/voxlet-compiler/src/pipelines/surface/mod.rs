//! Portable oriented-particle construction. Coordinates are part-local, Z up.
//! Generation, addressing and material edits never require triangles or a volume.
mod brush;
pub use brush::{Effect, Region, Stroke};
mod detail;
mod generate;
mod neighborhood;
pub use neighborhood::Neighbor;
mod sculpt;
pub use sculpt::{Midpoint, Tool};
mod selection;
pub use selection::PointSelection;
mod split;
pub use split::SurfaceSplit;
pub mod probes;
mod rig;
mod shapes;
pub use shapes::{MorphCompileReport, MorphPointAddress, MorphPointDelta, MorphTargetSpec};
mod skin;
pub use skin::JointBinding;

use crate::media::storage::check_id;
use glam::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceModel {
    pub spacing: f32,
    pub nodes: BTreeMap<String, Node>,
    #[serde(default)]
    pub double_sided: bool,
    /// Optional sparse local-space morph targets keyed by target name (I1).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub morph_targets: BTreeMap<String, MorphTargetSpec>,
    /// Optional discrete named material palette for step-held material switching (J3).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, Material>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    #[serde(default)]
    pub offset: [f32; 3],
    #[serde(default)]
    pub axis: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "JointBinding::is_rigid")]
    pub binding: JointBinding,
    #[serde(default)]
    pub anchors: BTreeMap<String, [f32; 3]>,
    #[serde(default)]
    pub patches: BTreeMap<String, Patch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    #[serde(default)]
    pub center: [f32; 3],
    /// Extrinsic rotations around local X, Y, then Z.
    #[serde(default)]
    pub rotation_deg: [f32; 3],
    pub material: Material,
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<Stroke>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub rgb: [u8; 3],
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub emissive: f32,
}
fn default_roughness() -> f32 {
    0.65
}

impl Material {
    pub fn validate(self) -> Result<(), String> {
        if [self.metallic, self.roughness, self.emissive]
            .into_iter()
            .all(|v| (0.0..=1.0).contains(&v))
        {
            Ok(())
        } else {
            Err("surface material channels must lie in [0, 1]".into())
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Plane {
        size: [f32; 2],
    },
    Box {
        size: [f32; 3],
    },
    Cylinder {
        radius: f32,
        height: f32,
    },
    /// Radius, axial position, in order. Ascending segments face outwards.
    Revolve {
        profile: Vec<[f32; 2]>,
    },
    Points {
        points: BTreeMap<String, OrientedPoint>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrientedPoint {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub radius: f32,
    #[serde(default)]
    pub material: Option<Material>,
}

/// A patch ordinal resolves through the accompanying patch table. UVs remain in
/// the source domain even when the points are reshuffled for progressive rendering.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Address {
    pub patch: u32,
    pub section: u32,
    pub uv: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartMap {
    pub surfel_id: Option<String>,
    pub patches: Vec<String>,
    pub points: Vec<Address>,
    /// Raw point names in source section order, including erased points.
    /// Generated patches are addressed by section/UV and need no extra table.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub point_ids: BTreeMap<String, Vec<String>>,
    pub anchors: BTreeMap<String, [f32; 3]>,
    pub rest_origin: [f32; 3],
}

impl PartMap {
    pub(crate) fn same_addresses(&self, other: &Self) -> bool {
        self.surfel_id == other.surfel_id
            && self.patches == other.patches
            && self.point_ids == other.point_ids
            && self.rest_origin.map(f32::to_bits) == other.rest_origin.map(f32::to_bits)
            && self.anchors.len() == other.anchors.len()
            && self
                .anchors
                .iter()
                .zip(&other.anchors)
                .all(|((k, a), (l, b))| k == l && a.map(f32::to_bits) == b.map(f32::to_bits))
            && self.points.len() == other.points.len()
            && self.points.iter().zip(&other.points).all(|(a, b)| {
                a.patch == b.patch
                    && a.section == b.section
                    && a.uv.map(f32::to_bits) == b.uv.map(f32::to_bits)
            })
    }

    pub fn point_id(&self, address: &Address) -> Option<&str> {
        let patch = self.patches.get(address.patch as usize)?;
        self.point_ids
            .get(patch)?
            .get(address.section as usize)
            .map(String::as_str)
    }
}

impl Patch {
    pub fn rotation(&self) -> Quat {
        let [x, y, z] = self.rotation_deg.map(f32::to_radians);
        Quat::from_euler(EulerRot::ZYX, z, y, x)
    }
}

fn finite(value: [f32; 3]) -> Result<Vec3, String> {
    let v = Vec3::from(value);
    if v.is_finite() {
        Ok(v)
    } else {
        Err("expected a finite vector".into())
    }
}

fn unit(value: [f32; 3]) -> Result<Vec3, String> {
    finite(value)?
        .try_normalize()
        .ok_or_else(|| "expected a nonzero axis or normal".into())
}

fn positive(value: f32) -> Result<f32, String> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err("expected a positive finite dimension".into())
    }
}

impl Node {
    /// Includes erased points, which remain addressable in the source.
    pub fn source_point_counts(&self) -> BTreeMap<&str, usize> {
        self.patches
            .iter()
            .filter_map(|(name, patch)| match &patch.shape {
                Shape::Points { points } => Some((name.as_str(), points.len())),
                _ => None,
            })
            .collect()
    }

    pub fn axis(&self) -> Result<Vec3, String> {
        unit(self.axis.ok_or("animated part requires a hinge axis")?)
    }

    fn validate(&self) -> Result<(), String> {
        finite(self.offset)?;
        if self.axis.is_some() {
            self.axis()?;
        }
        for (name, anchor) in &self.anchors {
            check_id(name).map_err(|e| e.to_string())?;
            finite(*anchor)?;
        }
        Ok(())
    }
}

pub(super) fn run_job(
    ctx: &super::PipelineJobContext<'_>,
) -> Result<super::PipelineJobOutput, String> {
    use super::{resolve_job_path, PipelineJobOutput};
    use crate::entity::{load_document, Representation};
    use crate::validator::validate_world_bundle;
    let start = std::time::Instant::now();
    let src = resolve_job_path(
        ctx.base_dir,
        ctx.job["src"].as_str().ok_or("surface missing src")?,
    );
    let key = ctx.job["representation"]
        .as_str()
        .ok_or("surface missing representation")?;
    let doc = load_document(&src)
        .map_err(|e| e.to_string())?
        .ok_or("expected an editable entity source")?;
    if !matches!(
        doc.representations.get(key),
        Some(Representation::Surface(_))
    ) {
        return Err(format!("{key} is not an oriented particle model"));
    }
    let dissect_ms = start.elapsed().as_secs_f64() * 1000.;
    let start = std::time::Instant::now();
    let bundle = doc.compile(key)?.bundle;
    let report = validate_world_bundle(&bundle, ctx.limits);
    if !report.is_valid() {
        return Err(report.errors.join(", "));
    }
    let count = bundle.surfels.iter().map(|s| s.point_count()).sum();
    Ok(PipelineJobOutput {
        dissect_ms,
        compile_ms: start.elapsed().as_secs_f64() * 1000.,
        raw_input_bytes: std::fs::metadata(src).map_err(|e| e.to_string())?.len(),
        vxc_bytes: 0,
        frames: 1,
        active_voxels: 0,
        surfel_count: count,
        surfel_vram_bytes: bundle
            .surfels
            .iter()
            .map(|s| s.estimated_vram_bytes())
            .sum(),
        clip_count: bundle.rigs[0].clips.len(),
        representation: "surface".into(),
        occupancy_pct: 0.,
        resolution: format!("{count} oriented particles"),
        pre_encoded_vxc: false,
        bundle,
    })
}
