//! Triangle ownership follows input order, including exact shared-edge hits.
use super::{Request, Weighting};
use glam::DVec2;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

type Face = [usize; 3];

#[derive(Debug, Serialize)]
pub struct Deformation {
    pub area_ratio: f64,
    /// Principal stretches of the source-to-target affine map, ascending.
    pub stretch: [f64; 2],
    pub minimum_linear_area_ratio: f64,
    pub minimum_at: f64,
}

fn orient(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    // Reversed edges must classify a pixel with exactly opposite signs,
    // including the rounding error near a long, nearly horizontal edge.
    if a.x > b.x || (a.x == b.x && a.y > b.y) {
        -(a - b).perp_dot(p - b)
    } else {
        (b - a).perp_dot(p - a)
    }
}

pub(super) fn weights([a, b, c]: [DVec2; 3], p: DVec2) -> Option<[f64; 3]> {
    let w = [orient(b, c, p), orient(c, a, p), orient(a, b, p)];
    if w.iter().any(|&x| x < 0.) && w.iter().any(|&x| x > 0.) {
        return None;
    }
    let sum = w.iter().sum::<f64>();
    (sum != 0.).then(|| w.map(|x| x / sum))
}

pub(super) fn interpolate([a, b, c]: [DVec2; 3], [u, v, w]: [f64; 3]) -> DVec2 {
    a * u + b * v + c * w
}

fn sides([a, b, c]: Face) -> [(usize, usize); 3] {
    [(a, b), (b, c), (c, a)]
}

fn overlaps(points: &[DVec2], first: Face, second: Face) -> bool {
    // Containment, unshared coincidences, collinear overlap and T-junctions.
    for (a, b) in [(first, second), (second, first)] {
        for i in a {
            if !b.contains(&i) && weights(b.map(|j| points[j]), points[i]).is_some() {
                return true;
            }
        }
    }
    // A strict crossing can also occur without a vertex inside either face.
    for (i, j) in sides(first) {
        let (p, q) = (points[i], points[j]);
        for (k, l) in sides(second) {
            if i == k || i == l || j == k || j == l {
                continue;
            }
            let (r, s) = (points[k], points[l]);
            if orient(p, q, r) * orient(p, q, s) < 0. && orient(r, s, p) * orient(r, s, q) < 0. {
                return true;
            }
        }
    }
    false
}

fn check_embedding(points: &[DVec2], triangles: &[Face], stage: &str) -> Result<(), String> {
    if points.iter().any(|p| !p.is_finite()) {
        return Err(format!("warp {stage}: non-finite vertex"));
    }
    let mut bounds = Vec::with_capacity(triangles.len());
    for (i, t) in triangles.iter().enumerate() {
        let [a, b, c] = t.map(|j| points[j]);
        let scale = a
            .distance_squared(b)
            .max(b.distance_squared(c))
            .max(c.distance_squared(a));
        if orient(a, b, c).abs() <= 1e-10 * scale {
            return Err(format!("warp {stage}: degenerate triangle {i}"));
        }
        bounds.push((a.min(b).min(c), a.max(b).max(c), i));
    }
    bounds.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    // Bound work even when a hostile input has all x intervals overlapping.
    let mut remaining = 8_000_000usize;
    for (k, &(lo, hi, i)) in bounds.iter().enumerate() {
        for &(other_lo, other_hi, j) in &bounds[k + 1..] {
            if other_lo.x > hi.x {
                break;
            }
            remaining = remaining
                .checked_sub(1)
                .ok_or("warp overlap budget exhausted, split the mesh")?;
            if other_lo.y <= hi.y
                && other_hi.y >= lo.y
                && overlaps(points, triangles[i], triangles[j])
            {
                return Err(format!("warp {stage}: triangles {i} and {j} overlap or touch without a shared edge or vertex"));
            }
        }
    }
    Ok(())
}

pub(super) type Adjacency = Vec<Vec<(usize, f64)>>;

