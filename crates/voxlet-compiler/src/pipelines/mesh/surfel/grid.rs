//! Lock-free flat counting-sort spatial grid, incremental intrusive hash grid,
//! 30-bit 3D Morton curve encoder, and sharp mesh-edge detector for Surfel baking.

use std::collections::HashMap;

use glam::Vec3;

use super::super::types::BakedTriangle;

#[inline]
pub(crate) fn hash_cell(cx: i32, cy: i32, cz: i32, mask: usize) -> usize {
    let h = (cx as u32).wrapping_mul(73_856_093)
        ^ (cy as u32).wrapping_mul(19_349_663)
        ^ (cz as u32).wrapping_mul(83_492_791);
    ((h ^ (h >> 16)) as usize) & mask
}

#[inline]
pub(crate) fn worker_thread_count(work_items: usize) -> usize {
    if work_items < 2048 {
        return 1;
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 16)
}

/// Cache-friendly, zero-per-cell-allocation spatial hash grid built in `O(n)` via counting sort.
/// Safe to share immutably across `std::thread::scope` worker threads.
pub(crate) struct FlatSpatialGrid {
    inv_cell: f32,
    mask: usize,
    offsets: Vec<u32>,
    entries: Vec<u32>,
    cell_coords: Vec<[i32; 3]>,
}

impl FlatSpatialGrid {
    pub(crate) fn build(positions: &[Vec3], cell_size: f32) -> Self {
        let n = positions.len();
        let inv_cell = 1.0 / cell_size.max(1e-4);
        let num_buckets = (n.max(16).saturating_mul(2)).next_power_of_two();
        let mask = num_buckets - 1;

        let mut counts = vec![0u32; num_buckets];
        let mut cell_coords = Vec::with_capacity(n);
        let mut buckets = Vec::with_capacity(n);

        for p in positions {
            let cx = (p.x * inv_cell).floor() as i32;
            let cy = (p.y * inv_cell).floor() as i32;
            let cz = (p.z * inv_cell).floor() as i32;
            let b = hash_cell(cx, cy, cz, mask);
            cell_coords.push([cx, cy, cz]);
            buckets.push(b as u32);
            counts[b] += 1;
        }

        let mut offsets = vec![0u32; num_buckets + 1];
        let mut acc = 0u32;
        for b in 0..num_buckets {
            offsets[b] = acc;
            acc += counts[b];
        }
        offsets[num_buckets] = acc;

        let mut write_pos = offsets[..num_buckets].to_vec();
        let mut entries = vec![0u32; n];
        for (idx, &b) in buckets.iter().enumerate() {
            let dst = write_pos[b as usize] as usize;
            entries[dst] = idx as u32;
            write_pos[b as usize] += 1;
        }

        Self {
            inv_cell,
            mask,
            offsets,
            entries,
            cell_coords,
        }
    }

    #[inline]
    pub(crate) fn cell_of(&self, p: Vec3) -> [i32; 3] {
        [
            (p.x * self.inv_cell).floor() as i32,
            (p.y * self.inv_cell).floor() as i32,
            (p.z * self.inv_cell).floor() as i32,
        ]
    }

    #[inline]
    pub(crate) fn for_each_in_27(&self, c: [i32; 3], mut f: impl FnMut(usize)) {
        for dz in -1..=1 {
            let Some(nz) = c[2].checked_add(dz) else { continue };
            for dy in -1..=1 {
                let Some(ny) = c[1].checked_add(dy) else { continue };
                for dx in -1..=1 {
                    let Some(nx) = c[0].checked_add(dx) else { continue };
                    let b = hash_cell(nx, ny, nz, self.mask);
                    let start = self.offsets[b] as usize;
                    let end = self.offsets[b + 1] as usize;
                    for &raw_idx in &self.entries[start..end] {
                        let idx = raw_idx as usize;
                        if self.cell_coords[idx] == [nx, ny, nz] {
                            f(idx);
                        }
                    }
                }
            }
        }
    }
}

/// Incremental intrusive-list spatial hash grid for blue-noise pruning:
/// only 3 flat allocations total (`heads`, `next`, `coords`), zero per-cell `Vec` churn.
pub(crate) struct IntrusiveSpatialGrid {
    inv_cell: f32,
    mask: usize,
    heads: Vec<u32>,
    next: Vec<u32>,
    coords: Vec<[i32; 3]>,
}

impl IntrusiveSpatialGrid {
    pub(crate) fn with_capacity(max_items: usize, cell_size: f32) -> Self {
        let num_buckets = (max_items.max(16).saturating_mul(2)).next_power_of_two();
        Self {
            inv_cell: 1.0 / cell_size.max(1e-4),
            mask: num_buckets - 1,
            heads: vec![u32::MAX; num_buckets],
            next: Vec::with_capacity(max_items),
            coords: Vec::with_capacity(max_items),
        }
    }

