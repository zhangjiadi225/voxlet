//! Handle placement for the two independent stages. A stationary island may
//! share a mesh with a moving one. It needs its own rest reference until a
//! positive-strength seam takes over, without fixing its center in both solves.
use super::{warp, Independent};
use std::collections::BTreeMap;

/// The caller has checked all indices. A seam entry is true only when that
/// point participates in a positive-strength join. As in warp, component IDs
/// follow the lowest vertex index. Both stages share this topology.
pub(super) fn bind(
    mesh: &mut warp::Request,
    seams: &BTreeMap<usize, bool>,
) -> (Vec<usize>, Option<Independent>) {
    let n = mesh.positions.len();
    let mut driven = vec![false; n];
    for h in &mesh.handles {
        driven[h.vertex] = true;
    }
    let mut independent = mesh.handles.clone();
    let mut free_points = Vec::new();
    let mut neighbors = vec![Vec::new(); n];
    for &[a, b, c] in &mesh.triangles {
        neighbors[a].extend([b, c]);
        neighbors[b].push(a);
        neighbors[c].push(a);
    }
    let source = &mesh.positions;
    let rest = |vertex: usize| warp::Handle {
        vertex,
        target: source[vertex],
    };
    let mut seen = vec![false; n];
    let mut component = Vec::new();
    let mut sizes = Vec::new();
    for root in 0..n {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        component.clear();
        component.push(root);
        let mut i = 0;
        while i < component.len() {
            for &v in &neighbors[component[i]] {
                if !seen[v] {
                    seen[v] = true;
                    component.push(v);
                }
            }
            i += 1;
        }
        sizes.push(component.len());
        if component.iter().any(|&v| driven[v]) {
            free_points.extend(
                component
                    .iter()
                    .copied()
                    .filter(|v| !driven[*v] && seams.contains_key(v)),
            );
        } else {
            // No motion is inferred for an undriven component. A single rest
            // handle fixes its translation. Explicit higher-rank alignment
            // modes need a spanning set even for an identity transformation.
            let rest_vertices = match mesh.alignment {
                warp::Alignment::Auto | warp::Alignment::Rigid => &component[..1],
                warp::Alignment::Similarity | warp::Alignment::Affine => &component[..],
            };
            independent.extend(rest_vertices.iter().copied().map(rest));
            if !component.iter().any(|v| seams.get(v) == Some(&true)) {
                mesh.handles.extend(rest_vertices.iter().copied().map(rest));
            }
        }
    }
    for (&vertex, &active) in seams {
        if active && !driven[vertex] {
            mesh.handles.push(rest(vertex));
        }
    }
    let pass = (!free_points.is_empty()).then_some(Independent {
        handles: independent,
        free_points,
    });
    (sizes, pass)
}
