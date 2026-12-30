//! Part-local transitions along a joint chain. The same
//! rule applies to hand-placed points and generated patches at every density.
use super::{finite, positive};
use crate::pipelines::mesh::OrientedSkin;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_format::{RigBoneSpec, SurfelAsset, UnpackedSurfel, UnpackedSurfelSkin};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointBinding {
    #[default]
    Rigid,
    /// Position at or before start follows the parent. At or beyond end
    /// it follows the part. Interpolate smoothly along the segment.
    Blend { start: [f32; 3], end: [f32; 3] },
    /// One continuous surface. The grandparent owns the start, the parent
    /// the midpoint, and this joint the end. Only neighbours mix.
    Chain { start: [f32; 3], end: [f32; 3] },
}

impl JointBinding {
    pub(super) fn is_rigid(&self) -> bool {
        matches!(self, Self::Rigid)
    }

    pub(super) fn skin(
        self,
        bones: &[RigBoneSpec],
        joint: u16,
        points: &[UnpackedSurfel],
    ) -> Result<Option<OrientedSkin>, String> {
        let (start, end, segments) = match self {
            Self::Rigid => return Ok(None),
            Self::Blend { start, end } => (start, end, 1),
            Self::Chain { start, end } => (start, end, 2),
        };
        // Surface nodes have translation-only rest offsets. Every inverse
        // bind must place the same local point at the same rest position.
        let mut palette = vec![joint];
        let mut inverse_bind = vec![Mat4::IDENTITY];
        let mut offset = Vec3::ZERO;
        let mut index = joint;
        for _ in 0..segments {
            let bone = &bones[usize::from(index)];
            index = bone.parent_index.ok_or(if segments == 1 {
                "a blended joint requires a parent"
            } else {
                "a chain requires a parent and grandparent"
            })?;
            offset += Vec3::from(bone.rest_offset);
            palette.push(index);
            inverse_bind.push(Mat4::from_translation(offset));
        }
        palette.reverse();
        inverse_bind.reverse();
        let start = finite(start)?;
        let span = finite(end)? - start;
        let length2 = positive(span.length_squared()).map_err(|_| "invalid joint blend segment")?;
        let mut mixed = [false; 2];
        let mut influences = Vec::with_capacity(points.len());
        for p in points {
            let t = (Vec3::from(p.pos) - start).dot(span) / length2;
            if !t.is_finite() {
                return Err("nonfinite joint weight".into());
            }
            let t = t.clamp(0., 1.) * segments as f32;
            let slot = (t as usize).min(segments - 1);
            let t = t - slot as f32;
            let weight = t * t * (3. - 2. * t);
            let weights = [1. - weight, weight, 0., 0.];
            mixed[slot] |= matches!(SurfelAsset::quantize_weights_u8(weights)[1], 1..=254);
            influences.push(UnpackedSurfelSkin {
                joints: [slot as u16, slot as u16 + 1, 0, 0],
                weights,
            });
        }
        if mixed[..segments].contains(&false) {
            return Err(
                "no particles blend across this joint segment at the current spacing".into(),
            );
        }
        Ok(Some(OrientedSkin {
            palette,
            inverse_bind,
            influences,
        }))
    }
}
