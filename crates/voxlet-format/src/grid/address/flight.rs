//! Compile a single-cell departure and return into the existing rig clock.
//! Only the selected drawing needs a hole. A 1 × 1 child carries the exact
//! attribute in flight. Other clips see drawing zero of the child (empty).
use super::{invalid, Binding, GridAddress, GridColor};
use crate::{
    BoneKeyframe, BoneTrack, BoneVisual, EasingKind, FormatError, LayerTile, LiveLayer, LoopMode,
    MotionClip3D, PixelCardAsset, RigBoneSpec, VoxletLimits, VoxletWorldBundle,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GridFlight {
    /// New clip name. The child also becomes an independently editable part.
    pub clip: String,
    pub duration_ms: u32,
    /// Peak displacement at half time, measured in source cells, positive Y down.
    pub offset: [f32; 2],
}

fn index(n: usize) -> Result<u16, FormatError> {
    u16::try_from(n)
        .ok()
        .filter(|v| *v != u16::MAX)
        .ok_or_else(|| FormatError::LimitExceeded("grid flight drawing or bone count".into()))
}

// A selected indexed drawing becomes the last drawing by XORing only the
// intervening deltas. Decode the one source slot needed to clear that cell.
fn append_hole(card: &mut PixelCardAsset, frame: usize, id: u32) -> Result<(), FormatError> {
    let i = id as usize;
    if card.is_indexed_palette() {
        if card.card_palette[0] != [0; 4] {
            return Err(invalid());
        }
        let slot = card.grid_slot(frame, id).ok_or_else(invalid)?;
        let mut delta = vec![0; usize::from(card.width) * usize::from(card.height)];
        for row in &card.indexed_delta_frames[frame + 1..] {
            if row.len() != delta.len() {
                return Err(invalid());
            }
            for (v, &d) in delta.iter_mut().zip(row) {
                *v ^= d;
            }
        }
        delta[i] ^= slot;
        card.indexed_delta_frames.push(delta);
    } else if card.is_true_color() {
        let mut drawing = card.rgba_frames[frame].clone();
        drawing[i * 4..i * 4 + 4].fill(0);
        card.rgba_frames.push(drawing);
    } else {
        let mut drawing = card.frames[frame].clone();
        drawing[i] = 0;
        card.frames.push(drawing);
    }
    Ok(())
}

fn key(t: f32, frame_index: u16) -> BoneKeyframe {
    BoneKeyframe {
        t,
        frame_index,
        easing: EasingKind::StepHold,
        ..Default::default()
    }
}

impl GridFlight {
    /// Bind an occupied part cell to a new, seekable rest-pose clip. A host
    /// can play it on just one actor even when many actors share the rig.
    pub fn apply(
        &self,
        world: &mut VoxletWorldBundle,
        at: &GridAddress,
        expected: Option<GridColor>,
        limits: &VoxletLimits,
    ) -> Result<String, FormatError> {
        let GridAddress::Part {
            part, frame, id, ..
        } = at
        else {
            return Err(FormatError::Codec("grid flight requires a rig part".into()));
        };
        let loc = at.resolve(world)?;
        let card = &world.cards[loc.card];
        let color = card.grid_color(loc.frame, loc.id).ok_or_else(invalid)?;
        if !color.occupied() || expected.is_some_and(|old| old != color) {
            return Err(FormatError::Codec(
                "grid flight source is empty or changed".into(),
            ));
        }
        let binding = loc.binding.ok_or_else(invalid)?;
        let rig_index = match binding {
            Binding::Layer(r, ..) | Binding::Bone(r, _) => r,
        };
        let rig = &world.rigs[rig_index];
        if self.duration_ms < 16
            || !self.offset.into_iter().all(f32::is_finite)
            || self.clip.trim().is_empty()
            || rig.clips.iter().any(|clip| clip.id == self.clip)
        {
            return Err(FormatError::Codec(
                "invalid grid flight timing, displacement or clip name".into(),
            ));
        }
        let child = index(rig.bones.len())?;
        let mut serial = world.cards.len();
        let (name, off_id, hole_id) = loop {
            let name = format!("grid_{serial}");
            let off = format!("{name}_off");
            let hole = format!("{name}_hole");
            if !rig.bones.iter().any(|b| b.id == name)
                && !world
                    .cards
                    .iter()
                    .any(|c| c.id == name || c.id == off || c.id == hole)
            {
                break (name, off, hole);
            }
            serial += 1;
        };
        let mut bone = RigBoneSpec {
            id: name.clone(),
            parent_index: None,
            rest_offset: [0.; 3],
            rest_rotation_quat: [0., 0., 0., 1.],
            rest_scale: [1.; 3],
            visual: BoneVisual::Empty,
        };
        let mut point = PixelCardAsset {
            id: name.clone(),
            width: 1,
            height: 1,
            pivot_uv: [0.5; 2],
            facing: card.facing,
            frames: vec![],
            rgba_frames: vec![],
            indexed_delta_frames: vec![],
            card_palette: vec![],
        };
        let [dx, dy] = self.offset;
        let [w, h] = [f32::from(card.width), f32::from(card.height)];
        let bytes = usize::from(card.width) * usize::from(card.height);
        if bytes.saturating_mul(if card.is_true_color() && !card.is_indexed_palette() {
            4
        } else {
            1
        }) > limits.max_uncompressed_bytes
        {
            return Err(FormatError::LimitExceeded("grid flight drawing".into()));
        }
        let (hole_frame, translation) = match binding {
            Binding::Bone(_, b) => {
                let BoneVisual::PixelCard { size_voxels, .. } = rig.bones[b].visual else {
                    return Err(invalid());
                };
                let cell = [size_voxels[0] / w, size_voxels[1] / h];
                let [px, py] = card.pivot_uv;
                let [x, y] = [id % u32::from(card.width), id / u32::from(card.width)];
                bone.parent_index = Some(index(b)?);
                // Keep the original pivot relative to the one-cell crop.
                // This projects through the parent's billboard basis even
                // when the camera turns away from the actor's local axes.
                point.pivot_uv = [px * w - x as f32, py * h - (h - 1. - y as f32)];
                bone.visual = BoneVisual::PixelCard {
                    card_id: name.clone(),
                    size_voxels: cell,
                };
                match color {
                    GridColor::Material(slot) => point.frames = vec![vec![0], vec![slot]],
                    GridColor::Rgba(rgba) => point.rgba_frames = vec![vec![0; 4], rgba.to_vec()],
                }
                let hole_frame = index(card.frame_count())?;
                let delta = [dx * cell[0], 0., -dy * cell[1]];
                if !delta.into_iter().chain(point.pivot_uv).all(f32::is_finite) {
                    return Err(invalid());
                }
                loc.edit(world, |card| append_hole(card, loc.frame, loc.id))?;
                (hole_frame, delta)
            }
            Binding::Layer(_, layer, drawing) => {
                let live = world.rigs[rig_index]
                    .extensions
                    .as_mut()
                    .and_then(|e| e.live_layers.as_mut())
                    .ok_or_else(invalid)?;
                let original = &live.layers[layer];
                if original.mask_only
                    || live
                        .layers
                        .iter()
                        .any(|l| l.mask_bone == Some(original.bone_index))
                {
                    return Err(FormatError::Codec(
                        "a mask source cannot detach a grid particle".into(),
                    ));
                }
                if live.layers.len() >= limits.max_instances_per_frame {
                    return Err(FormatError::LimitExceeded("grid flight layer count".into()));
                }
                let GridColor::Rgba(rgba) = color else {
                    return Err(invalid());
                };
                let hole_frame = index(original.frames.len())?;
                let mut hole = card.clone();
                hole.id = hole_id;
                hole.set_grid_color(0, loc.id, GridColor::Rgba([0; 4]), limits)?;
                let mut empty = point.clone();
                empty.id = off_id;
                empty.rgba_frames.push(vec![0; 4]);
                point.rgba_frames.push(rgba.to_vec());
                bone.parent_index = Some(original.bone_index);
                let width = u32::from(live.canvas[0]);
                let origin = [(id % width) as u16, (id / width) as u16];
                let particle = LiveLayer {
                    bone_index: child,
                    pivot: original.pivot,
                    anchors: Default::default(),
                    sampling: original.sampling,
                    mask_bone: original.mask_bone,
                    mask_only: false,
                    frames: vec![
                        LayerTile {
                            card_id: empty.id.clone(),
                            origin,
                        },
                        LayerTile {
                            card_id: name.clone(),
                            origin,
                        },
                    ],
                };
                let origin = original.frames[drawing].origin;
                live.layers[layer].frames.push(LayerTile {
                    card_id: hole.id.clone(),
                    origin,
                });
                live.layers.insert(layer + 1, particle);
                world.cards.extend([hole, empty]);
                (hole_frame, [dx, dy, 0.])
            }
        };
        world.cards.push(point);
        let rig = &mut world.rigs[rig_index];
        rig.bones.push(bone);
        // Keep all drawing switches discrete, including on interpolated cards.
        // A one-millisecond hold at each boundary leaves the exact originals
        // available on seek without slowing the middle of the movement.
        let edge = (1. / self.duration_ms as f32).max(f32::EPSILON);
        rig.clips.push(MotionClip3D {
            id: self.clip.clone(),
            duration_ms: self.duration_ms,
            mode: LoopMode::Once,
            art_tick_hz: 0,
            tracks: vec![
                BoneTrack {
                    bone_id: part.clone(),
                    keyframes: vec![key(0., *frame), key(edge, hole_frame), key(1., *frame)],
                },
                BoneTrack {
                    bone_id: name.clone(),
                    keyframes: vec![
                        key(0., 0),
                        key(edge, 1),
                        BoneKeyframe {
                            translation,
                            easing: EasingKind::EaseInOutSine,
                            ..key(0.5, 1)
                        },
                        BoneKeyframe {
                            easing: EasingKind::EaseInOutSine,
                            ..key(1. - edge, 1)
                        },
                        key(1., 0),
                    ],
                },
            ],
        });
        Ok(name)
    }
}
