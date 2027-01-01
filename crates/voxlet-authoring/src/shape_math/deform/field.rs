mod arc;
use super::{
    analytic,
    landmarks::{Control, Interpolant},
};
use crate::shape_math::shell::{Ellipsoid, Shell};
use crate::shape_math::{
    profile::outer,
    source::{unit, vec},
};
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub field: Field,
    #[serde(default)]
    pub mask: Mask,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Field {
    Translate {
        delta: [f64; 3],
    },
    Rotate {
        pivot: [f64; 3],
        axis: [f64; 3],
        degrees: f64,
    },
    /// Unit-determinant stretch for uniform weights.
    Stretch {
        pivot: [f64; 3],
        axis: [f64; 3],
        factor: f64,
    },
    /// Lift the tangent plane at pole onto one spherical cap. Retain relief relative to the plane.
    Drape {
        pole: [f64; 3],
        normal: [f64; 3],
        radius: f64,
    },
    /// Circular centerline with transported cross-sections. The field extends
    /// on both sides of the pivot, with a given turn per reference length.
    Bend {
        pivot: [f64; 3],
        axis: [f64; 3],
        toward: [f64; 3],
        length: f64,
        degrees: f64,
        #[serde(default)]
        preserve_volume: bool,
    },
    Axial {
        pivot: [f64; 3],
        axis: [f64; 3],
        length: f64,
        degrees: f64,
        #[serde(default = "one")]
        end_scale: f64,
    },
    Wave {
        origin: [f64; 3],
        axis: [f64; 3],
        direction: [f64; 3],
        amplitude: f64,
        wavelength: f64,
        cycles: f64,
        #[serde(default)]
        phase_deg: f64,
    },
    Orbit {
        shell: Ellipsoid,
        axis: [f64; 3],
        degrees: f64,
    },
    Refit {
        from: Ellipsoid,
        to: Ellipsoid,
    },
    Landmarks {
        controls: Vec<Control>,
        radius: f64,
    },
}

