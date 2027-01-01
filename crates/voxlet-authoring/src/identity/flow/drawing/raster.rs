//! Separable 2D local flow warp with exact destination-to-source provenance.
use crate::identity::DrawingFlow;
use std::{collections::BTreeSet, mem::size_of};

#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

/// Peak workspace bytes allocated inside `warp` for `size` and `core_len` seeds.
pub(super) fn workspace_bytes(size: [u32; 2], core_len: usize) -> usize {
    let width = size[0] as usize;
    let height = size[1] as usize;
    let total = width.saturating_mul(height);
    // Live across a pass: walkable mask, linear core indices, current mapping, and u16 distances.
    let fixed = total
        .saturating_mul(size_of::<bool>() + size_of::<usize>() + size_of::<u16>())
        .saturating_add(core_len.saturating_mul(size_of::<usize>()));
    // Peak scratch per pass: BFS queue vs. second mapping + displaced centers along longest axis.
    let bfs = total.saturating_mul(size_of::<usize>());
    let axis = total
        .saturating_mul(size_of::<usize>())
        .saturating_add(width.max(height).saturating_mul(size_of::<f64>()));
    fixed.saturating_add(bfs.max(axis))
}

pub(super) fn warp(
    size: [u32; 2],
    pixels: &[[u8; 4]],
    cells: &[[u16; 2]],
    protected: &BTreeSet<[u16; 2]>,
    control: &DrawingFlow,
) -> Result<Vec<usize>, String> {
    if size[0] == 0 || size[1] == 0 {
        return Err("drawing flow requires non-empty drawing dimensions".into());
    }
    let width = usize::try_from(size[0]).map_err(|_| "drawing width exceeds addressable size")?;
    let height = usize::try_from(size[1]).map_err(|_| "drawing height exceeds addressable size")?;
    let total = width
        .checked_mul(height)
        .ok_or("drawing size exceeds addressable size")?;
    if pixels.len() != total {
        return Err("pixel buffer length does not match drawing size".into());
    }
    if cells.is_empty() {
        return Err("drawing flow requires at least one selected cell".into());
    }
    if control.radius == 0 {
        return Err("drawing flow radius must be positive".into());
    }
    if control.delta == [0, 0] {
        return Err("drawing flow moves no selected pixels".into());
    }

    let mut walkable: Vec<bool> = pixels.iter().map(|px| px[3] != 0).collect();
    for &[px, py] in protected {
        if u32::from(px) < size[0] && u32::from(py) < size[1] {
            walkable[usize::from(py) * width + usize::from(px)] = false;
        }
    }

    let mut core = Vec::with_capacity(cells.len());
    for &[x, y] in cells {
        if u32::from(x) >= size[0] || u32::from(y) >= size[1] {
            return Err("flow core cell outside drawing bounds".into());
        }
        core.push(usize::from(y) * width + usize::from(x));
    }

    let mut mapping: Vec<usize> = (0..total).collect();
    if control.delta[0] != 0 {
        let dist = bfs_distances(size, &walkable, &core, control.radius)?;
        mapping = warp_axis(
            size,
            &dist,
            control.radius,
            Axis::Horizontal,
            control.delta[0],
            &mapping,
        )?;
        if control.delta[1] != 0 {
            for idx in &mut core {
                let x = *idx % width;
                let moved = x as i64 + i64::from(control.delta[0]);
                let nx = usize::try_from(moved)
                    .ok()
                    .filter(|&nx| nx < width)
                    .ok_or("translated core x coordinate out of bounds")?;
                *idx = *idx - x + nx;
            }
        }
    }

    if control.delta[1] != 0 {
        let dist = bfs_distances(size, &walkable, &core, control.radius)?;
        mapping = warp_axis(
            size,
            &dist,
            control.radius,
            Axis::Vertical,
            control.delta[1],
            &mapping,
        )?;
    }

    Ok(mapping)
}

fn bfs_distances(
    size: [u32; 2],
    walkable: &[bool],
    seeds: &[usize],
    radius: u16,
) -> Result<Vec<u16>, String> {
    let width = size[0] as usize;
    let total = walkable.len();
    let mut dist = vec![radius; total];
    // Each cell is enqueued at most once (when `dist[idx] == radius`), keeping capacity exact.
    let mut queue = Vec::with_capacity(total);

    for &idx in seeds {
        if idx >= total {
            return Err("flow core cell outside drawing bounds".into());
        }
        if !walkable[idx] {
            return Err("flow core cell is transparent or protected".into());
        }
        if dist[idx] == radius {
            dist[idx] = 0;
            queue.push(idx);
        }
    }

    let mut head = 0usize;
    while head < queue.len() {
        let idx = queue[head];
        head += 1;
        // Every queued cell has dist < radius <= u16::MAX, so + 1 cannot overflow.
        let next_d = dist[idx] + 1;
        if next_d >= radius {
            continue;
        }
        let x = idx % width;
        let neighbors = [
            (x > 0).then(|| idx - 1),
            (x + 1 < width).then(|| idx + 1),
            (idx >= width).then(|| idx - width),
            (idx < total - width).then(|| idx + width),
        ];
        for nidx in neighbors.into_iter().flatten() {
            if walkable[nidx] && dist[nidx] == radius {
                dist[nidx] = next_d;
                queue.push(nidx);
            }
        }
    }

    Ok(dist)
}

