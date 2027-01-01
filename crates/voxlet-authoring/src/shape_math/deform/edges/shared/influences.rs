//! Ignore unresolved curves only on links whose endpoints they can move.
//! In particular, an additive driver on an unrelated patch must not disable
//! a guard on two known, colliding endpoints of the same part.
use super::super::graph::Graph;
use super::{Curve, MorphTargetSpec};
use glam::Vec3;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::pipelines::surface::{MorphPointAddress, Patch, Shape};

pub(super) struct Resolved {
    pub offsets: Vec<Vec<(usize, Vec3)>>,
    other_nodes: Vec<bool>,
}

impl Resolved {
    /// Other inputs are held out of the solve. Record whether either
    /// endpoint has a positional delta without dropping a resolved link.
    pub fn affected_by_other_drivers(&self, [a, b]: [u32; 2]) -> bool {
        !self.other_nodes.is_empty()
            && (self.other_nodes[a as usize] || self.other_nodes[b as usize])
    }
}

pub(super) fn resolve(
    graph: &mut Graph<'_>,
    curves: &[Curve<'_>],
    skipped: &[&MorphTargetSpec],
    other: &[&MorphTargetSpec],
    patches: &BTreeMap<String, Patch>,
) -> Resolved {
    let names: BTreeMap<_, _> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, p)| (p.key, i))
        .collect();
    let mut influences = vec![Vec::new(); names.len()];
    let targets = curves
        .iter()
        .map(|c| c.target)
        .chain(skipped.iter().copied())
        .chain(other.iter().copied());
    let mut generated = BTreeSet::new();
    for spec in targets.clone() {
        for d in &spec.deltas {
            if let MorphPointAddress::Generated { patch, .. } = &d.address {
                generated.insert(patch.as_str());
            }
        }
    }
    let mut sections = BTreeMap::new();
    for patch in generated {
        if let Some(Shape::Points { points }) = patches.get(patch).map(|p| &p.shape) {
            for (s, id) in points.keys().enumerate() {
                if let Some(&i) = names.get(&(patch, id.as_str())) {
                    sections.insert((patch, s as u32), i);
                }
            }
        }
    }
    let mut unknown = vec![false; if skipped.is_empty() { 0 } else { names.len() }];
    let mut other_nodes = vec![false; if other.is_empty() { 0 } else { names.len() }];
    for (k, spec) in targets.enumerate() {
        for d in &spec.deltas {
            if d.pos_delta == [0.; 3] {
                continue;
            }
            let node = match &d.address {
                MorphPointAddress::Named { patch, point_id } => {
                    names.get(&(patch.as_str(), point_id.as_str()))
                }
                MorphPointAddress::Generated { patch, section, uv }
                    if uv.map(f32::to_bits) == [0; 2] =>
                {
                    sections.get(&(patch.as_str(), *section))
                }
                _ => None,
            };
            if let Some(&i) = node {
                if k < curves.len() {
                    influences[i].push((k, Vec3::from(d.pos_delta)));
                } else if k < curves.len() + skipped.len() {
                    unknown[i] = true;
                } else {
                    other_nodes[i] = true;
                }
            }
        }
    }
    if !skipped.is_empty() {
        graph
            .links
            .retain(|&[a, b]| !unknown[a as usize] && !unknown[b as usize]);
        graph.boundary_links = graph
            .links
            .iter()
            .filter(|&&[a, b]| a as usize >= graph.moving || b as usize >= graph.moving)
            .count();
    }
    Resolved {
        offsets: influences,
        other_nodes,
    }
}
