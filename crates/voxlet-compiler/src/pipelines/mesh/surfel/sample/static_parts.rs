//! The explicit static copy keeps source instances and their primitive addresses.
//! Normal mesh playback and animated imports do not request either adjustment.
use super::{BakedTriangle, CandidateSurfel};
use crate::pipelines::mesh::AlphaMode;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

// An explicitly selected static instance may be entirely inside another
// shell. Only restore instances with zero surviving triangles: a selection
// that could already succeed must keep the identical mask and sample order.
// This is eligibility, not a sample guarantee. The original area, material,
// budget and pruning rules still apply, as does the final per-node proof.
pub(super) fn retain_enclosed_instances(
    tris: &[BakedTriangle],
    keep: &mut [bool],
    selected: &BTreeSet<usize>,
) {
    let mut enclosed = selected.clone();
    for (tri, &kept) in tris.iter().zip(keep.iter()) {
        // Glass uses a playback material substitute that skips the alpha
        // cutoff. Do not turn a possibly transparent insert into a solid.
        if kept || tri.is_glass {
            if let Some(src) = tri.provenance {
                enclosed.remove(&src.node_idx);
            }
            if enclosed.is_empty() {
                return;
            }
        }
    }
    for (tri, kept) in tris.iter().zip(keep) {
        if tri
            .provenance
            .is_some_and(|src| enclosed.contains(&src.node_idx))
        {
            *kept = true;
        }
    }
}

// A larger neighboring surface can win every spacing conflict with a small
// primitive. Only use unspent slots after pruning, and only on nodes already
// sampled. This cannot rescue a missing node or create samples on filtered
// faces. The candidate retains its real source triangle, material and weights.
pub(super) fn retain_pruned_primitives(
    tris: &[BakedTriangle],
    candidates: &[CandidateSurfel],
    kept: &mut Vec<usize>,
    max_keep: usize,
) {
    let room = max_keep - kept.len();
    if room == 0 {
        return;
    }
    let mut covered: HashMap<usize, HashSet<usize>> = HashMap::new();
    for &i in kept.iter() {
        if let Some(src) = tris[candidates[i].source_triangle as usize].provenance {
            covered
                .entry(src.node_idx)
                .or_default()
                .insert(src.primitive_idx);
        }
    }

    // One mesh per node. Source order breaks budget ties across instances.
    // Within a primitive prefer a point away from sharp edges and boundaries.
    let mut missing = BTreeMap::new();
    for (i, point) in candidates.iter().enumerate() {
        let tri = &tris[point.source_triangle as usize];
        let Some(src) = tri.provenance else { continue };
        let Some(primitives) = covered.get(&src.node_idx) else {
            continue;
        };
        if primitives.contains(&src.primitive_idx)
            || tri.is_glass
            || tri.alpha_mode != AlphaMode::Opaque
        {
            continue;
        }
        let best = missing
            .entry((src.node_idx, src.primitive_idx))
            .or_insert(i);
        if point.sharp_edge_dist > candidates[*best].sharp_edge_dist {
            *best = i;
        }
    }
    kept.extend(missing.into_values().take(room));
}
