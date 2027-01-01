//! One pass over nearby center pairs computes both directed nearest neighbors.
//! A second candidate almost as close as the first invalidates a correspondence.
use super::{Rejections, Request};
use crate::shape_math::source::Point;
use glam::DVec3;
use serde::Serialize;
use std::collections::HashMap;

const RATIO_NUM: f64 = 4.;
const RATIO_DEN: f64 = 5.;
const BUDGET: usize = 48_000_000;
const REDUCE: &str = "symmetry search budget exceeded; narrow the selection or max_distance";

#[derive(Debug, Serialize)]
pub struct Grid {
    pub origin: [f64; 3],
    pub cell_width: f64,
}

impl Grid {
    pub(super) fn new(origin: DVec3, max_distance: f64) -> Self {
        // A competing neighbor just beyond the distance cutoff can still
        // make an otherwise accepted match ambiguous.
        Self {
            origin: origin.to_array(),
            cell_width: max_distance * RATIO_DEN / RATIO_NUM,
        }
    }

    pub(super) fn cell(&self, p: DVec3) -> Result<[i64; 3], String> {
        let relative = (p - DVec3::from(self.origin)) / self.cell_width;
        if !relative.is_finite() || relative.abs().max_element() > 2_f64.powi(48) {
            return Err("selection extent too large relative to max_distance".into());
        }
        Ok(relative.floor().to_array().map(|v| v as i64))
    }
}

#[derive(Clone, Copy)]
struct Nearest {
    index: usize,
    first: f64,
    second: f64,
}

impl Nearest {
    const EMPTY: Self = Self {
        index: 0,
        first: f64::INFINITY,
        second: f64::INFINITY,
    };

    fn consider(&mut self, index: usize, squared: f64) {
        if squared < self.first {
            self.second = self.first;
            self.first = squared;
            self.index = index;
        } else {
            self.second = self.second.min(squared);
        }
    }

    fn ambiguous(&self) -> bool {
        // Compare the squared 4:5 ratio by cross multiplication. Squaring
        // rounded 0.8 incorrectly accepts exact ties such as 16 versus 25.
        self.first * RATIO_DEN.powi(2) >= self.second * RATIO_NUM.powi(2)
    }
}

pub(super) struct Match {
    pub reference: usize,
    pub target: usize,
    pub distance_squared: f64,
    pub normal_dot: f64,
    pub radius_ratio: f64,
}

pub(super) fn find(
    reference: &[Point<'_>],
    target: &[Point<'_>],
    grid: &Grid,
    input: &Request,
    rejected: &mut Rejections,
) -> Result<Vec<Match>, String> {
    if reference.is_empty() || target.is_empty() {
        rejected.too_far = reference.len();
        return Ok(Vec::new());
    }
    let cutoff = input.max_distance.powi(2);
    if cutoff == 0. {
        return Err("max_distance is too small to represent squared distances".into());
    }
    let mut bins = HashMap::<[i64; 3], Vec<usize>>::new();
    for (j, p) in target.iter().enumerate() {
        bins.entry(grid.cell(p.p)?).or_default().push(j);
    }
    let mut remaining = BUDGET;
    let mut forward = vec![Nearest::EMPTY; reference.len()];
    let mut reverse = vec![Nearest::EMPTY; target.len()];
    for (i, p) in reference.iter().enumerate() {
        let [x, y, z] = grid.cell(p.p)?;
        remaining = remaining.checked_sub(27).ok_or(REDUCE)?;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(ids) = bins.get(&[x + dx, y + dy, z + dz]) else {
                        continue;
                    };
                    remaining = remaining.checked_sub(ids.len()).ok_or(REDUCE)?;
                    for &j in ids {
                        let squared = p.p.distance_squared(target[j].p);
                        forward[i].consider(j, squared);
                        reverse[j].consider(i, squared);
                    }
                }
            }
        }
    }
    let mut pairs = Vec::new();
    for (i, near) in forward.into_iter().enumerate() {
        let j = near.index;
        if near.first > cutoff {
            rejected.too_far += 1;
            continue;
        }
        if near.ambiguous() || reverse[j].ambiguous() {
            rejected.ambiguous += 1;
            continue;
        }
        if reverse[j].index != i {
            rejected.not_mutual += 1;
            continue;
        }
        // Check orientation and sampling size *after* nearest search, never
        // substitute a more distant surface behind an incompatible neighbor.
        let a = &reference[i];
        let b = &target[j];
        let dot = a.n.dot(b.n).clamp(-1., 1.);
        if dot < input.min_normal_dot {
            rejected.normal_mismatch += 1;
            continue;
        }
        let ratio = a.radius.max(b.radius) / a.radius.min(b.radius);
        if ratio > input.max_radius_ratio {
            rejected.radius_mismatch += 1;
            continue;
        }
        pairs.push(Match {
            reference: i,
            target: j,
            distance_squared: near.first,
            normal_dot: dot,
            radius_ratio: ratio,
        });
    }
    if pairs.len().saturating_mul(input.max_controls) > BUDGET {
        return Err("reduce max_controls for this many symmetry pairs".into());
    }
    pairs.sort_unstable_by(|a, b| {
        b.distance_squared
            .total_cmp(&a.distance_squared)
            .then(a.reference.cmp(&b.reference))
    });
    Ok(pairs)
}
