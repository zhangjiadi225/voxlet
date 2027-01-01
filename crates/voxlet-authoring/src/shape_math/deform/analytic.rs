//! Closed-form maps in the incoming local coordinates of a deformation step.
use crate::shape_math::{
    profile::outer,
    shell::Shell,
    source::{unit, vec},
};
use glam::{DMat3, DVec3};

pub(super) struct Bend {
    pivot: DVec3,
    along: DVec3,
    toward: DVec3,
    curvature: f64,
    preserve_volume: bool,
}

fn rate(length: f64, degrees: f64) -> Result<f64, String> {
    let rate = degrees.to_radians() / length;
    if !length.is_finite() || length <= 0. || !rate.is_finite() {
        return Err("expected a positive length and finite turn rate".into());
    }
    Ok(rate)
}

// Return the displacement, without subtracting two large rotated positions.
pub(super) fn rotation_delta(q: DVec3, axis: DVec3, angle: f64) -> DVec3 {
    let tangent = axis.cross(q);
    tangent * angle.sin() + axis.cross(tangent) * (2. * (angle * 0.5).sin().powi(2))
}

// sin(x)/x - 1 and (1-cos(x))/x with their first derivatives near zero.
fn arc(x: f64) -> (f64, f64, f64, f64) {
    if x.abs() < 1e-3 {
        let q = x * x;
        (
            -q * (1. / 6. - q / 120.),
            x * (0.5 - q * (1. / 24. - q / 720.)),
            x * (-1. / 3. + q * (1. / 30. - q / 840.)),
            0.5 - q * (1. / 8. - q / 144.),
        )
    } else {
        let (s, c) = x.sin_cos();
        let cosc = 2. * (0.5 * x).sin().powi(2) / x;
        (s / x - 1., cosc, (c - s / x) / x, (s - cosc) / x)
    }
}

impl Bend {
    pub fn turn(&self, p: DVec3) -> f64 {
        self.curvature * self.along.dot(p - self.pivot)
    }
    pub fn new(
        pivot: [f64; 3],
        axis: [f64; 3],
        direction: [f64; 3],
        length: f64,
        degrees: f64,
        preserve_volume: bool,
    ) -> Result<Self, String> {
        let along = unit(axis)?;
        let direction = unit(direction)?;
        let toward = direction - along * direction.dot(along);
        if toward.length_squared() < 1e-12 {
            return Err("bend needs an independent direction".into());
        }
        Ok(Self {
            pivot: vec(pivot)?,
            along,
            toward: toward.normalize(),
            curvature: rate(length, degrees)?,
            preserve_volume,
        })
    }

    pub fn map(&self, p: DVec3, a: f64, grad: DVec3) -> Result<(DVec3, DMat3), String> {
        if self.curvature == 0. {
            return Ok((p, DMat3::IDENTITY));
        }
        let (u, v) = (self.along, self.toward);
        let q = p - self.pivot;
        let (s, y) = (u.dot(q), v.dot(q));
        let k = a * self.curvature;
        let angle = k * s;
        let (sn, cs) = angle.sin_cos();
        let (tangent, side) = (u * cs + v * sn, v * cs - u * sn);
        let (sinc_minus_one, cosc, dsinc, dcosc) = arc(angle);
        // y = h - k h²/2 makes (1-kh) dh/dy = 1. Rationalized to handle k=0.
        let (h, hy, hk) = if self.preserve_volume {
            let disc = 1. - 2. * k * y;
            if disc <= 1e-12 {
                return Err("volume-preserving bend crosses its curvature limit".into());
            }
            let d = disc.sqrt();
            let h = 2. * y / (1. + d);
            (h, 1. / d, 0.5 * h * h / d)
        } else {
            (y, 1., 0.)
        };
        if 1. - k * h <= 0. {
            return Err("bend crosses its center of curvature".into());
        }
        // h - y = kh²/2 in the volume-preserving case. Accumulate the two
        // displacement components before adding the (possibly tiny) point.
        let growth = if self.preserve_volume {
            0.5 * k * h * h
        } else {
            0.
        };
        let radial = s * cosc + growth - h * (2. * (angle * 0.5).sin().powi(2));
        let mapped = p + ((s * sinc_minus_one - h * sn) * u + radial * v);
        let dk = s * s * (dsinc * u + dcosc * v) + hk * side - h * s * tangent;
        let j = DMat3::IDENTITY
            + outer(tangent * (1. - k * h) - u, u)
            + outer(hy * side - v, v)
            + outer(dk * self.curvature, grad);
        Ok((mapped, j))
    }
}