fn warp_axis(
    size: [u32; 2],
    dist: &[u16],
    radius: u16,
    axis: Axis,
    delta: i32,
    prev: &[usize],
) -> Result<Vec<usize>, String> {
    let width = size[0] as usize;
    let height = size[1] as usize;
    let radius_f = f64::from(radius);
    let delta_f = f64::from(delta);
    let delta_i = i64::from(delta);

    let (outer_len, inner_len) = match axis {
        Axis::Horizontal => (height, width),
        Axis::Vertical => (width, height),
    };
    let index = |outer: usize, inner: usize| match axis {
        Axis::Horizontal => outer * width + inner,
        Axis::Vertical => inner * width + outer,
    };

    let mut out = prev.to_vec();
    let mut displaced = Vec::with_capacity(inner_len);

    for outer in 0..outer_len {
        let mut cursor = 0usize;
        while cursor < inner_len {
            if dist[index(outer, cursor)] >= radius {
                cursor += 1;
                continue;
            }
            let run_start = cursor;
            while cursor < inner_len && dist[index(outer, cursor)] < radius {
                cursor += 1;
            }
            let run_end = cursor;

            displaced.clear();
            for p in run_start..run_end {
                let d = dist[index(outer, p)];
                if d == 0 {
                    let dst = p as i64 + delta_i;
                    if dst < run_start as i64 || dst >= run_end as i64 {
                        return Err(
                            "drawing flow would cross transparent, pinned, or out-of-bounds pixels"
                                .into(),
                        );
                    }
                }
                let center = p as f64 + delta_f * super::super::weight(f64::from(d), radius_f);
                if displaced
                    .last()
                    .is_some_and(|&prev_center| center <= prev_center)
                {
                    return Err("drawing flow folded active pixels".into());
                }
                displaced.push(center);
            }

            // Monotone two-pointer nearest resampling. Strictly increasing `displaced`
            // guarantees unimodal distance, and `<` breaks ties toward lower original index.
            let mut k = 0usize;
            let run_len = displaced.len();
            for q in run_start..run_end {
                let q_f = q as f64;
                while k + 1 < run_len && (displaced[k + 1] - q_f).abs() < (displaced[k] - q_f).abs()
                {
                    k += 1;
                }
                let src_coord = run_start + k;
                let expected_core = q as i64 - delta_i;
                if (run_start as i64..run_end as i64).contains(&expected_core)
                    && dist[index(outer, expected_core as usize)] == 0
                    && src_coord != expected_core as usize
                {
                    return Err("drawing flow failed to preserve translated core pixel".into());
                }
                out[index(outer, q)] = prev[index(outer, src_coord)];
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::warp;
    use crate::identity::DrawingFlow;
    use std::collections::BTreeSet;

    fn solid_pixels(w: u32, h: u32) -> Vec<[u8; 4]> {
        vec![[255, 255, 255, 255]; (w * h) as usize]
    }

    #[test]
    fn rejects_invalid_and_empty_inputs() {
        let px = solid_pixels(3, 1);
        let empty = BTreeSet::new();
        let flow = DrawingFlow {
            delta: [1, 0],
            radius: 2,
        };

        assert!(warp([0, 1], &[], &[[0, 0]], &empty, &flow).is_err());
        assert!(warp([3, 1], &px[..2], &[[0, 0]], &empty, &flow).is_err());
        assert!(warp([3, 1], &px, &[], &empty, &flow).is_err());
        assert!(warp(
            [3, 1],
            &px,
            &[[0, 0]],
            &empty,
            &DrawingFlow {
                delta: [1, 0],
                radius: 0,
            },
        )
        .is_err());
        assert!(warp(
            [3, 1],
            &px,
            &[[0, 0]],
            &empty,
            &DrawingFlow {
                delta: [0, 0],
                radius: 2,
            },
        )
        .is_err());
        assert!(warp([3, 1], &px, &[[3, 0]], &empty, &flow).is_err());

        let mut with_gap = px.clone();
        with_gap[0][3] = 0;
        assert!(warp([3, 1], &with_gap, &[[0, 0]], &empty, &flow).is_err());

        let protected = BTreeSet::from([[0, 0]]);
        assert!(warp([3, 1], &px, &[[0, 0]], &protected, &flow).is_err());
    }

    #[test]
    fn pinned_and_transparent_boundaries_block_crossing_without_bleeding() {
        let px = solid_pixels(5, 1);
        let pinned = BTreeSet::from([[2, 0]]);

        // Cannot cross a pinned cell.
        assert!(warp(
            [5, 1],
            &px,
            &[[1, 0]],
            &pinned,
            &DrawingFlow {
                delta: [1, 0],
                radius: 3,
            },
        )
        .is_err());

        // Moving away from the pinned cell keeps the pinned cell and beyond untouched.
        let away_pinned = warp(
            [5, 1],
            &px,
            &[[1, 0]],
            &pinned,
            &DrawingFlow {
                delta: [-1, 0],
                radius: 3,
            },
        )
        .expect("flow away from pinned cell should succeed");
        assert_eq!(away_pinned[0], 1);
        assert_eq!(away_pinned[2], 2);
        assert_eq!(away_pinned[3], 3);
        assert_eq!(away_pinned[4], 4);

        // Transparent gap behaves identically: cannot cross and never bleeds.
        let mut with_gap = px;
        with_gap[2][3] = 0;
        let empty = BTreeSet::new();
        assert!(warp(
            [5, 1],
            &with_gap,
            &[[1, 0]],
            &empty,
            &DrawingFlow {
                delta: [1, 0],
                radius: 3,
            },
        )
        .is_err());

        let away_gap = warp(
            [5, 1],
            &with_gap,
            &[[1, 0]],
            &empty,
            &DrawingFlow {
                delta: [-1, 0],
                radius: 3,
            },
        )
        .expect("flow away from transparent gap should succeed");
        assert_eq!(away_gap[0], 1);
        assert_eq!(away_gap[2], 2);
        assert_eq!(away_gap[3], 3);
        assert_eq!(away_gap[4], 4);
    }

    #[test]
    fn diagonal_warp_composes_separable_passes_and_preserves_core() {
        let px = solid_pixels(5, 5);
        let empty = BTreeSet::new();
        let map = warp(
            [5, 5],
            &px,
            &[[2, 2]],
            &empty,
            &DrawingFlow {
                delta: [1, 1],
                radius: 3,
            },
        )
        .expect("diagonal flow should succeed");

        assert_eq!(map.len(), 25);
        // Core pixel (2, 2) must survive at (3, 3) after horizontal then vertical composition.
        assert_eq!(map[3 * 5 + 3], 2 * 5 + 2);
        // Corner (0, 0) lies outside both BFS radii and stays untouched.
        assert_eq!(map[0], 0);
        // Active neighbors follow the displacement without inventing out-of-range indices.
        assert!(map.iter().all(|&src| src < 25));
        assert!(map
            .iter()
            .enumerate()
            .any(|(dst, &src)| dst != 3 * 5 + 3 && dst != src));
    }

    #[test]
    fn rejects_monotonic_fold_within_active_run() {
        let px = solid_pixels(6, 1);
        let empty = BTreeSet::new();
        // Destination x=4 stays inside active run [0, 5), isolating the fold check.
        let err = warp(
            [6, 1],
            &px,
            &[[0, 0]],
            &empty,
            &DrawingFlow {
                delta: [4, 0],
                radius: 5,
            },
        )
        .expect_err("steep displacement within active run must fold and fail");
        assert!(err.contains("fold"));
    }

    #[test]
    fn nearest_resample_matches_monotone_centers_with_lower_index_ties() {
        let px = solid_pixels(5, 1);
        let empty = BTreeSet::new();
        let map = warp(
            [5, 1],
            &px,
            &[[2, 0]],
            &empty,
            &DrawingFlow {
                delta: [1, 0],
                radius: 3,
            },
        )
        .expect("1D stretch flow should succeed");

        let centers: Vec<f64> = (0..5usize)
            .map(|p| {
                let d = p.abs_diff(2) as f64;
                p as f64 + super::super::super::weight(d, 3.0)
            })
            .collect();
        for (q, &chosen) in map.iter().enumerate() {
            let best_dist = (centers[chosen] - q as f64).abs();
            for (other, &center) in centers.iter().enumerate() {
                let dist = (center - q as f64).abs();
                if other < chosen {
                    assert!(
                        best_dist < dist,
                        "tie at {q} should prefer {other} over {chosen}"
                    );
                } else {
                    assert!(best_dist <= dist, "chosen {chosen} was not nearest at {q}");
                }
            }
        }
        assert_eq!(map[3], 2);
    }
}
