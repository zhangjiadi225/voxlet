use super::{Pose, Sample};
use crate::playback::particle::{evaluate_part, PartPose};
use glam::Vec3;
use voxlet_compiler::pipelines::surface::PartMap;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::observation::ObservedFrame;

pub(super) struct Observation<'a> {
    pub info: Pose,
    pub part: PartPose<'a>,
}

impl<'a> Observation<'a> {
    pub fn new(
        world: &'a VoxletWorldBundle,
        map: &PartMap,
        frame: &'a ObservedFrame,
        actor: &str,
        part: &str,
        time_ms: u32,
    ) -> Result<Self, String> {
        let pose = frame.actor(actor)?;
        let part = evaluate_part(world, map, frame, pose, part)?;
        let draw_status = if part.draw.is_some() {
            "present"
        } else if map.surfel_id.is_none() {
            "missing_asset"
        } else if part.hidden {
            "hidden"
        } else {
            "missing_draw"
        };
        let mut info = Pose {
            time_ms,
            requested_clip: pose.requested.clone(),
            resolved_clip: pose.resolved.clone(),
            variant_basis: pose.variant_basis.clone(),
            progress: pose.progress,
            clock_ms: pose.clock_ms,
            draw_status,
            has_weight_ramp: part.draw.as_ref().map(|d| d.has_weight_ramp),
            active_morphs: None,
        };
        if let Some(draw) = &part.draw {
            let mut active = std::collections::BTreeMap::new();
            if let Some(table) = &draw.asset.morph_table {
                for (target, &value) in table.targets.iter().zip(draw.morph_weights) {
                    if !value.is_finite() {
                        return Err("non-finite transport morph weight".into());
                    }
                    if value > 1e-6 {
                        active.insert(target.name.clone(), value);
                    }
                }
            }
            info.active_morphs = Some(active);
        }
        Ok(Self { info, part })
    }

    pub fn sample(&self, index: usize, decoded: Vec3) -> Result<Option<Sample>, String> {
        let Some(draw) = &self.part.draw else {
            return Ok(None);
        };
        let (local, transform) = draw.local_and_matrix(index)?;
        let center = transform.transform_point3(local);
        if !transform.is_finite() || !local.is_finite() || !center.is_finite() {
            return Err("non-finite transport position or skin transform".into());
        }
        Ok(Some(Sample {
            world: center.as_dvec3().to_array(),
            deformed_local: local.to_array(),
            active_morph_delta: (local.as_dvec3() - decoded.as_dvec3()).to_array(),
            transform,
        }))
    }
}
