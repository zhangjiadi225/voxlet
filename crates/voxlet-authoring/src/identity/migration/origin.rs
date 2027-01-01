use super::addresses::Key;
use crate::guard::Mutation;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::{
    entity::Document,
    pipelines::mesh::{detect_topology_change, TopologyDiff},
};

pub(super) enum Origin<'a> {
    Edits(&'a [Mutation]),
    Import {
        topology: TopologyDiff,
        compatible: bool,
        exact: BTreeSet<String>,
    },
}

impl Origin<'_> {
    pub fn compare_import(
        doc: &Document,
        candidate: &Document,
        part: &str,
    ) -> Result<Self, String> {
        let old = doc
            .model_provenance
            .as_ref()
            .ok_or("missing base model provenance")?;
        let new = candidate
            .model_provenance
            .as_ref()
            .ok_or("missing candidate model provenance")?;
        let topology = detect_topology_change(old, new);
        let compatible = topology.same_topology
            && old.source_content_id == new.source_content_id
            && old.coord_transform == new.coord_transform
            && old.units_scale == new.units_scale
            && old.origin_offset == new.origin_offset;
        let mut exact = BTreeSet::new();
        if compatible {
            // The name omits vertex indices and skin data. Check the complete
            // triangle, barycentric address and influences, including their order.
            // The editable importer assigns a blended sample to the later
            // joint of the topologically ordered pair. Provenance is global,
            // so a matching point name on another part cannot claim it.
            let prior: BTreeMap<_, _> = old
                .samples
                .iter()
                .filter(|sample| {
                    let owner = sample
                        .joints
                        .iter()
                        .copied()
                        .zip(sample.weights)
                        .filter_map(|(joint, weight)| (weight > 0.).then_some(joint as usize))
                        .max();
                    owner
                        .and_then(|i| old.joint_names.get(i))
                        .is_some_and(|name| name == part)
                })
                .map(|s| (s.point_id(), s))
                .collect();
            for sample in &new.samples {
                let id = sample.point_id();
                if prior.get(&id) == Some(&sample) {
                    exact.insert(id);
                }
            }
        }
        Ok(Self::Import {
            topology,
            compatible,
            exact,
        })
    }

    pub fn confirms(&self, key: Key<'_>) -> bool {
        match self {
            Self::Edits(_) => true,
            Self::Import { exact, .. } => matches!(key, Key::Point(name) if exact.contains(name)),
        }
    }

    pub fn topology(self) -> Option<TopologyDiff> {
        match self {
            Self::Import { topology, .. } => Some(topology),
            _ => None,
        }
    }
}
