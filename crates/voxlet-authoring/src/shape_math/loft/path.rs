use super::Request;
use glam::{DVec3, Vec3};

pub(super) struct Path {
    pub rings: Vec<Ring>,
    pub length: f64,
    pub correction: f64,
}

pub(super) struct Ring {
    pub edge: Interval,
    pub center: DVec3,
    pub tangent: DVec3,
    pub distance: f64,
    pub u: DVec3,
    pub v: DVec3,
    pub roll: f64,
}

/// A profile coordinate (or unwrapped roll) is sampled in chord-length space.
/// None of the support points need to lie on a straight line.
#[derive(Clone, Copy)]
pub(super) struct Interval {
    pub start: usize,
    pub fraction: f64,
    end: usize,
    span: f64,
    before: Option<(usize, f64)>,
    after: Option<(usize, f64)>,
}

impl Interval {
    pub fn station(self) -> Option<usize> {
        if self.fraction == 0. {
            Some(self.start)
        } else if self.fraction == 1. {
            Some(self.end)
        } else {
            None
        }
    }

    pub fn interpolate(self, value: impl Fn(usize) -> f64) -> f64 {
        let a = value(self.start);
        let b = value(self.end);
        let d = (b - a) / self.span;
        // Use the secant at open ends. The weighted harmonic mean at
        // interior stations limits overshoot and keeps the derivative continuous.
        let slope = |other: f64, h: f64| {
            if other * d <= 0.0 {
                return 0.0;
            }
            let w = 2.0 * self.span + h;
            let v = self.span + 2.0 * h;
            (w + v) / (w / other + v / d)
        };
        let m0 = self.before.map_or(d, |(i, h)| slope((a - value(i)) / h, h));
        let m1 = self.after.map_or(d, |(i, h)| slope((value(i) - b) / h, h));
        let t = self.fraction;
        let s = 1.0 - t;
        s * s * (1.0 + 2.0 * t) * a
            + t * t * (1.0 + 2.0 * s) * b
            + t * s * self.span * (s * m0 - t * m1)
    }
}

fn transverse(axis: DVec3, tangent: DVec3) -> Option<DVec3> {
    let projected = axis - tangent * axis.dot(tangent);
    if projected.length_squared() <= 1e-12 * axis.length_squared() {
        return None;
    }
    projected.try_normalize()
}

/// Two plane reflections carry the old tangent to the new one while transporting U.
/// This also works on straight intervals, where a curvature-derived normal is undefined.
fn transport(a: &Ring, b: &Ring) -> Option<DVec3> {
    let chord = (b.center - a.center).try_normalize()?;
    if chord.dot(a.tangent).min(chord.dot(b.tangent)) <= 1e-6 {
        return None;
    }
    let reflect = |x: DVec3, n: DVec3| x - 2.0 * x.dot(n) * n;
    let n = (b.tangent - reflect(a.tangent, chord)).try_normalize()?;
    transverse(reflect(reflect(a.u, chord), n), b.tangent)
}

pub(super) fn sample(input: &Request) -> Result<Path, String> {
    let centers: Vec<_> = input
        .stations
        .iter()
        .map(|s| Vec3::from_array(s.center).as_dvec3())
        .collect();
    let n = centers.len();
    let edges = n - usize::from(!input.closed);
    let mut directions = Vec::with_capacity(edges);
    let mut spans = Vec::with_capacity(edges);
    for i in 0..edges {
        let diff = centers[(i + 1) % n] - centers[i];
        directions.push(
            diff.try_normalize()
                .ok_or_else(|| format!("loft segment {i} has zero length"))?,
        );
        spans.push(diff.length());
    }
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let tangent = if !input.closed && i == 0 {
            directions[0]
        } else if !input.closed && i == n - 1 {
            directions[edges - 1]
        } else {
            let sum = directions[(i + n - 1) % n] + directions[i];
            if sum.length_squared() < 1e-10 {
                return Err(format!(
                    "loft station {i} reverses direction; split the spine or add a turning station"
                ));
            }
            sum.normalize()
        };
        tangents.push(tangent);
    }

    let first = transverse(Vec3::from_array(input.first_axis).as_dvec3(), tangents[0])
        .ok_or("loft first_axis must be finite and transverse to the spine")?;
    let mut rings = Vec::with_capacity(edges * input.steps + 1);
    for i in 0..edges {
        let j = (i + 1) % n;
        let prev = (i + n - 1) % n;
        let last_step = if i + 1 == edges {
            input.steps
        } else {
            input.steps - 1
        };
        for k in 0..=last_step {
            let t = k as f64 / input.steps as f64;
            let s = 1.0 - t;
            let edge = Interval {
                start: i,
                end: j,
                span: spans[i],
                fraction: t,
                before: (input.closed || i > 0).then(|| (prev, spans[prev])),
                after: (input.closed || j < edges).then(|| ((j + 1) % n, spans[j])),
            };
            // Cubic Hermite spine with common unit derivatives at each station.
            let center = s * s * (1.0 + 2.0 * t) * centers[i]
                + t * t * (1.0 + 2.0 * s) * centers[j]
                + t * s * spans[i] * (s * tangents[i] - t * tangents[j]);
            let tangent = (6.0 * t * s * directions[i]
                + s * (1.0 - 3.0 * t) * tangents[i]
                + t * (3.0 * t - 2.0) * tangents[j])
                .try_normalize()
                .ok_or_else(|| format!("loft segment {i} has a singular tangent at step {k}"))?;
            let mut ring = Ring {
                edge,
                center,
                tangent,
                u: first,
                v: DVec3::ZERO,
                distance: 0.,
                roll: edge.interpolate(|slot| f64::from(input.stations[slot].twist_deg)),
            };
            if let Some(last) = rings.last() {
                ring.u = transport(last, &ring).ok_or_else(|| format!("loft frame at segment {i}, step {k} is ambiguous; refine or split the bend"))?;
                ring.distance = last.distance + center.distance(last.center);
            }
            rings.push(ring);
        }
    }

    // Temporarily include the duplicate endpoint to measure transport around a loop.
    let end = &rings[rings.len() - 1];
    let length = end.distance;
    let correction = if input.closed {
        let angle = end.tangent.dot(end.u.cross(first)).atan2(end.u.dot(first));
        rings.pop();
        angle
    } else {
        0.0
    };
    for ring in &mut rings {
        let phi = ring.roll.rem_euclid(360.).to_radians() + correction * (ring.distance / length);
        let (sin, cos) = phi.sin_cos();
        ring.u = cos * ring.u + sin * ring.tangent.cross(ring.u);
        ring.v = ring.tangent.cross(ring.u);
    }
    Ok(Path {
        rings,
        length,
        correction,
    })
}
