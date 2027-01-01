use super::{Profile, Request};
use glam::{DVec2, Vec2};
use std::f64::consts::TAU;

pub(super) struct StationRing {
    pub points: Vec<DVec2>,
    pub offset: DVec2,
    pub resample_max_error: Option<f64>,
}

pub(super) fn contour(vertices: &[[f32; 2]]) -> Result<(Vec<DVec2>, f64), &'static str> {
    let ring: Vec<_> = vertices
        .iter()
        .map(|v| Vec2::from_array(*v).as_dvec2())
        .collect();
    let (_, perimeter) = measure(&ring)?;
    Ok((ring, perimeter))
}

pub(super) fn station_rings(input: &Request) -> Result<Vec<StationRing>, String> {
    let mut rings = Vec::with_capacity(input.stations.len());
    for (i, station) in input.stations.iter().enumerate() {
        // The slope limiter is nonlinear. Folding offsets into the columns
        // before interpolation makes the apparent center depend on the radii.
        let offset = Vec2::from_array(station.offset).as_dvec2();
        let mut resample_max_error = None;
        if !matches!(&station.profile, Profile::Contour { .. }) && !input.around.is_multiple_of(4) {
            return Err("loft ellipse and superellipse require around divisible by four".into());
        }
        let points = match &station.profile {
            Profile::Superellipse { radii, exponent } => {
                if !radii.iter().all(|r| r.is_finite() && *r > 0.)
                    || !exponent.is_finite()
                    || *exponent < 1.
                {
                    return Err(format!(
                        "loft station {i} needs positive radii and exponent >= 1"
                    ));
                }
                superellipse(input.around, radii.map(f64::from), f64::from(*exponent))
            }
            Profile::Ellipse {
                semi_axes,
                major_yaw_deg,
            } => {
                let [a, b] = semi_axes.map(f64::from);
                if !(a.is_finite() && a >= b && b > 0. && major_yaw_deg.is_finite()) {
                    return Err(format!("loft station {i} needs ordered positive semi_axes and a finite major_yaw_deg"));
                }
                // M = b I + (a-b) e eᵀ is the positive square root of the
                // fitted support matrix. Neither e -> -e nor a circle changes
                // the parameterization. No correspondence across rows is assumed.
                let (s, c) = f64::from(*major_yaw_deg)
                    .rem_euclid(180.)
                    .to_radians()
                    .sin_cos();
                let axis = DVec2::new(c, s);
                let mut circle = superellipse(input.around, [1.; 4], 2.);
                for p in &mut circle {
                    *p = *p * b + axis * ((a - b) * p.dot(axis));
                }
                circle
            }
            Profile::Contour { vertices, resample } => {
                let (contour, perimeter) =
                    contour(vertices).map_err(|e| format!("loft station {i}: {e}"))?;
                if *resample {
                    let samples = resample_edges(&contour, perimeter, input.around);
                    resample_max_error = Some(resampling_error(&contour, perimeter, &samples));
                    samples
                } else {
                    contour
                }
            }
        };
        rings.push(StationRing {
            points,
            offset,
            resample_max_error,
        });
    }
    Ok(rings)
}

// Intersect rays in normalized coordinates with |x|^n + |y|^n = 1.
// Computing the p-norm relative to the largest component avoids underflow
// near the diagonal for very boxy profiles. Quadrant starts are exact.
fn superellipse(count: usize, radii: [f64; 4], n: f64) -> Vec<DVec2> {
    let quarter = count / 4;
    (0..count)
        .map(|i| {
            let (s, c) = (TAU * (i % quarter) as f64 / count as f64).sin_cos();
            let m = c.max(s);
            let norm = m * ((c / m).powf(n) + (s / m).powf(n)).powf(1. / n);
            let [right, top, left, bottom] = radii;
            let (u, v) = match i / quarter {
                0 => (right * c, top * s),
                1 => (-left * s, top * c),
                2 => (-left * c, -bottom * s),
                _ => (right * s, -bottom * c),
            };
            DVec2::new(u, v) / norm
        })
        .collect()
}

fn resample_edges(vertices: &[DVec2], perimeter: f64, count: usize) -> Vec<DVec2> {
    let mut i = 0;
    let mut start = 0.;
    (0..count)
        .map(|j| {
            let target = perimeter * (j as f64 / count as f64);
            loop {
                let a = vertices[i];
                let b = vertices[(i + 1) % vertices.len()];
                let length = a.distance(b);
                if target <= start + length || i + 1 == vertices.len() {
                    break a.lerp(b, ((target - start) / length).clamp(0., 1.));
                }
                i += 1;
                start += length;
            }
        })
        .collect()
}

// Compare the two polylines at equal source arc length. Their difference is
// linear between breakpoints and zero at the resampled vertices, so the maximum
// distance occurs at one of the original corners. This also bounds the change
// in any unit-direction support value before final coordinate quantization.
fn resampling_error(source: &[DVec2], perimeter: f64, samples: &[DVec2]) -> f64 {
    let mut distance = 0.;
    let mut worst = 0.0_f64;
    for edge in source.windows(2) {
        distance += edge[0].distance(edge[1]);
        let column = distance / perimeter * samples.len() as f64;
        let j = (column as usize).min(samples.len() - 1);
        let p = samples[j].lerp(samples[(j + 1) % samples.len()], column - j as f64);
        worst = worst.max(p.distance(edge[1]));
    }
    worst
}

fn crosses(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    if a.max(b).cmplt(c.min(d)).any() || c.max(d).cmplt(a.min(b)).any() {
        return false;
    }
    let ab = b - a;
    let cd = d - c;
    ab.perp_dot(c - a) * ab.perp_dot(d - a) <= 0. && cd.perp_dot(a - c) * cd.perp_dot(b - c) <= 0.
}

/// Every sampled ring must remain a simple, positively wound polygon.
/// Integrate relative to its first vertex to avoid large translation terms.
pub(super) fn measure(ring: &[DVec2]) -> Result<(f64, f64), &'static str> {
    if !ring.iter().all(|p| p.is_finite()) {
        return Err("non-finite profile");
    }
    let n = ring.len();
    let mut twice_area = 0.;
    let mut perimeter = 0.;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let edge = b - a;
        let next = ring[(i + 2) % n] - b;
        if edge.length_squared() == 0. || (edge.perp_dot(next) == 0. && edge.dot(next) < 0.) {
            return Err("repeated vertex or backtracking contour edge");
        }
        for j in i + 2..n {
            if i == 0 && j + 1 == n {
                continue;
            }
            if crosses(a, b, ring[j], ring[(j + 1) % n]) {
                return Err(
                    "self-intersecting profile; align seams or split into separate contours",
                );
            }
        }
        perimeter += edge.length();
        twice_area += (a - ring[0]).perp_dot(b - ring[0]);
    }
    if twice_area <= 1e-12 * perimeter * perimeter {
        return Err(
            "profile is clockwise or nearly flat; order local UV vertices counterclockwise",
        );
    }
    Ok((0.5 * twice_area, perimeter))
}
