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

impl SurfaceUpload {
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
        const MAX_WRITES: usize = 64;
        let ranges: Vec<_> = changed(&old.points, &next.points)
            .take(MAX_WRITES + 1)
            .collect();
        if ranges.len() > MAX_WRITES {
            return false;
        }
        for range in ranges {
            let bytes = bytemuck::cast_slice(&next.points[range.clone()]);
            queue.write_buffer(&asset.points_buf, (range.start * 16) as u64, bytes);
            old.points[range.clone()].copy_from_slice(&next.points[range]);
            self.point_writes += 1;
            self.point_bytes += bytes.len();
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
