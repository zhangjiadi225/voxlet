//! Dirichlet Laplacian with hard Dirichlet handles.
//! The global step is the same for an aligned rest frame or local ARAP frames.
use super::{
    alignment::{self, covariance, Alignment, ComponentFit},
    geometry::Adjacency,
    point, Request,
};
use glam::DVec2;

pub(super) struct Solution {
    pub positions: Vec<DVec2>,
    pub components: Vec<usize>,
    pub fits: Vec<ComponentFit>,
    pub steps: usize,
    pub residual: f64,
    pub update: f64,
}

fn rotation(covariance: DVec2, fallback: DVec2) -> DVec2 {
    let n = covariance.length();
    if n > 0. {
        covariance / n
    } else {
        fallback
    }
}

fn rotate(r: DVec2, v: DVec2) -> DVec2 {
    DVec2::new(r.x * v.x - r.y * v.y, r.y * v.x + r.x * v.y)
}

struct Reference {
    positions: Vec<DVec2>,
    labels: Vec<usize>,
    fits: Vec<ComponentFit>,
}

fn initialize(
    src: &[DVec2],
    dst: &mut [DVec2],
    adj: &Adjacency,
    pinned: &[bool],
    mode: Alignment,
) -> Result<Reference, String> {
    let mut labels = vec![usize::MAX; src.len()];
    let mut positions = src.to_vec();
    let mut fits = Vec::new();
    for start in 0..src.len() {
        if labels[start] != usize::MAX {
            continue;
        }
        let group = fits.len();
        let mut vertices = vec![start];
        labels[start] = group;
        let mut k = 0;
        while k < vertices.len() {
            for &(j, _) in &adj[vertices[k]] {
                if labels[j] == usize::MAX {
                    labels[j] = group;
                    vertices.push(j);
                }
            }
            k += 1;
        }
        let pins: Vec<_> = vertices.iter().copied().filter(|&i| pinned[i]).collect();
        if pins.is_empty() {
            return Err(format!(
                "warp component starting at vertex {start} has no handle"
            ));
        }
        let (from, to, matrix, fit) = alignment::fit(mode, &pins, src, dst)
            .map_err(|e| format!("warp component {group}: {e}"))?;
        fits.push(fit);
        if pins.iter().all(|&i| src[i] == dst[i]) {
            continue;
        }
        for i in vertices {
            positions[i] = matrix * (src[i] - from);
            if !pinned[i] {
                dst[i] = to + positions[i];
            }
        }
    }
    Ok(Reference {
        positions,
        labels,
        fits,
    })
}

/// Links from free vertices to handles in one connected component after
/// eliminating the handles. Separate components can pull in opposite directions.
type Boundary = Vec<(usize, usize, f64)>;

fn boundaries(adj: &Adjacency, pinned: &[bool], free: &[usize]) -> Vec<Boundary> {
    let mut result = Vec::new();
    let mut seen = pinned.to_vec();
    let mut stack = Vec::new();
    for &start in free {
        if seen[start] {
            continue;
        }
        let mut boundary = Vec::new();
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            for &(j, w) in &adj[i] {
                if w == 0. {
                    continue;
                }
                if pinned[j] {
                    boundary.push((i, j, w));
                } else if !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        result.push(boundary);
    }
    result
}

struct Laplacian<'a> {
    src: &'a [DVec2],
    adj: &'a Adjacency,
    degree: Vec<f64>,
    free: Vec<usize>,
    boundaries: Vec<Boundary>,
    remaining: usize,
    visits: usize,
}

/// A residual may arrive at a vertex several iterations after the pins
/// start moving. Compare it to the force seen on that row, even when a
/// different part of the same component carries much larger loads.
#[derive(Clone, Copy, Default)]
struct RowLimit {
    absolute: f64,
    noise: f64,
    peak: f64,
}

impl RowLimit {
    const RELATIVE: f64 = 8. * f32::EPSILON as f64;

    fn satisfied(&mut self, force: f64) -> bool {
        self.peak = self.peak.max(force);
        force <= self.absolute && force <= self.noise.max(Self::RELATIVE * self.peak)
    }
}