pub(super) fn validate(
    source: &[DVec2],
    triangles: &[Face],
    stiffness: &[f32],
    weighting: Weighting,
) -> Result<(Adjacency, usize), String> {
    if !stiffness.is_empty()
        && (stiffness.len() != triangles.len()
            || stiffness.iter().any(|x| !x.is_finite() || *x <= 0.))
    {
        return Err("warp stiffness needs one positive finite value per triangle".into());
    }
    let mut faces = BTreeSet::new();
    let mut counts = BTreeMap::new();
    for (i, &face) in triangles.iter().enumerate() {
        let mut key = face;
        key.sort_unstable();
        if key[2] >= source.len() || key[0] == key[1] || key[1] == key[2] || !faces.insert(key) {
            return Err(format!("warp invalid or duplicate triangle {i}"));
        }
        let k = f64::from(stiffness.get(i).copied().unwrap_or(1.));
        for (j, (a, b)) in sides(face).into_iter().enumerate() {
            let (count, sum, cot) = counts
                .entry((a.min(b), a.max(b)))
                .or_insert((0usize, 0., 0.));
            *count += 1;
            *sum += k;
            if weighting != Weighting::Uniform {
                let c = source[face[(j + 2) % 3]];
                let (u, v) = (source[a] - c, source[b] - c);
                let area = u.perp_dot(v).abs();
                if !area.is_finite() || area == 0. {
                    return Err(format!("warp source: invalid triangle {i}"));
                }
                *cot += 0.5 * k * u.dot(v) / area;
            }
            if *count > 2 {
                return Err(format!("warp non-manifold edge {a}-{b}"));
            }
        }
    }
    let mut adj = vec![Vec::new(); source.len()];
    let mut adjusted = 0;
    for ((i, j), (count, sum, cot)) in counts {
        let mean = sum / count as f64;
        // Sum opposite cotangents *before* regularizing the undirected
        // edge. Signed weights are a finite-element Dirichlet energy,
        // whereas the rotation iterations use a positive spring network.
        let weight = match weighting {
            Weighting::Uniform => mean,
            Weighting::Cotangent => cot,
            Weighting::PositiveCotangent => {
                let floor = mean * f64::from(f32::EPSILON);
                if cot < floor {
                    adjusted += 1;
                }
                cot.max(floor)
            }
        };
        adj[i].push((j, weight));
        adj[j].push((i, weight));
    }
    if let Some(i) = adj.iter().position(Vec::is_empty) {
        return Err(format!("warp vertex {i} has no incident triangles"));
    }
    check_embedding(source, triangles, "source")?;
    Ok((adj, adjusted))
}

pub(super) fn measure(
    input: &Request,
    source: &[DVec2],
    target: &[DVec2],
) -> Result<Vec<Deformation>, String> {
    check_embedding(target, &input.triangles, "target")?;
    let mut records = Vec::with_capacity(input.triangles.len());
    for (i, &[a, b, c]) in input.triangles.iter().enumerate() {
        let (u, v) = (source[b] - source[a], source[c] - source[a]);
        let (p, q) = (target[b] - target[a], target[c] - target[a]);
        let det = u.perp_dot(v);
        let area_ratio = p.perp_dot(q) / det;
        if area_ratio <= 0. {
            return Err(format!("warp target: triangle {i} reversed orientation"));
        }
        // J = [p q] [u v]^-1. The smaller singular value follows from det J.
        let x = (p * v.y - q * u.y) / det;
        let y = (q * u.x - p * v.x) / det;
        let largest = ((x.x + y.y).hypot(x.y - y.x) + (x.x - y.y).hypot(x.y + y.x)) * 0.5;
        let stretch = [area_ratio / largest, largest];
        // det([u v] + t [p-u q-v]) / det([u v]) is quadratic in t.
        let quadratic = (p - u).perp_dot(q - v) / det;
        // Recovering the linear coefficient from the endpoint loses the
        // constant term when a tiny source expands by many orders of magnitude.
        let linear = ((p - u).perp_dot(v) + u.perp_dot(q - v)) / det;
        let minimum_at = if quadratic > 0. {
            (-linear / (2. * quadratic)).clamp(0., 1.)
        } else if area_ratio < 1. {
            1.
        } else {
            0.
        };
        let edge = |start: DVec2, end: DVec2| start * (1. - minimum_at) + end * minimum_at;
        let minimum_linear_area_ratio = edge(u, p).perp_dot(edge(v, q)) / det;
        if input.require_linear_orientation && minimum_linear_area_ratio <= 1e-10 {
            return Err(format!(
                "warp linear path: triangle {i} loses orientation or collapses near t={minimum_at}"
            ));
        }
        records.push(Deformation {
            area_ratio,
            stretch,
            minimum_linear_area_ratio,
            minimum_at,
        });
    }
    Ok(records)
}
