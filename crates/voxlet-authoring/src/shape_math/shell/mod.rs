//! An internal reference surface in the unposed part's coordinates. A fitted
//! ellipsoid does not replace source geometry or identify semantic body parts.
mod fit;
mod residuals;
pub(super) mod sphere;
use super::source::vec;
pub(super) use fit::estimate;
use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};

fn identity() -> [f64; 4] {
    [0., 0., 0., 1.]
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Ellipsoid {
    pub center: [f64; 3],
    pub radii: [f64; 3],
    /// Principal frame, local axes to part coordinates.
    #[serde(default = "identity")]
    pub rotation_xyzw: [f64; 4],
}

#[derive(Clone, Copy)]
pub(super) struct Shell {
    pub center: DVec3,
    pub stretch: DMat3,
    pub inverse: DMat3,
}

impl Ellipsoid {
    pub(super) fn prepare(&self) -> Result<Shell, String> {
        let center = vec(self.center)?;
        let r = vec(self.radii)?;
        let q = DQuat::from_array(self.rotation_xyzw);
        if !q.is_finite()
            || (q.length() - 1.).abs() > 1e-5
            || r.min_element() <= 0.
            || !r.as_vec3().is_finite()
            || r.min_element() as f32 <= 0.
            || r.max_element() / r.min_element() > 1e8
        {
            return Err("shell requires positive representable radii, well-conditioned axes and a unit xyzw quaternion".into());
        }
        let frame = DMat3::from_quat(q.normalize());
        // Positive symmetric stretch. Ordering or reversing equivalent
        // principal axes cannot change a ray or its rotation axis.
        let stretch = frame * DMat3::from_diagonal(r) * frame.transpose();
        let inverse = frame * DMat3::from_diagonal(r.recip()) * frame.transpose();
        Ok(Shell {
            center,
            stretch,
            inverse,
        })
    }
}

impl Shell {
    /// Radius of the ray and its unconstrained derivative with respect to d.
    pub fn radial(&self, d: DVec3) -> (f64, DVec3) {
        let v = self.inverse * d;
        let r = v.length().recip();
        (r, -(self.inverse.transpose() * v) * r.powi(3))
    }

    /// Extent for orthographic projection. This differs from the radius
    /// unless the view axis happens to be a principal axis.
    pub fn support(&self, axis: DVec3) -> f64 {
        (self.stretch.transpose() * axis).length()
    }
}
