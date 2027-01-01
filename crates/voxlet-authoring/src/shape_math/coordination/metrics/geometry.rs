use glam::DVec3;

/// A nearly flat triangle or tetrahedron is still valuable evidence. Only
/// dividing by its area or volume requires a well-conditioned reference.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub value: f64,
    floor: f64,
}

impl Sample {
    pub fn new(value: f64, floor: f64) -> Result<Self, &'static str> {
        if value.is_finite() && floor.is_finite() {
            Ok(Self { value, floor })
        } else {
            Err("measurement_overflow")
        }
    }

    pub fn divide(self, numerator: f64) -> Result<f64, &'static str> {
        if self.value == 0. {
            return Err("zero_reference");
        }
        if self.value.abs() <= self.floor {
            return Err("unstable_reference");
        }
        let r = numerator / self.value;
        if r.is_finite() && (numerator == 0. || r != 0.) {
            Ok(r)
        } else {
            Err("unstable_ratio")
        }
    }
}

// Pose and mesh coordinates originate in f32. Compare the determinant to
// the longest edge raised to its dimension, independent of units or order.
const RELATIVE: f64 = 8. * f32::EPSILON as f64;

fn longest_squared(u: DVec3, v: DVec3) -> f64 {
    u.length_squared()
        .max(v.length_squared())
        .max(u.distance_squared(v))
}

fn cross(u: DVec3, v: DVec3) -> DVec3 {
    // Compensate the rounded second product in the fused subtraction.
    let diff = |a: f64, b: f64, c: f64, d: f64| {
        let cd = c * d;
        a.mul_add(b, -cd) - c.mul_add(d, -cd)
    };
    DVec3::new(
        diff(u.y, v.z, u.z, v.y),
        diff(u.z, v.x, u.x, v.z),
        diff(u.x, v.y, u.y, v.x),
    )
}

/// Compensate both products and sums if the six terms nearly cancel. This
/// reduces arithmetic error on the measured edges without snapping small
/// nonzero determinants to zero or inferring precision lost during playback.
fn triple(u: DVec3, v: DVec3, w: DVec3) -> f64 {
    let value = u.cross(v).dot(w);
    let scale = u.abs().max_element() * v.abs().max_element() * w.abs().max_element();
    if value.abs() > 32. * f64::EPSILON * scale {
        return value;
    }
    let mut sum = 0_f64;
    let mut error = 0_f64;
    for (a, b, c) in [
        (u.y, v.z, w.x),
        (-u.z, v.y, w.x),
        (u.z, v.x, w.y),
        (-u.x, v.z, w.y),
        (u.x, v.y, w.z),
        (-u.y, v.x, w.z),
    ] {
        let ab = a * b;
        let term = ab * c;
        error += ab.mul_add(c, -term) + a.mul_add(b, -ab) * c;
        let next = sum + term;
        error += if sum.abs() >= term.abs() {
            (sum - next) + term
        } else {
            (term - next) + sum
        };
        sum = next;
    }
    sum + error
}

pub(super) fn area(u: DVec3, v: DVec3, normal: Option<DVec3>) -> Result<Sample, &'static str> {
    let twice = match normal {
        None => cross(u, v).length(),
        Some(n) => triple(u, v, n),
    };
    Sample::new(twice / 2., RELATIVE * longest_squared(u, v) / 2.)
}

pub(super) fn volume(u: DVec3, v: DVec3, w: DVec3) -> Result<Sample, &'static str> {
    let span2 = longest_squared(u, v)
        .max(w.length_squared())
        .max(w.distance_squared(u))
        .max(w.distance_squared(v));
    Sample::new(triple(u, v, w) / 6., RELATIVE * span2 * span2.sqrt() / 6.)
}

pub(super) fn angle(u: DVec3, v: DVec3) -> Result<f64, &'static str> {
    let a = u.try_normalize().ok_or("zero_arm")?;
    let b = v.try_normalize().ok_or("zero_arm")?;
    Ok(a.cross(b).length().atan2(a.dot(b)).to_degrees())
}

