//! Reversible material substitutions for one dense-voxel actor. The authored
//! palette and the indices shared by all instances of a brick stay immutable.
use crate::{receipt::Reporter, PacketEffect, VoxletSimulation};
use serde::Serialize;
use voxlet_format::{BoneVisual, MaterialKind};

// The brick shader has two packed u32s, each carrying two (source, target) pairs.
const MAX_PAIRS: usize = 4;

#[derive(Serialize)]
pub struct ActorPalette {
    pub slots: Vec<PaletteSlot>,
    pub defaults: Vec<(u8, u8)>,
    pub overrides: Vec<(u8, u8)>,
}

#[derive(Serialize)]
pub struct PaletteSlot {
    pub index: u8,
    pub rgba: [u8; 4],
    pub emissive: u8,
    pub used: bool,
}

impl VoxletSimulation {
    /// The selectable sources include inactive accessories and all animation
    /// frames. A change of pose must not invalidate a previously chosen color.
    pub fn actor_palette(&self, id: &str) -> Option<ActorPalette> {
        let index = *self.actor_lookup.get(id)?;
        let state = &self.actors[index];
        let spec = &self.bundle.actors[state.spec_idx];
        let rig = &self.bundle.rigs[*self.rig_lookup.get(&spec.rig_id)?];
        let mut used = [false; 256];
        let mut brick = |id: &str| {
            let Some(&i) = self.brick_lookup.get(id) else {
                return;
            };
            // Shared brick data is scanned only on the first inspection, never per frame.
            let indices = self.brick_materials[i].get_or_init(|| {
                let mut found = [false; 256];
                for frame in &self.bundle.bricks[i].frames {
                    for &slot in &frame.voxels {
                        found[slot as usize] = true;
                    }
                }
                (1..=u8::MAX).filter(|&i| found[i as usize]).collect()
            });
            for &i in indices {
                used[i as usize] = true;
            }
        };
        for (i, bone) in rig.bones.iter().enumerate() {
            let replacement = state
                .visual_overrides
                .get(i)
                .copied()
                .flatten()
                .map(|i| spec.visual_overrides[i].brick_id.as_str());
            match &bone.visual {
                BoneVisual::Brick { brick_id, .. } => brick(replacement.unwrap_or(brick_id)),
                BoneVisual::Empty => {
                    if let Some(id) = replacement {
                        brick(id);
                    }
                }
                BoneVisual::IkLimb(ik) => {
                    brick(&ik.upper_brick_id);
                    brick(&ik.lower_brick_id);
                }
                BoneVisual::PixelCard { .. } => {}
            }
        }
        for part in rig.sockets.iter().flat_map(|s| &s.allowed_parts) {
            if let BoneVisual::Brick { brick_id, .. } = &part.visual {
                brick(brick_id);
            }
        }
        if !used.contains(&true) {
            return None;
        }
        let slots: Vec<_> = self
            .bundle
            .palette
            .slots
            .iter()
            .take(256)
            .enumerate()
            .skip(1)
            .filter(|(_, s)| s.kind == MaterialKind::Solid && s.albedo_rgba[3] != 0)
            .map(|(i, s)| PaletteSlot {
                index: i as u8,
                rgba: s.albedo_rgba,
                emissive: s.emissive,
                used: used[i],
            })
            .collect();
        if !slots.iter().any(|s| s.used) {
            return None;
        }
        Some(ActorPalette {
            slots,
            defaults: spec.palette_remap.iter().copied().take(MAX_PAIRS).collect(),
            overrides: state.palette_override.clone(),
        })
    }

    pub(super) fn set_actor_palette(
        &mut self,
        id: &str,
        remap: Vec<(u8, u8)>,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let targets = self.actor_targets(id);
        if targets.is_empty() {
            return Err(format!("unknown actor {id}"));
        }
        if remap.len() > MAX_PAIRS {
            return Err("at most four material pairs".into());
        }
        for (i, (from, _)) in remap.iter().enumerate() {
            if remap[..i].iter().any(|(other, _)| from == other) {
                return Err(format!("duplicate material source {from}"));
            }
        }
        // A wildcard edit is all-or-nothing, including for mixed rigs.
        for i in targets.clone() {
            let actor = &self.bundle.actors[self.actors[i].spec_idx].id;
            let palette = self
                .actor_palette(actor)
                .ok_or_else(|| format!("{actor} has no indexed solid materials"))?;
            for &(from, to) in &remap {
                if !palette.slots.iter().any(|s| s.used && s.index == from)
                    || !palette.slots.iter().any(|s| s.index == to)
                {
                    return Err(format!("{actor} cannot use material pair {from} -> {to}"));
                }
            }
        }
        for i in targets {
            let state = &mut self.actors[i];
            let changed = state.palette_override != remap;
            if changed {
                state.palette_override.clone_from(&remap);
            }
            report.actor(
                &self.bundle.actors[state.spec_idx].id,
                PacketEffect::changed(changed),
            );
        }
        Ok(())
    }
}