fn one() -> f64 {
    1.
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mask {
    Full {},
    Ramp { from: [f64; 3], to: [f64; 3] },
    Ellipsoid { center: [f64; 3], radii: [f64; 3] },
}

impl Default for Mask {
    fn default() -> Self {
        Self::Full {}
    }
}

enum Weight {
    Full,
    Ramp(DVec3, DVec3),
    Ellipsoid(DVec3, DVec3),
}

enum Map {
    Translate(DVec3),
    Rotate(DVec3, DVec3, f64),
    Stretch(DVec3, DVec3, f64),
    Drape(DVec3, DVec3, f64),
    Bend(analytic::Bend),
    Axial(analytic::Axial),
    Wave(super::wave::Wave),
    Orbit(Shell, DVec3, f64),
    Refit(Box<(Shell, Shell)>),
    Landmarks(Interpolant),
}

pub(super) struct Prepared {
    mask: Weight,
    field: Map,
}
impl Step {
    pub(super) fn cost(&self) -> usize {
        match &self.field {
            Field::Landmarks { controls, .. } => controls.len().max(1),
            _ => 1,
        }
    }
    pub(super) fn prepare(&self) -> Result<Prepared, String> {
        if matches!(
            &self.field,
            Field::Bend {
                preserve_volume: true,
                ..
            }
        ) && !matches!(self.mask, Mask::Full {})
        {
            return Err("preserve_volume requires a full bend mask; a varying mask changes the volume derivative".into());
        }
        let mask = match self.mask {
            Mask::Full {} => Weight::Full,
            Mask::Ramp { from, to } => {
                let a = vec(from)?;
                let d = vec(to)? - a;
                let m = d.length_squared();
                if !m.is_finite() || m <= 0. {
                    return Err("ramp needs two distinct endpoints".into());
                }
                Weight::Ramp(a, d / m)
            }
            Mask::Ellipsoid { center, radii } => {
                let r = vec(radii)?;
                if r.min_element() <= 0. || !r.recip().is_finite() {
                    return Err("expected positive mask radii".into());
                }
                Weight::Ellipsoid(vec(center)?, r.recip())
            }
        };
        let field = match &self.field {
            Field::Translate { delta } => Map::Translate(vec(*delta)?),
            Field::Rotate {
                pivot,
                axis,
                degrees,
            } => {
                if !degrees.is_finite() {
                    return Err("expected a finite angle".into());
                }
                Map::Rotate(vec(*pivot)?, unit(*axis)?, degrees.to_radians())
            }
            Field::Stretch {
                pivot,
                axis,
                factor,
            } => {
                if !factor.is_finite() || *factor <= 0. {
                    return Err("expected a positive stretch".into());
                }
                Map::Stretch(vec(*pivot)?, unit(*axis)?, factor.ln())
            }
            Field::Drape {
                pole,
                normal,
                radius,
            } => {
                if !radius.is_finite() || *radius <= 0. {
                    return Err("expected a positive curvature radius".into());
                }
                Map::Drape(vec(*pole)?, unit(*normal)?, *radius)
            }
            Field::Bend {
                pivot,
                axis,
                toward,
                length,
                degrees,
                preserve_volume,
            } => Map::Bend(analytic::Bend::new(
                *pivot,
                *axis,
                *toward,
                *length,
                *degrees,
                *preserve_volume,
            )?),
            Field::Axial {
                pivot,
                axis,
                length,
                degrees,
                end_scale,
            } => Map::Axial(analytic::Axial::new(
                *pivot, *axis, *length, *degrees, *end_scale,
            )?),
            Field::Wave {
                origin,
                axis,
                direction,
                amplitude,
                wavelength,
                cycles,
                phase_deg,
            } => Map::Wave(super::wave::Wave::new(
                *origin,
                *axis,
                *direction,
                *amplitude,
                *wavelength,
                *cycles,
                *phase_deg,
            )?),
            Field::Orbit {
                shell,
                axis,
                degrees,
            } => {
                if !degrees.is_finite() {
                    return Err("expected a finite orbit angle".into());
                }
                Map::Orbit(shell.prepare()?, unit(*axis)?, degrees.to_radians())
            }
            Field::Refit { from, to } => Map::Refit(Box::new((from.prepare()?, to.prepare()?))),
            Field::Landmarks { controls, radius } => {
                Map::Landmarks(Interpolant::new(controls, *radius)?)
            }
        };
        Ok(Prepared { mask, field })
    }
}

fn smooth(t: f64, grad: DVec3) -> (f64, DVec3) {
    let t = t.clamp(0., 1.);
    (t * t * (3. - 2. * t), grad * (6. * t * (1. - t)))
}

/// Record entry, closest approach, and exit of a chord through compact support.
/// For an affine incoming path this locates the actual activation interval.
pub(super) fn support_events(a: DVec3, b: DVec3, out: &mut Vec<f64>) {
    let d = b - a;
    let s = d.length_squared();
    if s <= 0. || !s.is_finite() {
        return;
    }
    let t = -a.dot(d) / s;
    let r2 = (a + t * d).length_squared();
    if r2 >= 1. {
        return;
    }
    let half = ((1. - r2) / s).sqrt();
    let lo = (t - half).max(0.);
    let hi = (t + half).min(1.);
    if lo >= hi {
        return;
    }
    for u in [lo, t, (lo + hi) * 0.5, hi] {
        if u > 0. && u < 1. {
            out.push(u);
        }
    }
}

impl Prepared {
    pub fn phase_travel(&self, from: DVec3, to: DVec3, delta: f64) -> f64 {
        let Map::Wave(wave) = &self.field else {
            return delta.abs();
        };
        // Keep a continuous clock even outside the mask, but do not charge
        // unaffected intervals or an explicitly zero-amplitude channel.
        let active = match self.mask {
            Weight::Full => true,
            Weight::Ramp(a, b) => (from - a).dot(b).max((to - a).dot(b)) > 0.,
            Weight::Ellipsoid(center, inv) => {
                let a = (from - center) * inv;
                let d = (to - from) * inv;
                let u = if d.length_squared() > 0. {
                    (-a.dot(d) / d.length_squared()).clamp(0., 1.)
                } else {
                    0.
                };
                (a + u * d).length_squared() < 1.
            }
        };
        if active && !wave.idle() {
            delta.abs() + wave.spatial_change(from, to)
        } else {
            0.
        }
    }
    pub fn crossings(&self, from: DVec3, to: DVec3, out: &mut Vec<f64>) {
        if from == to {
            return;
        }
        match self.mask {
            Weight::Full => {}
            Weight::Ellipsoid(c, r) => support_events((from - c) * r, (to - c) * r, out),
            Weight::Ramp(a, b) => {
                let slope = (to - from).dot(b);
                if slope != 0. {
                    for value in [0., 0.5, 1.] {
                        let u = (value - (from - a).dot(b)) / slope;
                        if u > 0. && u < 1. {
                            out.push(u);
                        }
                    }
                }
            }
        }
        if let Map::Landmarks(fit) = &self.field {
            fit.crossings(from, to, out);
        }
    }

    /// The first full rotation has a known circular trajectory. Its successor
    /// can have compact support much thinner than the sagitta of the chord.
    pub fn arc_crossings(
        &self,
        next: &Prepared,
        source: DVec3,
        interval: [f64; 2],
        out: &mut Vec<f64>,
        budget: &mut usize,
    ) -> Result<(), String> {
        let (Weight::Full, Map::Rotate(pivot, axis, radians)) = (&self.mask, &self.field) else {
            return Ok(());
        };
        if matches!(next.mask, Weight::Full) && !matches!(next.field, Map::Landmarks(_)) {
            return Ok(());
        }
        let Some(path) = arc::Arc::new(source, *pivot, *axis, *radians, interval) else {
            return Ok(());
        };
        match next.mask {
            Weight::Full => {}
            Weight::Ellipsoid(center, inv) => path.support(center, inv, out, budget)?,
            Weight::Ramp(origin, axis) => path.ramp(origin, axis, out, budget)?,
        }
        if let Map::Landmarks(fit) = &next.field {
            for (center, radius) in fit.supports() {
                path.support(center, DVec3::splat(1. / radius), out, budget)?;
            }
        }
        Ok(())
    }

    // Differentiate the weight as well as the transform. Each mask owns the incoming space.
    pub fn map(&self, p: DVec3, t: f64) -> Result<(DVec3, DMat3, f64), String> {
        let (w, g) = match self.mask {
            Weight::Full => (1., DVec3::ZERO),
            Weight::Ramp(a, b) => smooth((p - a).dot(b), b),
            Weight::Ellipsoid(center, inv) => {
                let q = (p - center) * inv;
                smooth(1. - q.length_squared(), -2. * q * inv)
            }
        };
        if let Map::Wave(wave) = &self.field {
            if w == 0. || t == 0. {
                return Ok((p, DMat3::IDENTITY, wave.temporal_phase(t)));
            }
        }
        if w == 0. || t == 0. {
            return Ok((p, DMat3::IDENTITY, 0.));
        }
        let a = w * t;
        // Keep the signed, unwrapped angle. Both the weight and the axial
        // coordinate can change as earlier steps move the incoming point.
        let rotation = match &self.field {
            Map::Rotate(_, _, r) | Map::Orbit(_, _, r) => a * *r,
            Map::Bend(bend) => a * bend.turn(p),
            Map::Axial(axial) => a * axial.angle(p),
            Map::Wave(wave) => wave.temporal_phase(t),
            _ => 0.,
        };
        if !rotation.is_finite() {
            return Err("non-finite step angle".into());
        }
        let grad = g * t;
        let id = DMat3::IDENTITY;
        let (pos, jac) = match &self.field {
            Map::Translate(d) => (p + a * *d, id + outer(*d, grad)),
            Map::Rotate(c, axis, radians) => {
                let r = DMat3::from_axis_angle(*axis, a * radians);
                let delta = analytic::rotation_delta(p - *c, *axis, a * radians);
                let rotated = (p - *c) + delta;
                (p + delta, r + outer(axis.cross(rotated) * *radians, grad))
            }
            Map::Stretch(c, axis, log_factor) => {
                let log = *log_factor * a;
                let axial = log.exp();
                let lateral = (-0.5 * log).exp();
                let line = outer(*axis, *axis);
                let plane = id - line;
                let s = line * axial + plane * lateral;
                let ds = (line * axial - plane * (0.5 * lateral)) * *log_factor;
                let q = p - *c;
                let delta = line * log.exp_m1() + plane * (-0.5 * log).exp_m1();
                (p + delta * q, s + outer(ds * q, grad))
            }
            Map::Drape(pole, n, radius) => {
                let q = p - *pole;
                let tangent = q - *n * n.dot(q);
                let h2 = radius * radius - tangent.length_squared();
                if h2 <= 1e-12 * radius * radius {
                    return Err("point outside spherical cap or on its singular rim".into());
                }
                let h = h2.sqrt();
                let height = -tangent.length_squared() / (h + radius);
                (
                    p + *n * (a * height),
                    id + outer(*n, grad * height - tangent * (a / h)),
                )
            }
            Map::Wave(wave) => wave.map(p, t, w, g)?,
            Map::Bend(field) => field.map(p, a, grad)?,
            Map::Axial(field) => field.map(p, a, grad),
            Map::Orbit(shell, axis, radians) => analytic::orbit(shell, *axis, *radians, p, a, grad),
            Map::Refit(pair) => analytic::refit(&pair.0, &pair.1, p, a, grad)?,
            Map::Landmarks(fit) => {
                let (delta, j) = fit.displacement(p);
                (p + delta * a, id + j * a + outer(delta, grad))
            }
        };
        if !pos.is_finite() || !jac.is_finite() || jac.determinant() <= 1e-9 {
            return Err("non-finite, singular or orientation reversing deformation".into());
        }
        Ok((pos, jac, rotation))
    }
}
