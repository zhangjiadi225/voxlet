//! Batch-local source topology checks for raw `RepairGap` and `CollapseEdge` edits.
//! Caches exact occupied sites or visible adjacency across consecutive same-kind ops
//! on the same `(representation, part, patch)`.
use crate::pipelines::surface::{Patch, Shape};
use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use voxlet_format::VoxletLimits;

const MAX_LINK_CANDIDATES: usize = 64_000_000;
const OCCUPIED_ENTRY_BYTES: usize = size_of::<[u32; 3]>() * 2;
const VERTEX_BASE_BYTES: usize =
    size_of::<String>() + size_of::<usize>() + size_of::<HashSet<usize>>();
const EDGE_ENTRY_BYTES: usize = size_of::<usize>() * 4;

type ScopeKey = (String, String, String);

fn canonical_pos_bits(pos: [f32; 3]) -> [u32; 3] {
    pos.map(|v| {
        if v == 0.0 {
            0.0_f32.to_bits()
        } else {
            v.to_bits()
        }
    })
}

fn same_scope(cached: &ScopeKey, (rep, part, patch): (&str, &str, &str)) -> bool {
    cached.0 == rep && cached.1 == part && cached.2 == patch
}

fn check_budget(used: usize, limit: usize, add: usize) -> Result<usize, String> {
    let next = used
        .checked_add(add)
        .ok_or("surface topology cache exceeds memory budget")?;
    if next > limit {
        return Err("surface topology cache exceeds memory budget".into());
    }
    Ok(next)
}

fn intern_vertex(
    ids: &mut HashMap<String, usize>,
    neighbors: &mut Vec<HashSet<usize>>,
    used: &mut usize,
    limit: usize,
    id: &str,
) -> Result<usize, String> {
    if let Some(&idx) = ids.get(id) {
        return Ok(idx);
    }
    let bytes = VERTEX_BASE_BYTES
        .checked_add(id.len())
        .ok_or("surface topology cache exceeds memory budget")?;
    *used = check_budget(*used, limit, bytes)?;
    let idx = neighbors.len();
    ids.insert(id.to_owned(), idx);
    neighbors.push(HashSet::new());
    Ok(idx)
}

#[derive(Default)]
enum State {
    #[default]
    Empty,
    Occupied {
        scope: ScopeKey,
        sites: HashSet<[u32; 3]>,
        used: usize,
        limit: usize,
    },
    Adjacency {
        scope: ScopeKey,
        ids: HashMap<String, usize>,
        neighbors: Vec<HashSet<usize>>,
    },
}

#[derive(Default)]
pub(super) struct TopologyGuard {
    state: State,
}

impl TopologyGuard {
    pub(super) fn clear(&mut self) {
        self.state = State::Empty;
    }

    pub(super) fn check_repair_gap(
        &mut self,
        scope: (&str, &str, &str),
        patch: &Patch,
        pos: [f32; 3],
    ) -> Result<(), String> {
        if !matches!(&self.state, State::Occupied { scope: s, .. } if same_scope(s, scope)) {
            self.state = State::Empty;
            let Shape::Points { points } = &patch.shape else {
                return Err("expected an explicit point patch".into());
            };
            let limit = VoxletLimits::default().max_uncompressed_bytes;
            let reserve = points
                .len()
                .checked_mul(OCCUPIED_ENTRY_BYTES)
                .ok_or("surface topology cache exceeds memory budget")?;
            check_budget(0, limit, reserve)?;
            let mut sites = HashSet::with_capacity(points.len());
            let mut used = 0;
            // Include every source sample, including erased points, so repairs cannot refill erases.
            for point in points.values() {
                if sites.insert(canonical_pos_bits(point.pos)) {
                    used = check_budget(used, limit, OCCUPIED_ENTRY_BYTES)?;
                }
            }
            self.state = State::Occupied {
                scope: (scope.0.to_owned(), scope.1.to_owned(), scope.2.to_owned()),
                sites,
                used,
                limit,
            };
        }
        let State::Occupied {
            sites, used, limit, ..
        } = &self.state
        else {
            unreachable!()
        };
        if sites.contains(&canonical_pos_bits(pos)) {
            return Err("gap midpoint is already occupied".into());
        }
        check_budget(*used, *limit, OCCUPIED_ENTRY_BYTES)?;
        Ok(())
    }

    pub(super) fn record_repair_gap(&mut self, pos: [f32; 3]) -> Result<(), String> {
        let State::Occupied {
            sites, used, limit, ..
        } = &mut self.state
        else {
            return Ok(());
        };
        let bits = canonical_pos_bits(pos);
        if !sites.contains(&bits) {
            *used = check_budget(*used, *limit, OCCUPIED_ENTRY_BYTES)?;
            sites.insert(bits);
        }
        Ok(())
    }

    pub(super) fn check_collapse_edge(
        &mut self,
        scope: (&str, &str, &str),
        patch: &Patch,
        keep: &str,
        remove: &str,
    ) -> Result<(), String> {
        if keep == remove {
            return Err("collapse endpoints must be distinct".into());
        }
        let Shape::Points { points } = &patch.shape else {
            return Err("expected an explicit point patch".into());
        };
        if !points.contains_key(keep) || !points.contains_key(remove) {
            return Err("unknown source point".into());
        }
        if !matches!(&self.state, State::Adjacency { scope: s, .. } if same_scope(s, scope)) {
            self.state = State::Empty;
            let limit = VoxletLimits::default().max_uncompressed_bytes;
            let mut used = 0;
            let mut ids = HashMap::new();
            let mut neighbors = Vec::new();
            let mut candidates_left = MAX_LINK_CANDIDATES;
            patch.visit_surface_links(&mut candidates_left, |a, b| {
                let ia = intern_vertex(&mut ids, &mut neighbors, &mut used, limit, a)?;
                let ib = intern_vertex(&mut ids, &mut neighbors, &mut used, limit, b)?;
                if !neighbors[ia].contains(&ib) {
                    used = check_budget(used, limit, EDGE_ENTRY_BYTES)?;
                    neighbors[ia].insert(ib);
                    neighbors[ib].insert(ia);
                }
                Ok(())
            })?;
            self.state = State::Adjacency {
                scope: (scope.0.to_owned(), scope.1.to_owned(), scope.2.to_owned()),
                ids,
                neighbors,
            };
        }
        let State::Adjacency { ids, neighbors, .. } = &self.state else {
            unreachable!()
        };
        let (Some(&keep_idx), Some(&remove_idx)) = (ids.get(keep), ids.get(remove)) else {
            return Err("collapse edge is unsupported".into());
        };
        let (keep_neighbors, remove_neighbors) = (&neighbors[keep_idx], &neighbors[remove_idx]);
        if !remove_neighbors.contains(&keep_idx) {
            return Err("collapse edge is unsupported".into());
        }
        if remove_neighbors
            .iter()
            .any(|&nbr| nbr != keep_idx && !keep_neighbors.contains(&nbr))
        {
            return Err("collapse would sever the surface".into());
        }
        Ok(())
    }

    pub(super) fn record_collapse_edge(&mut self, remove: &str) {
        let State::Adjacency { ids, neighbors, .. } = &mut self.state else {
            return;
        };
        let Some(idx) = ids.remove(remove) else {
            return;
        };
        for nbr in std::mem::take(&mut neighbors[idx]) {
            neighbors[nbr].remove(&idx);
        }
    }
}
