//! Named-point & stable-address sparse morph target compiler (I1).
//!
//! Addresses points exclusively by stable source identities (named point IDs or
//! generated `(patch, section, uv)` coordinates) — never raw compiled indices —
//! so Morton LOD reordering leaves every morph target invariant.
use super::{PartMap, Shape, SurfaceModel};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use voxlet_format::{SurfelAsset, SurfelMorphDelta, SurfelMorphTable, SurfelMorphTarget};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MorphPointAddress {
    Named {
        patch: String,
        point_id: String,
    },
    Generated {
        patch: String,
        section: u32,
        uv: [f32; 2],
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MorphPointDelta {
    pub address: MorphPointAddress,
    pub pos_delta: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_delta: Option<[f32; 3]>,
    #[serde(default)]
    pub radius_delta: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MorphTargetSpec {
    pub base_geometry_revision: String,
    pub part: String,
    pub deltas: Vec<MorphPointDelta>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub critical_points: Vec<MorphPointAddress>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MorphCompileReport {
    pub target_name: String,
    pub affected_points: usize,
    pub delta_bytes: usize,
    /// `(lod_point_count, critical_point_retention_ratio)` for every LOD tier.
    pub lod_retention: Vec<(u32, f32)>,
}

impl MorphTargetSpec {
    pub fn validate(&self, model: &SurfaceModel, target_name: &str) -> Result<(), String> {
        if self.base_geometry_revision.trim().is_empty() {
            return Err(format!("{target_name}: missing base_geometry_revision"));
        }
        let node = model
            .nodes
            .get(&self.part)
            .ok_or_else(|| format!("{target_name}: unknown part '{}'", self.part))?;
        let mut seen = BTreeSet::<String>::new();
        for d in &self.deltas {
            if !d.pos_delta.iter().all(|v| v.is_finite())
                || !d.radius_delta.is_finite()
                || d.normal_delta
                    .is_some_and(|n| !n.iter().all(|v| v.is_finite()))
            {
                return Err(format!("{target_name}: non-finite morph delta"));
            }
            let key = match &d.address {
                MorphPointAddress::Named { patch, point_id } => {
                    let p = node.patches.get(patch).ok_or_else(|| {
                        format!("{target_name}: unknown patch '{patch}' on '{}'", self.part)
                    })?;
                    let Shape::Points { points } = &p.shape else {
                        return Err(format!(
                            "{target_name}: named address requires explicit point patch '{patch}'"
                        ));
                    };
                    if !points.contains_key(point_id) {
                        return Err(format!(
                            "{target_name}: missing point '{point_id}' in '{}/{}'",
                            self.part, patch
                        ));
                    }
                    format!("n:{patch}:{point_id}")
                }
                MorphPointAddress::Generated { patch, section, uv } => {
                    if !node.patches.contains_key(patch) {
                        return Err(format!("{target_name}: unknown patch '{patch}'"));
                    }
                    format!(
                        "g:{patch}:{section}:{}:{}",
                        uv[0].to_bits(),
                        uv[1].to_bits()
                    )
                }
            };
            if !seen.insert(key) {
                return Err(format!("{target_name}: duplicate point address in target"));
            }
        }
        Ok(())
    }

    /// Resolve this morph target against the post-sort `PartMap` of `self.part`.
    /// Rejects missing points so neighbor indices are never silently borrowed.
    pub fn compile_for_part(
        &self,
        target_name: &str,
        part_map: &PartMap,
        asset: &SurfelAsset,
    ) -> Result<(SurfelMorphTarget, MorphCompileReport), String> {
        // A single eyelid can name thousands of samples. Index only the
        // requested addresses while walking the reordered points once.
        #[derive(PartialEq, Eq, Hash)]
        enum Key<'a> {
            Named(&'a str, &'a str),
            Generated(&'a str, u32, [u32; 2]),
        }
        fn key(addr: &MorphPointAddress) -> Key<'_> {
            match addr {
                MorphPointAddress::Named { patch, point_id } => Key::Named(patch, point_id),
                MorphPointAddress::Generated { patch, section, uv } => {
                    Key::Generated(patch, *section, uv.map(f32::to_bits))
                }
            }
        }
        let mut wanted: HashMap<_, Option<u32>> = self
            .deltas
            .iter()
            .map(|d| &d.address)
            .chain(&self.critical_points)
            .map(|addr| (key(addr), None))
            .collect();
        let named = wanted.keys().any(|k| matches!(k, Key::Named(..)));
        let generated = wanted.keys().any(|k| matches!(k, Key::Generated(..)));
        for (idx, item) in part_map.points.iter().enumerate() {
            let Some(patch) = part_map.patches.get(item.patch as usize) else {
                continue;
            };
            if named {
                if let Some(id) = part_map.point_id(item) {
                    if let Some(entry) = wanted.get_mut(&Key::Named(patch, id)) {
                        entry.get_or_insert(idx as u32);
                    }
                }
            }
            if generated {
                let addr = Key::Generated(patch, item.section, item.uv.map(f32::to_bits));
                if let Some(entry) = wanted.get_mut(&addr) {
                    entry.get_or_insert(idx as u32);
                }
            }
        }
        let resolve = |addr: &MorphPointAddress| {
            wanted[&key(addr)].ok_or_else(|| {
                format!("{target_name}: unable to resolve point address after compilation")
            })
        };

        let mut deltas = Vec::with_capacity(self.deltas.len());
        let mut max_disp = 0.0f32;
        for d in &self.deltas {
            let point_index = resolve(&d.address)?;
            let disp = (d.pos_delta[0].powi(2) + d.pos_delta[1].powi(2) + d.pos_delta[2].powi(2))
                .sqrt()
                + d.radius_delta.abs();
            max_disp = max_disp.max(disp);
            deltas.push(SurfelMorphDelta {
                point_index,
                pos_delta: d.pos_delta,
                normal_delta: d.normal_delta.unwrap_or([0.0; 3]),
                radius_delta: d.radius_delta,
            });
        }

        deltas.sort_unstable_by_key(|d| d.point_index);
        let critical_indices: Vec<u32> = self
            .critical_points
            .iter()
            .map(resolve)
            .collect::<Result<_, _>>()?;
        let lod_retention: Vec<(u32, f32)> = asset
            .lod_levels
            .iter()
            .map(|tier| {
                let ratio = if critical_indices.is_empty() {
                    1.0
                } else {
                    let kept = critical_indices.iter().filter(|&&i| i < tier.count).count();
                    kept as f32 / critical_indices.len() as f32
                };
                (tier.count, ratio)
            })
            .collect();

        let delta_bytes = deltas.len() * std::mem::size_of::<SurfelMorphDelta>();
        let report = MorphCompileReport {
            target_name: target_name.to_owned(),
            affected_points: deltas.len(),
            delta_bytes,
            lod_retention,
        };
        Ok((
            SurfelMorphTarget {
                name: target_name.to_owned(),
                max_displacement: max_disp,
                deltas,
            },
            report,
        ))
    }
}

/// Build a `SurfelMorphTable` for one part from all declared morph targets referencing it.
pub(super) fn compile_part_morph_table(
    model: &SurfaceModel,
    part: &str,
    part_map: &PartMap,
    asset: &SurfelAsset,
) -> Result<(Option<SurfelMorphTable>, Vec<MorphCompileReport>), String> {
    let mut targets = Vec::new();
    let mut reports = Vec::new();
    for (name, spec) in &model.morph_targets {
        if spec.part != part {
            continue;
        }
        let (target, report) = spec.compile_for_part(name, part_map, asset)?;
        targets.push(target);
        reports.push(report);
    }
    if targets.is_empty() {
        Ok((None, reports))
    } else {
        Ok((
            Some(SurfelMorphTable {
                targets,
                max_influences_per_point: 8,
            }),
            reports,
        ))
    }
}
