//! A part-local transition from the parent pose to the part pose. The same
//! rule applies to hand-placed points and generated patches at every density.
use super::{finite, positive};
use crate::pipelines::mesh::OrientedSkin;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_format::{SurfelAsset, UnpackedSurfel, UnpackedSurfelSkin};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointBinding {
    #[default]
    Rigid,
    /// Position at or before start follows the parent. At or beyond end
    /// it follows the part. Interpolate smoothly along the segment.
    Blend { start: [f32; 3], end: [f32; 3] },
}

impl JointBinding {
    pub(super) fn is_rigid(&self) -> bool {
        matches!(self, Self::Rigid)
    }

    pub(super) fn skin(
        self,
        parent: Option<u16>,
        joint: u16,
        offset: [f32; 3],
        points: &[UnpackedSurfel],
    ) -> Result<Option<OrientedSkin>, String> {
        let Self::Blend { start, end } = self else {
            return Ok(None);
        };
        let parent = parent.ok_or("a blended joint requires a parent")?;
        let start = finite(start)?;
        let span = finite(end)? - start;
        let length2 = positive(span.length_squared()).map_err(|_| "invalid joint blend segment")?;
        let mut mixed = false;
        let mut influences = Vec::with_capacity(points.len());
        for p in points {
            let t = (Vec3::from(p.pos) - start).dot(span) / length2;
            if !t.is_finite() {
                return Err("nonfinite joint weight".into());
            }
            let t = t.clamp(0., 1.);
            let weight = t * t * (3. - 2. * t);
            let weights = [1. - weight, weight, 0., 0.];
            mixed = mixed || matches!(SurfelAsset::quantize_weights_u8(weights)[1], 1..=254);
            influences.push(UnpackedSurfelSkin {
                joints: [0, 1, 0, 0],
                weights,
            });
        }
        if !mixed {
            return Err(
                "no particles blend across this joint segment at the current spacing".into(),
            );
        }
        // Points live in the child's local coordinates. In the rest pose
        // both matrices must map each point to exactly the same place.
        Ok(Some(OrientedSkin {
            palette: vec![parent, joint],
            inverse_bind: vec![Mat4::from_translation(Vec3::from(offset)), Mat4::IDENTITY],
            influences,
        }))
    }
}
