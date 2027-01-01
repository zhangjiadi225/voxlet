//! Resolve source IDs once. The reordered asset index stays within this query.
use super::Request;
use crate::shape_math::{source, Region, Target};
use glam::DVec3;
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::Document,
    pipelines::surface::{PartMap, Shape},
};
use voxlet_format::VoxletLimits;

pub(super) struct Address {
    pub status: &'static str,
    pub rest: Option<DVec3>,
    pub index: Option<usize>,
}

pub(super) fn bind(
    input: &Request,
    doc: &Document,
    revision: &str,
    map: &PartMap,
) -> Result<Vec<Address>, String> {
    let model = source::surface(doc, &input.rep, &input.part)?;
    let patch = model.nodes[&input.part]
        .patches
        .get(&input.patch)
        .ok_or("missing transport patch")?;
    let Shape::Points { points } = &patch.shape else {
        return Err("transport requires a named point patch".into());
    };
    let limit = VoxletLimits::default().max_surfel_points_per_asset;
    if points.len() > limit || map.points.len() > limit {
        return Err("transport exceeds the point budget".into());
    }
    let patch_index = map
        .patches
        .iter()
        .position(|p| p == &input.patch)
        .ok_or("missing transport patch in compiled source map")?;
    let names = map
        .point_ids
        .get(&input.patch)
        .ok_or("missing transport point names")?;
    // Sections include erased points, unlike the reordered draw array.
    if !points.keys().eq(names) {
        return Err("transport source names disagree with the compiled patch".into());
    }

    let mut wanted = BTreeMap::new();
    let mut bound = Vec::with_capacity(input.points.len());
    for (ordinal, pin) in input.points.iter().enumerate() {
        let status = if !points.contains_key(&pin.point_id) {
            "unknown_point"
        } else if !patch.point(&pin.point_id)?.1 {
            "erased_point"
        } else {
            wanted.insert(pin.point_id.as_str(), ordinal);
            "missing_compiled_point"
        };
        bound.push(Address {
            status,
            rest: None,
            index: None,
        });
    }
    if wanted.is_empty() {
        return Ok(bound);
    }
    let selection = Target {
        rep: input.rep.clone(),
        part: input.part.clone(),
        patch: input.patch.clone(),
        region: Region::Points {
            ids: wanted.keys().map(|id| (*id).to_owned()).collect(),
        },
    };
    for p in selection.cloud(doc, revision)?.points {
        bound[wanted[p.id]].rest = Some(p.p);
    }
    for (index, address) in map.points.iter().enumerate() {
        if address.patch as usize != patch_index {
            continue;
        }
        let name = map
            .point_id(address)
            .ok_or("missing compiled particle identity")?;
        if let Some(&ordinal) = wanted.get(name) {
            let resolved = &mut bound[ordinal];
            if resolved.index.replace(index).is_some() {
                return Err(format!("{name}: ambiguous compiled particle address"));
            }
            resolved.status = "resolved";
        }
    }
    Ok(bound)
}
