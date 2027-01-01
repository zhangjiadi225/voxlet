//! Evaluate all mutual matches before handle spacing and count limits.
//! The disc weights describe sample support, not the area of a closed mesh.
use super::{Grid, Request, Side};
use crate::shape_math::source::Point;
use glam::DVec3;
use std::collections::HashMap;

impl Side {
    pub(super) fn measure(
        origin: DVec3,
        selected: usize,
        points: &[Point<'_>],
        grid: Option<&Grid>,
        matches: impl Iterator<Item = (usize, DVec3)>,
    ) -> Result<Self, String> {
        let mut paired = vec![false; points.len()];
        let mut matched = 0usize;
        let mut covered = 0.;
        let mut normal_sum = 0.;
        let mut tangent_sum = 0.;
        for (index, delta) in matches {
            let p = &points[index];
            paired[index] = true;
            matched += 1;
            // The common factor pi cancels. Each side owns its own radius
            // and tangent plane, even when an accepted pair differs slightly.
            let weight = p.radius * p.radius;
            covered += weight;
            normal_sum += weight * delta.dot(p.n).powi(2);
            tangent_sum += weight * delta.cross(p.n).length_squared();
        }
        let mut cells = HashMap::<[i64; 3], bool>::new();
        let mut uncovered = 0.;
        let mut largest: Option<&Point<'_>> = None;
        for (p, paired) in points.iter().zip(paired) {
            if let Some(grid) = grid {
                *cells.entry(grid.cell(p.p)?).or_default() |= paired;
            }
            if !paired {
                uncovered += p.radius * p.radius;
                if largest.is_none_or(|q| p.radius > q.radius) {
                    largest = Some(p);
                }
            }
        }
        let occupied_cells = cells.len();
        let matched_cells = cells.values().filter(|&&v| v).count();
        let eligible = points.len();
        let rms = |sum: f64| (matched > 0).then(|| (sum / covered).sqrt());
        Ok(Self {
            rest_origin: origin.to_array(),
            selected,
            eligible,
            coverage: if eligible > 0 {
                Some(matched as f64 / eligible as f64)
            } else {
                None
            },
            area_coverage: if eligible > 0 {
                Some(covered / (covered + uncovered))
            } else {
                None
            },
            occupied_cells: grid.map(|_| occupied_cells),
            matched_cells: grid.map(|_| matched_cells),
            spatial_coverage: if occupied_cells > 0 {
                Some(matched_cells as f64 / occupied_cells as f64)
            } else {
                None
            },
            largest_unmatched_id: largest.map(|p| p.id.to_owned()),
            area_weighted_rms_distance: rms(normal_sum + tangent_sum),
            area_weighted_rms_normal: rms(normal_sum),
            area_weighted_rms_tangential: rms(tangent_sum),
        })
    }

    pub(super) fn sufficient(&self, input: &Request) -> bool {
        self.coverage.is_some_and(|v| v >= input.min_coverage)
            && input
                .min_area_coverage
                .is_none_or(|min| self.area_coverage.is_some_and(|v| v >= min))
            && input
                .min_spatial_coverage
                .is_none_or(|min| self.spatial_coverage.is_some_and(|v| v >= min))
    }
}
