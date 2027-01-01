use super::{warp::inside, Context, TangentBasis};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Material,
    Contour,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub id: String,
    pub kind: Kind,
    pub vertex: usize,
    /// World coordinates, or a single joint's local coordinates when joint is present.
    pub point: Option<[f64; 3]>,
    /// Confirmed posed world coordinate of the same sample. Exclusive with joint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_point: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<String>,
    pub source_visible: Option<bool>,
    pub target_visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tangent_basis: Option<TangentBasis>,
    #[serde(default)]
    pub offset_px: [f64; 2],
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    DuplicateId,
    DuplicateVertex,
    VertexAlreadyConstrained,
    UnknownVertex,
    ContourRequiresNewCorrespondence,
    MissingPoint,
    MissingJoint,
    JointAndTargetConflict,
    SourceVisibilityUnknown,
    TargetVisibilityUnknown,
    SourceOccluded,
    TargetOccluded,
    SourceVertexOutside,
    SourceProjectionOutside,
    TargetProjectionOutside,
    SourceResidualExceeded,
    TangentRequiresResidual,
    MissingTargetTangents,
    UnexpectedTargetTangents,
    SourceTangentDegenerate,
    TargetTangentDegenerate,
    TangentTransferOverflow,
    TangentGainExceeded,
    TangentOrientationReversed,
    TransportedResidualExceeded,
    HandleOutside,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub id: String,
    pub vertex: usize,
    pub issues: Vec<Issue>,
    pub source_px: Option<[f64; 2]>,
    pub target_px: Option<[f64; 2]>,
    pub residual_px: Option<[f64; 2]>,
    pub tangent_gain: Option<f64>,
    pub tangent_reversed: Option<bool>,
    pub transported_residual_px: Option<[f64; 2]>,
    pub handle_px: Option<[f32; 2]>,
}

impl Context<'_> {
    pub(super) fn report(&self, b: &Binding) -> Result<Report, String> {
        use Issue::*;
        let mut report = Report {
            id: b.id.clone(),
            vertex: b.vertex,
            issues: Vec::new(),
            source_px: None,
            target_px: None,
            residual_px: None,
            tangent_gain: None,
            tangent_reversed: None,
            transported_residual_px: None,
            handle_px: None,
        };
        let issues = &mut report.issues;
        if self.duplicate_ids.contains(b.id.as_str()) {
            issues.push(DuplicateId);
        }
        if self.duplicate_vertices.contains(&b.vertex) {
            issues.push(DuplicateVertex);
        }
        if self.fixed.contains(&b.vertex) {
            issues.push(VertexAlreadyConstrained);
        }
        if matches!(b.kind, Kind::Contour) {
            issues.push(ContourRequiresNewCorrespondence);
            return Ok(report);
        }
        match b.source_visible {
            None => issues.push(SourceVisibilityUnknown),
            Some(false) => issues.push(SourceOccluded),
            Some(true) => (),
        }
        match b.target_visible {
            None => issues.push(TargetVisibilityUnknown),
            Some(false) => issues.push(TargetOccluded),
            Some(true) => (),
        }
        let Some(&artwork) = self.input.mesh.positions.get(b.vertex) else {
            issues.push(UnknownVertex);
            return Ok(report);
        };
        let size = self.input.source_camera.size;
        let artwork = DVec2::from(artwork.map(f64::from));
        if !inside(artwork, size) {
            issues.push(SourceVertexOutside);
        }
        let Some(point) = b.point.map(DVec3::from) else {
            issues.push(MissingPoint);
            return Ok(report);
        };
        let (source, target, joint) = match (&b.joint, b.target_point) {
            (Some(_), Some(_)) => {
                issues.push(JointAndTargetConflict);
                return Ok(report);
            }
            (Some(id), None) => {
                let Some(&joint) = self.joints.get(id.as_str()) else {
                    issues.push(MissingJoint);
                    return Ok(report);
                };
                (
                    joint.source.world(point),
                    joint.target.world(point),
                    Some(joint),
                )
            }
            (None, posed) => (point, posed.map(DVec3::from).unwrap_or(point), None),
        };
        let from = self.source.project(source);
        let to = self.target.project(target);
        let delta = artwork - from;
        if !source.is_finite()
            || !target.is_finite()
            || !from.is_finite()
            || !to.is_finite()
            || !delta.is_finite()
            || !DVec2::from(b.offset_px).is_finite()
        {
            return Err(format!("{}: non-finite material point or projection", b.id));
        }
        report.source_px = Some(from.to_array());
        report.target_px = Some(to.to_array());
        report.residual_px = Some(delta.to_array());
        if !inside(from, size) {
            issues.push(SourceProjectionOutside);
        }
        if !inside(to, size) {
            issues.push(TargetProjectionOutside);
        }
        if self
            .input
            .max_residual_px
            .is_some_and(|max| delta.length() > max)
        {
            issues.push(SourceResidualExceeded);
        }
        let transported = if let Some(basis) = &b.tangent_basis {
            match basis.transport(self, joint, b.target_point.is_some(), delta) {
                Ok((v, gain, reversed)) => {
                    report.tangent_gain = Some(gain);
                    report.tangent_reversed = Some(reversed);
                    if reversed && !basis.allow_reversal {
                        issues.push(TangentOrientationReversed);
                    }
                    if gain > self.input.max_tangent_gain.unwrap_or(4.) {
                        issues.push(TangentGainExceeded);
                    }
                    v
                }
                Err(issue) => {
                    issues.push(issue);
                    return Ok(report);
                }
            }
        } else if self.input.preserve_residual {
            delta
        } else {
            DVec2::ZERO
        };
        report.transported_residual_px = Some(transported.to_array());
        if self
            .input
            .max_transported_residual_px
            .is_some_and(|limit| transported.length() > limit)
        {
            issues.push(TransportedResidualExceeded);
        }
        // Subtract projections first when preserving the same residual:
        // identity camera/pose should preserve a tiny source coordinate exactly.
        let handle = if self.input.preserve_residual && transported == delta {
            artwork + (to - from)
        } else {
            to + transported
        } + DVec2::from(b.offset_px);
        if !handle.is_finite() {
            return Err(format!("{}: non-finite projected handle", b.id));
        }
        if !inside(handle, size) || !inside(handle.as_vec2().as_dvec2(), size) {
            issues.push(HandleOutside);
        }
        if issues.is_empty() {
            report.handle_px = Some(handle.as_vec2().to_array());
        }
        Ok(report)
    }
}
