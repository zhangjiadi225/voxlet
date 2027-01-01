//! Build the static edge index once. Only the selected part can contribute
//! a stationary anchor. Names in diagnostics always belong to source patches.
use super::{EdgeGuard, Endpoint, Point};
use glam::{DVec3, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::pipelines::surface::{Patch, Shape};
use voxlet_format::VoxletLimits;

type Key<'a> = (&'a str, &'a str);

pub(super) struct Node<'a> {
    pub(super) key: Key<'a>,
    pub rest: DVec3,
}

impl Node<'_> {
    pub fn address(&self) -> Endpoint {
        Endpoint {
            patch: self.key.0.into(),
            point_id: self.key.1.into(),
        }
    }
}

pub(super) struct Graph<'a> {
    pub nodes: Vec<Node<'a>>,
    pub moving: usize,
    pub links: Vec<[u32; 2]>,
    pub boundary_links: usize,
}

impl<'a> Graph<'a> {
    pub fn new(
        guard: &EdgeGuard,
        points: &[Point<'a>],
        patches: &'a BTreeMap<String, Patch>,
    ) -> Result<Self, String> {
        let nodes: Vec<_> = points
            .iter()
            .map(|p| Node {
                key: (p.patch, p.id),
                rest: p.p,
            })
            .collect();
        let moving = nodes.len();
        let mut index = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.key, i))
            .collect::<BTreeMap<_, _>>();
        let mut graph = Self {
            nodes,
            moving,
            links: Vec::new(),
            boundary_links: 0,
        };
        let limits = VoxletLimits::default();
        let max_links = limits.max_uncompressed_bytes / (4 * std::mem::size_of::<[u32; 2]>());
        let mut link = |a: Key<'_>, b: Key<'_>| -> Result<(), String> {
            let ia = index.get(&a).copied();
            let ib = index.get(&b).copied();
            if ia.is_none_or(|i| i >= moving) && ib.is_none_or(|i| i >= moving) {
                if guard.pairs.is_some() {
                    return Err("edge misses the selected region".into());
                }
                return Ok(());
            }
            if graph.links.len() >= max_links {
                return Err(
                    "rest link budget exceeded; narrow the selection or provide explicit pairs"
                        .into(),
                );
            }
            let mut resolve = |key: Key<'_>, id: Option<usize>| -> Result<usize, String> {
                if let Some(i) = id {
                    return Ok(i);
                }
                if graph.nodes.len() >= limits.max_surfel_points_per_asset {
                    return Err("edge anchors exceed the point budget".into());
                }
                let (name, patch) = patches.get_key_value(key.0).ok_or("unknown fixed patch")?;
                let Shape::Points { points } = &patch.shape else {
                    return Err("fixed edges require named samples".into());
                };
                let (point_id, _) = points.get_key_value(key.1).ok_or("unknown edge anchor")?;
                let (p, visible, _) = patch.point(point_id)?;
                if !visible {
                    return Err("an erased sample cannot anchor an edge".into());
                }
                let rest =
                    (Vec3::from(patch.center) + patch.rotation() * Vec3::from(p.pos)).as_dvec3();
                let i = graph.nodes.len();
                let key = (name.as_str(), point_id.as_str());
                graph.nodes.push(Node { key, rest });
                index.insert(key, i);
                Ok(i)
            };
            let i = resolve(a, ia)?;
            let j = resolve(b, ib)?;
            let size = graph.nodes[i].rest.distance(graph.nodes[j].rest);
            if !size.is_finite() || size == 0. {
                return Err("guarded pair has no finite rest span".into());
            }
            graph.boundary_links += usize::from(i >= moving || j >= moving);
            graph.links.push([i as u32, j as u32]);
            Ok(())
        };
        if let Some(pairs) = &guard.pairs {
            if pairs.is_empty() || pairs.len() > max_links {
                return Err("missing or excessive explicit edges".into());
            }
            let mut seen = BTreeSet::new();
            for [a, b] in pairs {
                if a == b || !seen.insert(if a < b { (a, b) } else { (b, a) }) {
                    return Err("duplicate edge or self-link".into());
                }
                link((&a.patch, &a.point_id), (&b.patch, &b.point_id))?;
            }
        } else {
            let mut remaining = 64_000_000usize;
            for name in points.iter().map(|p| p.patch).collect::<BTreeSet<_>>() {
                patches[name]
                    .visit_surface_links(&mut remaining, |a, b| link((name, a), (name, b)))?;
            }
        }
        Ok(graph)
    }
}