fn to_segment(offset: DVec3, direction: DVec3) -> f64 {
    let n = direction.length_squared();
    let projection = offset.dot(direction);
    if n == 0. || projection <= 0. {
        offset.length()
    } else if projection >= n {
        (offset - direction).length()
    } else {
        cross(offset, direction).length() / n.sqrt()
    }
}

/// The minimum of a convex quadratic on the unit square is on a boundary
/// or at the stationary point of the corresponding pair of infinite lines.
/// All offsets stay relative to a nearby endpoint, even for a remote actor.
pub(super) fn clearance(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> Result<f64, &'static str> {
    let u = b - a;
    let v = d - c;
    let w = c - a;
    let mut result = to_segment(w, u)
        .min(to_segment(d - a, u))
        .min(to_segment(-w, v))
        .min(to_segment(b - c, v));
    let normal = cross(u, v);
    let n = normal.length_squared();
    if n > 0. {
        let s = cross(w, v).dot(normal) / n;
        let t = cross(w, u).dot(normal) / n;
        if !s.is_finite() || !t.is_finite() {
            return Err("unstable_segment_pair");
        }
        if (0.0..=1.).contains(&s) && (0.0..=1.).contains(&t) {
            // The normal projection avoids a spurious gap when the line
            // parameters of a true crossing are not exactly representable.
            result = result.min(triple(u, v, w).abs() / n.sqrt());
        }
    } else if normal != DVec3::ZERO {
        return Err("unstable_segment_pair");
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clearance_includes_crossings_skew_parallel_and_point_contacts() {
        let x = DVec3::X;
        let y = DVec3::Y;
        let z = DVec3::Z;
        assert_eq!(clearance(-x, x, -y, y).unwrap(), 0.);
        assert_eq!(clearance(-x, x, z - y, z + y).unwrap(), 1.);
        assert_eq!(clearance(-x, x, x + y, y).unwrap(), 1.);
        assert_eq!(clearance(y, y, -x, x).unwrap(), 1.);
        assert_eq!(clearance(x, x, x, x).unwrap(), 0.);
        // 49 * (1 / 49) in f64 rounds just below one.
        assert_eq!(clearance(DVec3::ZERO, 49. * x, x - y, x + y).unwrap(), 0.);
        assert_eq!(clearance(DVec3::ZERO, 49. * x, x, x).unwrap(), 0.);
    }

    #[test]
    fn angle_preserves_opposite_arms_and_rejects_a_missing_axis() {
        assert_eq!(angle(DVec3::X, -DVec3::X).unwrap(), 180.);
        assert_eq!(angle(DVec3::X, DVec3::Y).unwrap(), 90.);
        assert_eq!(angle(DVec3::ZERO, DVec3::Y), Err("zero_arm"));
    }

    #[test]
    fn coplanar_f32_points_do_not_gain_volume_by_cancellation() {
        let n = f64::from((1_u32 << 22) + 20);
        let u = DVec3::new(n, 1., 10.);
        let v = DVec3::new(1., n, n);
        let sample = volume(u, v, u + v).unwrap();
        assert_eq!(sample.value, 0.);
        assert_eq!(sample.divide(0.), Err("zero_reference"));
    }

    #[test]
    fn conditioning_follows_shape_instead_of_absolute_units() {
        for scale in [1e-12, 1., 1e12] {
            let u = DVec3::X * scale;
            let v = DVec3::Y * scale;
            let w = DVec3::Z * scale;
            let good = volume(u, v, w).unwrap();
            assert_eq!(good.divide(good.value), Ok(1.));
            assert_eq!(good.divide(0.), Ok(0.));
            let mirrored = area(v, u, Some(DVec3::Z)).unwrap();
            assert_eq!(mirrored.divide(-mirrored.value), Ok(-1.));
            let collapsed = area(u, u + 1e-8 * v, None).unwrap();
            assert!(collapsed.value > 0.);
            assert_eq!(collapsed.divide(collapsed.value), Err("unstable_reference"));
            let edge_on = area(v, 1e-8 * u + w, Some(DVec3::Z)).unwrap();
            assert!(edge_on.value < 0.);
            assert_eq!(edge_on.divide(edge_on.value), Err("unstable_reference"));
        }
    }
}
