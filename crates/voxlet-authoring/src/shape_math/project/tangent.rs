//! Transport an artwork residual only when the author has confirmed two
//! corresponding material directions. The pixel offset is applied afterwards.
use super::{Context, Issue, Joint, Projection, Rigid};
use glam::{DMat2, DVec2, DVec3};
use serde::{Deserialize, Serialize};

type Axes = [[f64; 3]; 2];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TangentBasis {
    /// Material directions in the coordinate system of the point.
    pub source: Axes,
    /// Required only for a separately supplied target world point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Axes>,
    /// Only for an explicitly confirmed two-sided material.
    #[serde(default)]
    pub allow_reversal: bool,
}

fn projected(camera: &Projection, axes: Axes, joint: Option<&Rigid>) -> Option<(DMat2, f64)> {
    let axes = axes.map(DVec3::from);
    if axes.iter().any(|v| !v.is_finite()) {
        return None;
    }
    // A common scale preserves the relative lengths of the two material axes.
    let unit = axes[0].abs().max(axes[1].abs()).max_element();
    if unit == 0. {
        return None;
    }
    let [u, v] = axes.map(|v| {
        let v = v / unit;
        camera.project_vector(joint.map_or(v, |j| j.direction(v)))
    });
    // A foreshortened long vector can look as short as the other projected
    // vector. Also measure the determinant against one world unit in this camera.
    let unit_area = [DVec3::X, DVec3::Y, DVec3::Z]
        .into_iter()
        .map(|axis| camera.project_vector(axis).length_squared())
        .sum::<f64>()
        * 0.5;
    let scale = (u.length_squared() + v.length_squared()).max(unit_area);
    // The frozen camera axes have f32 precision. Reject an edge-on tangent
    // before inverting it, even if the roundoff leaves a nonzero determinant.
    (u.perp_dot(v).abs() > 8. * f32::EPSILON as f64 * scale).then(|| (DMat2::from_cols(u, v), unit))
}

impl TangentBasis {
    pub(super) fn transport(
        &self,
        context: &Context<'_>,
        joint: Option<&Joint>,
        has_target_point: bool,
        delta: DVec2,
    ) -> Result<(DVec2, f64, bool), Issue> {
        if !context.input.preserve_residual {
            return Err(Issue::TangentRequiresResidual);
        }
        let target = match (has_target_point, self.target) {
            (true, Some(axes)) => axes,
            (false, None) => self.source,
            (true, None) => return Err(Issue::MissingTargetTangents),
            (false, Some(_)) => return Err(Issue::UnexpectedTargetTangents),
        };
        let (a, source_unit) = projected(&context.source, self.source, joint.map(|j| &j.source))
            .ok_or(Issue::SourceTangentDegenerate)?;
        let (b, target_unit) = projected(&context.target, target, joint.map(|j| &j.target))
            .ok_or(Issue::TargetTangentDegenerate)?;
        if a == b && source_unit == target_unit {
            return Ok((delta, 1., false));
        }
        let ratio = target_unit / source_unit;
        let transfer = b * a.inverse() * ratio;
        let result = transfer * delta;
        // Largest singular value of a 2x2 map. A small current residual
        // can still be unreliable when another direction is seen edge-on.
        let (x, y) = (transfer.x_axis, transfer.y_axis);
        let gain = 0.5 * ((x.x + y.y).hypot(x.y - y.x) + (x.x - y.y).hypot(x.y + y.x));
        if ratio == 0. || !gain.is_finite() || gain == 0. || !result.is_finite() {
            return Err(Issue::TangentTransferOverflow);
        }
        let reversed = a.determinant().is_sign_negative() != b.determinant().is_sign_negative();
        Ok((result, gain, reversed))
    }
}