impl Laplacian<'_> {
    fn consume(&mut self, visits: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(visits)
            .ok_or("warp linear solver budget exhausted, separate components or add handles")?;
        Ok(())
    }

    fn wanted(&self, rotations: &[DVec2], i: usize, j: usize) -> DVec2 {
        rotate(
            (rotations[i] + rotations[j]) * 0.5,
            self.src[i] - self.src[j],
        )
    }

    fn edge(
        &self,
        dst: &[DVec2],
        rotations: &[DVec2],
        i: usize,
        j: usize,
        w: f64,
    ) -> (DVec2, f64, f64) {
        let wanted = self.wanted(rotations, i, j);
        let current = dst[i] - dst[j];
        let length = wanted.length().max(current.length());
        let force = w * (wanted - current);
        let coordinate = self.src[i].abs().max(dst[i].abs()).max_element();
        // A nearly exact stiff edge cannot mask a different force by
        // more than its own contribution to the row.
        let noise = (64. * f64::EPSILON * w.abs() * coordinate.max(length)).min(force.length());
        (force, length, noise)
    }

    /// Test a constant translation of each free block. Internal edge forces
    /// cancel exactly in this mode, so sum only links to fixed vertices.
    /// F / K is the remaining optimal translation, even with signed weights.
    fn balanced(&mut self, dst: &[DVec2], rotations: &[DVec2]) -> Result<bool, String> {
        for block in 0..self.boundaries.len() {
            self.consume(self.boundaries[block].len())?;
            let mut force = DVec2::ZERO;
            let mut stiffness = 0.;
            let mut scale = 0.0_f64;
            let mut noise = 0.;
            for &(i, j, w) in &self.boundaries[block] {
                let (contribution, length, uncertainty) = self.edge(dst, rotations, i, j, w);
                force += contribution;
                stiffness += w;
                scale = scale.max(length);
                noise += uncertainty;
            }
            if force.length() > noise && stiffness <= 0. {
                return Err("warp unresolved boundary stiffness, check the mesh".into());
            }
            if force.length() > noise + 1e-10 * scale * stiffness.max(0.) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Jacobi-preconditioned conjugate gradients on both coordinates together.
    /// Fixed rows are eliminated: the search direction is zero at every handle.
    fn solve(&mut self, dst: &mut [DVec2], rotations: &[DVec2]) -> Result<(usize, f64), String> {
        self.consume(self.visits)?;
        let mut residual = vec![DVec2::ZERO; dst.len()];
        let mut direction = residual.clone();
        let mut product = residual.clone();
        let mut limits = vec![RowLimit::default(); dst.len()];
        for &i in &self.free {
            let mut scale = 0.0_f64;
            let limit = &mut limits[i];
            for &(j, w) in &self.adj[i] {
                let (force, length, uncertainty) = self.edge(dst, rotations, i, j, w);
                residual[i] += force;
                scale = scale.max(length);
                limit.noise += uncertainty;
            }
            limit.absolute = 1e-10 * scale * self.degree[i];
            // Preserve the reduction required for an initially loaded row
            // even if the residual grows in an intermediate iteration.
            let initial = residual[i].length();
            if initial > limit.noise {
                limit.absolute = limit
                    .absolute
                    .min((RowLimit::RELATIVE * initial).max(limit.noise));
            }
        }
        let mut iterations = 0;
        let mut previous = 0.;
        loop {
            let mut maximum = 0.0_f64;
            let mut rz = 0.;
            let mut converged = true;
            for &i in &self.free {
                let degree = self.degree[i];
                let force = residual[i].length();
                maximum = maximum.max(force / degree);
                converged &= limits[i].satisfied(force);
                rz += residual[i].length_squared() / degree;
            }
            if converged && rz.is_finite() && self.balanced(dst, rotations)? {
                return Ok((iterations, maximum));
            }
            if iterations >= self.free.len() * 2 || !rz.is_finite() || rz <= 0. {
                if converged && rz.is_finite() {
                    return Err(
                        "warp free block remains out of balance, add handles or split the mesh"
                            .into(),
                    );
                }
                return Err(format!(
                    "warp linear solve did not converge, mean-neighbor residual {maximum}"
                ));
            }
            self.consume(self.visits)?;
            let beta = if iterations == 0 { 0. } else { rz / previous };
            for &i in &self.free {
                direction[i] = residual[i] / self.degree[i] + direction[i] * beta;
            }
            let mut curvature = 0.;
            for &i in &self.free {
                let mut sum = DVec2::ZERO;
                for &(j, w) in &self.adj[i] {
                    sum += w * (direction[i] - direction[j]);
                }
                product[i] = sum;
                curvature += direction[i].dot(sum);
            }
            if !curvature.is_finite() || curvature <= 0. {
                return Err("warp degenerate Laplacian, check control placement".into());
            }
            let alpha = rz / curvature;
            for &i in &self.free {
                dst[i] += direction[i] * alpha;
                residual[i] -= product[i] * alpha;
            }
            previous = rz;
            iterations += 1;
        }
    }
}

pub(super) fn solve(input: &Request, src: &[DVec2], adj: &Adjacency) -> Result<Solution, String> {
    let mut dst = src.to_vec();
    let mut pinned = vec![false; src.len()];
    let mut rotations = vec![DVec2::X; src.len()];
    for h in &input.handles {
        let target = point(h.target);
        if h.vertex >= src.len() || pinned[h.vertex] || !target.is_finite() {
            return Err(format!(
                "warp duplicate or invalid handle for vertex {}",
                h.vertex
            ));
        }
        pinned[h.vertex] = true;
        dst[h.vertex] = target;
    }
    let reference = initialize(src, &mut dst, adj, &pinned, input.alignment)?;
    let src = &reference.positions;
    let free: Vec<_> = (0..src.len()).filter(|&i| !pinned[i]).collect();
    let visits = free.iter().map(|&i| adj[i].len()).sum();
    let mut linear = Laplacian {
        src,
        adj,
        degree: adj
            .iter()
            .map(|row| row.iter().map(|&(_, w)| w).sum())
            .collect(),
        boundaries: boundaries(adj, &pinned, &free),
        free,
        visits,
        remaining: 32_000_000,
    };
    linear.consume(visits)?; // Discovering the free blocks visits each free row once.
    if linear.degree.iter().any(|d| !d.is_finite() || *d <= 0.) {
        return Err(
            "warp has an unresolved diagonal weight; check near-degenerate triangles".into(),
        );
    }
    let mut update = 0.;
    let mut steps = 0;
    let mut residual = 0.;
    for step in 0..=input.arap_steps {
        if step > 0 {
            for (i, neighbors) in adj.iter().enumerate() {
                let c = neighbors
                    .iter()
                    .map(|&(j, w)| w * covariance(src[i] - src[j], dst[i] - dst[j]))
                    .sum();
                rotations[i] = rotation(c, rotations[i]);
            }
        }
        let before = dst.clone();
        let (iterations, error) = linear.solve(&mut dst, &rotations)?;
        steps += iterations;
        residual = error;
        update = before
            .into_iter()
            .zip(&dst)
            .map(|(a, &b)| a.distance(b))
            .fold(0., f64::max);
    }
    Ok(Solution {
        positions: dst,
        components: reference.labels,
        fits: reference.fits,
        steps,
        residual,
        update,
    })
}
