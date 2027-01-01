//! Independently posed 2D drawings. All coordinates use the original canvas,
//! measured in pixels from its top-left corner with positive Y down.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{BoneVisual, FormatError, PixelCardAsset, RigTemplate, VoxletLimits};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerSampling {
    Linear,
    Nearest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerTile {
    /// ID of one single-frame RGBA8 card. Multiple drawings can share a card.
    pub card_id: String,
    /// Top-left of the cropped drawing on the original canvas.
    pub origin: [u16; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveLayer {
    pub bone_index: u16,
    pub pivot: [f32; 2],
    /// Selected by `BoneKeyframe::frame_index`. The value `u16::MAX` hides the layer.
    pub frames: Vec<LayerTile>,
    pub anchors: BTreeMap<String, [f32; 2]>,
    pub sampling: LayerSampling,
    /// Stored in a separate, capability-gated column to preserve the v6 drawing bytes.
    #[serde(skip)]
    pub mask_bone: Option<u16>,
    /// A stencil can supply alpha without being drawn or picked on its own.
    #[serde(skip)]
    pub mask_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveLayers {
    pub canvas: [u16; 2],
    pub world_height: f32,
    /// Stable back-to-front drawing order, independent of bone hierarchy order.
    pub layers: Vec<LiveLayer>,
}

/// Both containers use the same rig-aligned table, including a slot for every
/// legacy rig. The rig count is authoritative when reopening the table.
pub(crate) fn encode_table(rigs: &[RigTemplate]) -> Result<Vec<u8>, FormatError> {
    let table: Vec<_> = rigs
        .iter()
        .map(|r| r.extensions.as_ref()?.live_layers.as_ref())
        .collect();
    if table.iter().flatten().any(|live| live.has_masks()) {
        let masks: Vec<_> = table
            .iter()
            .flatten()
            .flat_map(|live| live.layers.iter().map(|l| (l.mask_bone, l.mask_only)))
            .collect();
        bincode::serialize(&(table, masks))
    } else {
        bincode::serialize(&table)
    }
    .map_err(|e| FormatError::Codec(e.to_string()))
}

pub(crate) fn apply_table(
    rigs: &mut [RigTemplate],
    raw: &[u8],
    caps: u32,
) -> Result<(), FormatError> {
    // Check the fixed-width bincode sequence length *before* allocating slots.
    // Otherwise one byte per absent rig could expand into a full LiveLayers.
    if !raw.starts_with(&(rigs.len() as u64).to_le_bytes()) {
        return Err(FormatError::Codec(
            "LiveLayers table length mismatch".into(),
        ));
    }
    let layers: Vec<Option<LiveLayers>> = if caps & crate::CAP_LAYER_MASKS != 0 {
        type MaskedTable = (Vec<Option<LiveLayers>>, Vec<(Option<u16>, bool)>);
        let (mut table, masks): MaskedTable = crate::v6::decode_extension(raw)?;
        let mut rows = masks.into_iter();
        let mismatch = || FormatError::Codec("live mask table length mismatch".into());
        for layer in table.iter_mut().flatten().flat_map(|live| &mut live.layers) {
            (layer.mask_bone, layer.mask_only) = rows.next().ok_or_else(mismatch)?;
        }
        if rows.next().is_some() {
            return Err(mismatch());
        }
        table
    } else {
        crate::v6::decode_extension(raw)?
    };
    for (rig, layer) in rigs.iter_mut().zip(layers) {
        if let Some(live) = layer {
            rig.extensions.get_or_insert_default().live_layers = Some(live);
        }
    }
    Ok(())
}

pub(crate) fn validate(
    rigs: &[RigTemplate],
    cards: &[PixelCardAsset],
    limits: &VoxletLimits,
) -> Result<(), FormatError> {
    let mut live_rigs = rigs
        .iter()
        .filter_map(|rig| Some((rig, rig.extensions.as_ref()?.live_layers.as_ref()?)))
        .peekable();
    if live_rigs.peek().is_none() {
        return Ok(());
    }
    let mut by_id = BTreeMap::new();
    for card in cards {
        if by_id.insert(card.id.as_str(), card).is_some() {
            return Err(FormatError::Codec(format!(
                "ambiguous card ID '{}'",
                card.id
            )));
        }
    }
    for (rig, live) in live_rigs {
        live.validate_rig(rig, &by_id, limits)?;
    }
    Ok(())
}

// Runtime sampling normalizes every quaternion, including rest poses.
fn valid_pose(translation: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> bool {
    let norm_squared = rotation.iter().map(|v| v * v).sum::<f32>();
    norm_squared.is_finite()
        && norm_squared > 0.0
        && translation.into_iter().chain(scale).all(f32::is_finite)
}

impl LiveLayers {
    /// The authored default drawing clip. Other clips may use the same frame
    /// indices and easing while deliberately supplying an identity joint pose.
    pub const REST_CLIP: &'static str = "__rest";

    /// A single held, visible rest drawing selects a tile without authoring
    /// a pose. Preserve ordinary pose tracks and legacy inactive socket keys.
    pub fn is_rest_drawing_selector(
        &self,
        clip: &crate::MotionClip3D,
        bone: usize,
        keys: &[crate::BoneKeyframe],
    ) -> bool {
        let [key] = keys else { return false };
        clip.id == Self::REST_CLIP
            && clip.mode == crate::LoopMode::Hold
            && key.easing == crate::EasingKind::StepHold
            && key.t == 0.
            && (1..u16::MAX).contains(&key.frame_index)
            && key.translation == [0.; 3]
            && key.rotation_quat == [0., 0., 0., 1.]
            && key.scale == [1.; 3]
            && key.twist_yaw == 0.
            && key.bend == 0.
            && key.ik_target_delta == [0.; 3]
            && self
                .layers
                .iter()
                .any(|l| usize::from(l.bone_index) == bone)
    }

    pub(crate) fn has_masks(&self) -> bool {
        self.layers
            .iter()
            .any(|l| l.mask_bone.is_some() || l.mask_only)
    }

    fn validate_masks(&self) -> Result<(), FormatError> {
        if !self.has_masks() {
            return Ok(());
        }
        let mut sources = BTreeSet::new();
        let mut used = BTreeSet::new();
        for layer in &self.layers {
            if let Some(mask) = layer.mask_bone {
                if layer.mask_only {
                    return Err(FormatError::Codec(
                        "a mask-only layer cannot itself be masked".into(),
                    ));
                }
                used.insert(mask);
            } else {
                sources.insert(layer.bone_index);
            }
        }
        // Only an unmasked layer can supply alpha. This also rules out self
        // references, indirect cycles and dangling references to hidden bones.
        if !used.is_subset(&sources)
            || self
                .layers
                .iter()
                .any(|l| l.mask_only && !used.contains(&l.bone_index))
        {
            return Err(FormatError::Codec(
                "missing, nested or unused live layer mask".into(),
            ));
        }
        Ok(())
    }

    fn validate_rig(
        &self,
        rig: &RigTemplate,
        cards: &BTreeMap<&str, &PixelCardAsset>,
        limits: &VoxletLimits,
    ) -> Result<(), FormatError> {
        let [width, height] = self.canvas.map(usize::from);
        if width * height >= limits.max_uncompressed_bytes / 4
            || self.layers.len() > limits.max_instances_per_frame
        {
            return Err(FormatError::LimitExceeded(
                "LiveLayers canvas or layer count".into(),
            ));
        }
        if self.layers.is_empty()
            || width == 0
            || height == 0
            || !self.world_height.is_finite()
            || self.world_height <= 0.
        {
            return Err(FormatError::Codec(
                "invalid LiveLayers canvas or layer count".into(),
            ));
        }
        self.validate_masks()?;
        let mut bones = BTreeSet::new();
        for (index, bone) in rig.bones.iter().enumerate() {
            if bone.id.trim().is_empty()
                || bone.id == "*" // Reserved by the per-actor layer reset command.
                || !bones.insert(bone.id.as_str())
                || bone.parent_index.is_some_and(|p| p as usize >= index)
                || !valid_pose(bone.rest_offset, bone.rest_rotation_quat, bone.rest_scale)
            {
                return Err(FormatError::Codec(format!(
                    "invalid live bone '{}'",
                    bone.id
                )));
            }
        }
        let mut frame_counts = BTreeMap::new();
        for layer in &self.layers {
            let bone = rig
                .bones
                .get(usize::from(layer.bone_index))
                .ok_or_else(|| FormatError::Codec("live layer bone out of range".into()))?;
            if !matches!(bone.visual, BoneVisual::Empty)
                || frame_counts
                    .insert(bone.id.as_str(), layer.frames.len())
                    .is_some()
                || layer.frames.is_empty()
                || layer.frames.len() > u16::MAX as usize
                || layer
                    .pivot
                    .iter()
                    .zip(self.canvas)
                    .any(|(v, size)| !(0.0..=f32::from(size)).contains(v))
                || layer.anchors.iter().any(|(name, point)| {
                    name.trim().is_empty() || !point.iter().all(|v| v.is_finite())
                })
            {
                return Err(FormatError::Codec(format!(
                    "invalid live layer '{}'",
                    bone.id
                )));
            }
            for tile in &layer.frames {
                let card = cards.get(tile.card_id.as_str()).ok_or_else(|| {
                    FormatError::Codec(format!("missing layer card '{}'", tile.card_id))
                })?;
                let w = usize::from(card.width);
                let h = usize::from(card.height);
                if tile.card_id.trim().is_empty()
                    || w == 0
                    || h == 0
                    || usize::from(tile.origin[0]) + w > width
                    || usize::from(tile.origin[1]) + h > height
                    || !card.frames.is_empty()
                    || !card.indexed_delta_frames.is_empty()
                    || !card.card_palette.is_empty()
                    || card.rgba_frames.len() != 1
                    || card.rgba_frames[0].len() != w * h * 4
                {
                    return Err(FormatError::Codec(format!(
                        "invalid RGBA layer tile '{}'",
                        tile.card_id
                    )));
                }
            }
        }
        for clip in &rig.clips {
            let mut seen = BTreeSet::new();
            for track in &clip.tracks {
                let id = track.bone_id.as_str();
                if !bones.contains(id) || !seen.insert(id) {
                    return Err(FormatError::Codec(format!(
                        "unknown or duplicate layer track '{id}'"
                    )));
                }
                if track
                    .keyframes
                    .windows(2)
                    .any(|pair| pair[0].t >= pair[1].t)
                    || track.keyframes.iter().any(|key| {
                        !(0.0..=1.0).contains(&key.t)
                            || !valid_pose(key.translation, key.rotation_quat, key.scale)
                            || (key.frame_index != u16::MAX
                                && frame_counts
                                    .get(id)
                                    .is_some_and(|&count| usize::from(key.frame_index) >= count))
                    })
                {
                    return Err(FormatError::Codec(format!("invalid layer key on '{id}'")));
                }
            }
        }
        Ok(())
    }
}
