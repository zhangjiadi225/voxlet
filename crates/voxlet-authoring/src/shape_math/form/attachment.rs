//! A local contact can translate with the design while the surrounding
//! material changes scale. All distances are in the registered 3D frame.
use super::{Axis, Binding, Position, Request};
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub center: [f64; 3],
    pub inner: f64,
    pub outer: f64,
}

struct Contact {
    center: DVec3,
    delta: DVec3,
    inner: f64,
    outer: f64,
}

pub(super) struct Design {
    pub axis: Axis,
    contact: Option<Contact>,
}

pub(super) struct Sample {
    pub point: DVec3,
    pub jacobian: DMat3,
    pub weight: f64,
}

impl Design {
    pub fn new(request: &Request) -> Result<Self, String> {
        let axis = Axis::new(&request.stations)?;
        let contact = if let Some(spec) = &request.attachment {
            if matches!(
                &request.target,
                Some(Binding::Drawing(_) | Binding::Coverage(_))
            ) || request
                .landmarks
                .iter()
                .any(|l| matches!(l.point, Position::Plane(_)))
            {
                return Err(
                    "form attachment requires 3D landmarks and a surface or no target".into(),
                );
            }
            let center = DVec3::from(spec.center);
            if !center.is_finite()
                || !(spec.inner >= 0. && spec.inner < spec.outer && spec.outer.is_finite())
            {
                return Err(
                    "form attachment requires a finite center and 0 <= inner < outer".into(),
                );
            }
            let delta = axis.slice(center.y)?.map(center)?.0 - center;
            if !delta.is_finite() {
                return Err("form attachment displacement exceeds precision".into());
            }
            Some(Contact {
                center,
                delta,
                inner: spec.inner,
                outer: spec.outer,
            })
        } else {
            None
        };
        Ok(Self { axis, contact })
    }

    pub fn map(&self, p: DVec3) -> Result<Sample, String> {
        let (point, jacobian) = self.axis.slice(p.y)?.map(p)?;
        let free = Sample {
            point,
            jacobian,
            weight: 1.,
        };
        let Some(c) = &self.contact else {
            return Ok(free);
        };
        let v = p - c.center;
        let r = v.length();
        if !r.is_finite() {
            return Err("form attachment distance exceeds precision".into());
        }
        if r >= c.outer {
            return Ok(free);
        }
        let fixed = p + c.delta;
        if !fixed.is_finite() {
            return Err("form attachment exceeds precision".into());
        }
        if r <= c.inner {
            return Ok(Sample {
                point: fixed,
                jacobian: DMat3::IDENTITY,
                weight: 0.,
            });
        }
        let length = c.outer - c.inner;
        let t = (r - c.inner) / length;
        let weight = t * t * (3. - 2. * t);
        let gradient = (v / r) * (6. * t * (1. - t) / length);
        let relative = point - fixed;
        // D(g+w(f-g)) = I+w(Df-I)+(f-g) grad(w)^T. The last term
        // affects normals and can reveal a fold inside a narrow transition.
        let jacobian = DMat3::IDENTITY
            + (jacobian - DMat3::IDENTITY) * weight
            + DMat3::from_cols(
                relative * gradient.x,
                relative * gradient.y,
                relative * gradient.z,
            );
        let point = fixed + relative * weight;
        let det = jacobian.determinant();
        if !point.is_finite() || !jacobian.is_finite() || !det.is_finite() || det <= 0. {
            return Err("form attachment folds or loses precision at a sample. Widen the transition or reduce the edit".into());
        }
        Ok(Sample {
            point,
            jacobian,
            weight,
        })
    }
}
