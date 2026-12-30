//! Only uniquely owned, layout-compatible point buffers can be written in place.
//! A retained morph endpoint must continue drawing the original samples.
use super::{AssetRef, SurfelAsset};
use std::ops::Range;

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct SurfaceUpload {
    pub unchanged: usize,
    pub patched: usize,
    pub allocated: usize,
    pub point_writes: usize,
    pub point_bytes: usize,
}

fn changed<'a, T: PartialEq>(
    old: &'a [T],
    new: &'a [T],
) -> impl Iterator<Item = Range<usize>> + 'a {
    let mut i = 0;
    std::iter::from_fn(move || {
        // Skip long identical runs with a bulk comparison, then inspect only
        // the boundary block to find the exact first dirty point.
        const BLOCK: usize = 1024;
        while i + BLOCK <= new.len() && old[i..i + BLOCK] == new[i..i + BLOCK] {
            i += BLOCK;
        }
        while i < new.len() && old[i] == new[i] {
            i += 1;
        }
        let first = i;
        while i < new.len() && old[i] != new[i] {
            i += 1;
        }
        (first < i).then_some(first..i)
    })
}

// Bound the number of temporary queue allocations for fragmented strokes.
const MAX_WRITES: usize = 64;

impl crate::VoxletGpuRenderer {
    /// Update material words on a resident editable surface. Supply all changed
    /// indices in ascending order with their old values. A missing, shared or
    /// stale buffer requires a regular editable upload. Rejection writes nothing.
    pub fn try_patch_surface_materials(
        &mut self,
        surface: usize,
        next: &SurfelAsset,
        prior: &[(usize, [u32; 4])],
    ) -> Option<SurfaceUpload> {
        self.try_patch_surface_batch([(surface, next, prior)])
    }

    /// Patch multiple surfaces as one edit. Surface indices and the old words
    /// within each surface must be strictly increasing. On any rejection every
    /// CPU mirror and GPU buffer still contains its original data.
    pub fn try_patch_surface_batch<'a>(
        &mut self,
        patches: impl IntoIterator<Item = (usize, &'a SurfelAsset, &'a [(usize, [u32; 4])])>,
    ) -> Option<SurfaceUpload> {
        let mut remaining = self.surfel_state.assets.as_mut_slice();
        let mut base = 0;
        let mut ready = Vec::new();
        for (surface, next, prior) in patches {
            // Keep exclusive references through the write pass. A retained
            // endpoint on even the last surface rejects the entire batch.
            let (slot, rest) = remaining
                .get_mut(surface.checked_sub(base)?..)?
                .split_first_mut()?;
            remaining = rest;
            base = surface + 1;
            let asset = AssetRef::get_mut(slot)?;
            let old = asset.source.as_mut()?;
            let ranges = material_ranges(old, next, prior)?;
            ready.push((old, &asset.points_buf, next, prior, ranges));
        }
        if ready.is_empty() {
            return None;
        }
        let mut stats = SurfaceUpload {
            patched: ready.len(),
            ..Default::default()
        };
        for (old, buffer, next, prior, ranges) in ready {
            for &(i, _) in prior {
                old.points[i] = next.points[i];
            }
            for range in ranges {
                stats.write(&self.queue, buffer, &old.points, range);
            }
        }
        // Particle records include source colors, even at a paused pose.
        self.surfel_state.pose_revision = self.surfel_state.pose_revision.wrapping_add(1);
        Some(stats)
    }
}

fn material_ranges(
    old: &SurfelAsset,
    next: &SurfelAsset,
    prior: &[(usize, [u32; 4])],
) -> Option<Vec<Range<usize>>> {
    if old.id != next.id || old.points.len() != next.points.len() || prior.is_empty() {
        return None;
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for &(i, word) in prior {
        let updated = next.points.get(i)?;
        if old.points[i] != word
            || updated[..2] != word[..2]
            || (updated[3] ^ word[3]) & 0xffff != 0
        {
            return None;
        }
        // Bound fragmentation by extending the last write through any
        // remaining gaps. The mirror preserves unchanged bytes in them.
        let full = ranges.len() == MAX_WRITES;
        match ranges.last_mut() {
            Some(last) if i < last.end => return None,
            Some(last) if i == last.end || full => last.end = i + 1,
            _ => ranges.push(i..i + 1),
        }
    }
    Some(ranges)
}

impl SurfaceUpload {
    fn write(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        points: &[[u32; 4]],
        range: Range<usize>,
    ) {
        let start = range.start;
        let bytes = bytemuck::cast_slice(&points[range]);
        queue.write_buffer(buffer, (start * 16) as u64, bytes);
        self.point_writes += 1;
        self.point_bytes += bytes.len();
    }
    pub(super) fn retain(
        &mut self,
        handle: &mut AssetRef,
        next: &SurfelAsset,
        queue: &wgpu::Queue,
    ) -> bool {
        if handle.source.as_ref() == Some(next) {
            self.unchanged += 1;
            return true;
        }
        let Some(asset) = AssetRef::get_mut(handle) else {
            return false;
        };
        let Some(old) = &mut asset.source else {
            return false;
        };
        if old.points.len() != next.points.len()
            || old.skin != next.skin
            || old.morph_table != next.morph_table
        {
            return false;
        }
        // One queue write per contiguous edit. Dense alternating edits should not
        // turn into hundreds of thousands of staging allocations.
        let ranges: Vec<_> = changed(&old.points, &next.points)
            .take(MAX_WRITES + 1)
            .collect();
        if ranges.len() > MAX_WRITES {
            return false;
        }
        for range in ranges {
            self.write(queue, &asset.points_buf, &next.points, range.clone());
            old.points[range.clone()].copy_from_slice(&next.points[range]);
        }
        asset.bounds_min = next.bounds_min;
        asset.bounds_max = next.bounds_max;
        asset.radius_scale = next.radius_scale;
        asset.surface_area = next.surface_area;
        asset.double_sided = next.double_sided;
        asset.unlit_shading = next.unlit_shading;
        asset.lod_levels.clone_from(&next.lod_levels);
        if old != next {
            old.clone_from(next);
        }
        self.patched += 1;
        true
    }
}

#[test]
fn ranges_are_coalesced_and_include_both_ends() {
    assert_eq!(
        changed(&[0; 7], &[1, 1, 0, 1, 0, 0, 1]).collect::<Vec<_>>(),
        [0..2, 3..4, 6..7]
    );
    assert_eq!(changed(&[1; 7], &[1; 7]).count(), 0);
}