    #[inline]
    pub(crate) fn cell_of(&self, p: Vec3) -> [i32; 3] {
        [
            (p.x * self.inv_cell).floor() as i32,
            (p.y * self.inv_cell).floor() as i32,
            (p.z * self.inv_cell).floor() as i32,
        ]
    }

    #[inline]
    pub(crate) fn insert(&mut self, item_idx: u32, c: [i32; 3]) {
        let b = hash_cell(c[0], c[1], c[2], self.mask);
        let prev = self.heads[b];
        self.heads[b] = item_idx;
        self.next.push(prev);
        self.coords.push(c);
    }

    #[inline]
    pub(crate) fn any_in_27(&self, c: [i32; 3], mut pred: impl FnMut(usize) -> bool) -> bool {
        for dz in -1..=1 {
            let nz = c[2] + dz;
            for dy in -1..=1 {
                let ny = c[1] + dy;
                for dx in -1..=1 {
                    let nx = c[0] + dx;
                    let b = hash_cell(nx, ny, nz, self.mask);
                    let mut cur = self.heads[b];
                    while cur != u32::MAX {
                        let idx = cur as usize;
                        if self.coords[idx] == [nx, ny, nz] && pred(idx) {
                            return true;
                        }
                        cur = self.next[idx];
                    }
                }
            }
        }
        false
    }
}

#[inline]
fn part1by2_10bit(mut x: u32) -> u32 {
    x &= 0x3FF;
    x = (x ^ (x << 16)) & 0x0300_00FF;
    x = (x ^ (x << 8)) & 0x0300_F00F;
    x = (x ^ (x << 4)) & 0x030C_30C3;
    x = (x ^ (x << 2)) & 0x0924_9249;
    x
}

/// 30-bit 3D Morton Z-order curve code from normalized `[0..1]` coordinates (10 bits per axis).
#[inline]
pub(crate) fn morton3d_normalized(p: Vec3, bmin: Vec3, inv_span: Vec3) -> u32 {
    let qx = (((p.x - bmin.x) * inv_span.x).clamp(0.0, 1.0) * 1023.0).round() as u32;
    let qy = (((p.y - bmin.y) * inv_span.y).clamp(0.0, 1.0) * 1023.0).round() as u32;
    let qz = (((p.z - bmin.z) * inv_span.z).clamp(0.0, 1.0) * 1023.0).round() as u32;
    part1by2_10bit(qx) | (part1by2_10bit(qy) << 1) | (part1by2_10bit(qz) << 2)
}

#[inline]
pub(crate) fn point_to_segment_dist(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-8 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Detects sharp geometric crease edges (>~38° dihedral angle) and open boundary edges
/// across triangles in scaled model space. Returns `[edge_01, edge_12, edge_20]` per triangle.
pub(crate) fn detect_sharp_triangle_edges(
    tris: &[BakedTriangle],
    origin_offset: Vec3,
    scale: f32,
) -> Vec<[bool; 3]> {
    type QuantVert = [i32; 3];
    type EdgeKey = (QuantVert, QuantVert);

    let quant_v = |p: Vec3| -> QuantVert {
        let q = (p - origin_offset) * scale * 64.0;
        [q.x.round() as i32, q.y.round() as i32, q.z.round() as i32]
    };
    let make_edge = |a: QuantVert, b: QuantVert| -> EdgeKey {
        if a <= b { (a, b) } else { (b, a) }
    };

    let mut edge_info: HashMap<EdgeKey, (u16, Vec3, bool)> =
        HashMap::with_capacity(tris.len() * 2);
    let mut tri_keys: Vec<[[i32; 3]; 3]> = Vec::with_capacity(tris.len());

    for tri in tris {
        let k0 = quant_v(tri.pos[0]);
        let k1 = quant_v(tri.pos[1]);
        let k2 = quant_v(tri.pos[2]);
        tri_keys.push([k0, k1, k2]);

        let p0 = (tri.pos[0] - origin_offset) * scale;
        let p1 = (tri.pos[1] - origin_offset) * scale;
        let p2 = (tri.pos[2] - origin_offset) * scale;
        let fnrm = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Z);

        for (a, b) in [(k0, k1), (k1, k2), (k2, k0)] {
            if a == b {
                continue;
            }
            let ek = make_edge(a, b);
            edge_info
                .entry(ek)
                .and_modify(|(cnt, first_n, sharp)| {
                    *cnt = cnt.saturating_add(1);
                    if first_n.dot(fnrm) < 0.78 {
                        *sharp = true;
                    }
                })
                .or_insert((1, fnrm, false));
        }
    }

    let mut out = Vec::with_capacity(tris.len());
    for ks in &tri_keys {
        let check = |a: [i32; 3], b: [i32; 3]| -> bool {
            if a == b {
                return false;
            }
            edge_info
                .get(&make_edge(a, b))
                .map(|&(cnt, _, sharp)| sharp || cnt == 1)
                .unwrap_or(false)
        };
        out.push([
            check(ks[0], ks[1]),
            check(ks[1], ks[2]),
            check(ks[2], ks[0]),
        ]);
    }
    out
}