/// Constant twist rate with optional exponential radial taper along the axis.
pub(super) struct Axial {
    pivot: DVec3,
    axis: DVec3,
    turn: f64,
    growth: f64,
}

impl Axial {
    pub fn angle(&self, p: DVec3) -> f64 {
        self.turn * self.axis.dot(p - self.pivot)
    }
    pub fn new(
        pivot: [f64; 3],
        axis: [f64; 3],
        length: f64,
        degrees: f64,
        end_scale: f64,
    ) -> Result<Self, String> {
        let turn = rate(length, degrees)?;
        let growth = end_scale.ln() / length;
        if !growth.is_finite() {
            return Err("axial end_scale must be positive and finite".into());
        }
        Ok(Self {
            pivot: vec(pivot)?,
            axis: unit(axis)?,
            turn,
            growth,
        })
    }

    pub fn map(&self, p: DVec3, a: f64, grad: DVec3) -> (DVec3, DMat3) {
        let n = self.axis;
        let q = p - self.pivot;
        let s = n.dot(q);
        let v = q - n * s;
        let z = s * a;
        let angle = z * self.turn;
        let log = z * self.growth;
        let scale = log.exp();
        let map = DMat3::from_axis_angle(n, angle) * scale;
        let w = map * v;
        let dz = self.turn * n.cross(w) + self.growth * w;
        let line = outer(n, n);
        let j = line + map * (DMat3::IDENTITY - line) + outer(dz, a * n + s * grad);
        let delta = scale * rotation_delta(v, n, angle) + log.exp_m1() * v;
        (p + delta, j)
    }
}

/// Rotate on homothetic ellipsoids. For a sphere this is an ordinary rotation.
pub(super) fn orbit(
    shell: &Shell,
    axis: DVec3,
    radians: f64,
    p: DVec3,
    a: f64,
    grad: DVec3,
) -> (DVec3, DMat3) {
    let r = DMat3::from_axis_angle(axis, a * radians);
    let v = shell.inverse * (p - shell.center);
    let delta = rotation_delta(v, axis, a * radians);
    let next = v + delta;
    let jac = DMat3::IDENTITY
        + shell.stretch * (r - DMat3::IDENTITY) * shell.inverse
        + outer(shell.stretch * axis.cross(next) * radians, grad);
    (p + shell.stretch * delta, jac)
}

/// Match two reference envelopes while retaining radial relief and shell thickness.
/// All points on one ray receive the same radial correction at full weight.
pub(super) fn refit(
    from: &Shell,
    to: &Shell,
    p: DVec3,
    a: f64,
    grad: DVec3,
) -> Result<(DVec3, DMat3), String> {
    let v = p - from.center;
    let distance = v.length();
    let ray = v
        .try_normalize()
        .ok_or("refit cannot assign a ray at the source center")?;
    let (old, d_old) = from.radial(ray);
    let (new, d_new) = to.radial(ray);
    let dr = new - old;
    if distance + a * dr <= 0. {
        return Err("refit would cross the shell center".into());
    }
    let delta = (to.center - from.center) + ray * dr;
    let id = DMat3::IDENTITY;
    let derivative = (id * dr + outer(ray, d_new - d_old)) * (id - outer(ray, ray)) / distance;
    Ok((p + a * delta, id + a * derivative + outer(delta, grad)))
}
