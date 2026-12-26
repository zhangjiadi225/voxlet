//! Progressive detail is assigned before packing so identity, geometry and skin
//! share a single permutation. Never let a neighboring patch absorb a small part.
use super::{generate::Samples, neighborhood::Grid};
use glam::Vec3;
use voxlet_format::UnpackedSurfel;

impl Samples {
    pub(super) fn rank_tiers(&mut self) -> Result<(), String> {
        let depth = self
            .points
            .len()
            .div_ceil(4_000)
            .next_power_of_two()
            .ilog2() as u8;
        let mut start = 0;
        for patch in self.refs.chunk_by(|a, b| a.patch == b.patch) {
            let end = start + patch.len();
            let ranks = &mut self.ranks[start..end];
            if ranks[0] == u8::MAX && depth > 0 {
                rank_patch(&self.points[start..end], ranks, depth)?;
            } else {
                for rank in ranks {
                    *rank = (*rank).min(depth);
                }
            }
            start = end;
        }
        Ok(())
    }
}

/// Keep the coarser representatives and fill uncovered sample centers at
/// each finer tier. The original order within a point patch is stable by ID.
fn rank_patch(points: &[UnpackedSurfel], ranks: &mut [u8], depth: u8) -> Result<(), String> {
    let radius = points.iter().map(|p| p.radius).fold(0., f32::max);
    ranks.fill(0);
    for level in (1..=depth).rev() {
        let gain = ((1u32 << level) as f32).sqrt();
        let mut grid = Grid::new(radius * gain)?;
        for (i, &rank) in ranks.iter().enumerate() {
            if rank > level {
                grid.insert(points[i].pos.into(), i);
            }
        }
        for (i, p) in points.iter().enumerate() {
            if ranks[i] != 0 {
                continue;
            }
            let pos = Vec3::from(p.pos);
            let covered = grid.nearby(pos).any(|j| {
                let q = &points[j];
                let delta = pos - Vec3::from(q.pos);
                let normal = Vec3::from(q.normal);
                normal.dot(Vec3::from(p.normal)) >= 0.8
                    && delta.dot(normal).abs() <= 0.2 * p.radius.min(q.radius)
                    && delta.length_squared() <= (q.radius * gain).powi(2)
            });
            if !covered {
                ranks[i] = level;
                grid.insert(pos, i);
            }
        }
    }
    Ok(())
}
