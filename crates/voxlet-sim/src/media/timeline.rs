use super::MediaPacket;
use crate::math::smoothstep;
use std::collections::HashMap;
use voxlet_format::media::*;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct VisibleLayerPlan {
    pub layer_id: String,
    pub entity_id: String,
    pub kind: LayerKind,
    pub blend: BlendMode,
    pub z_order: i32,
    pub sample: LayerSample,
    /// Canvas affine [a, b, c, d, tx, ty]. The identity preserves source placement.
    pub transform_2d: [f32; 6],
    pub opacity: f32,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ParticleFieldPlan {
    pub state: ParticleFieldState,
    pub spec: Option<ParticleFieldSpec>,
    pub mix_factor: f32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MediaFramePlan {
    pub frame_id: u32,
    pub pts: i64,
    pub canvas: [u32; 2],
    pub color_space: ColorSpaceTag,
    pub layers: Vec<VisibleLayerPlan>,
    pub fields: Vec<ParticleFieldPlan>,
    pub reconstruction_mode: ReconstructionMode,
}

struct LayerState {
    transform: [f32; 6],
    opacity: f32,
    visible: bool,
    field: Option<ParticleFieldState>,
}

impl Default for LayerState {
    fn default() -> Self {
        Self {
            transform: [1., 0., 0., 1., 0., 0.],
            opacity: 1.,
            visible: true,
            field: None,
        }
    }
}

enum Source {
    Project(Box<VideoProject>),
    Asset(Box<MediaAsset>),
}

/// The current PTS is always read from the selected stamp. Seeking has no history-dependent effects.
pub struct MediaSessionSim {
    source: Source,
    canvas: [u32; 2],
    origin: [i32; 2],
    frame_id: u32,
    states: HashMap<String, LayerState>,
    mode: ReconstructionMode,
}

impl MediaSessionSim {
    pub fn new(project: VideoProject) -> Result<Self, &'static str> {
        if project.schema_version != MEDIA_SCHEMA_VERSION || project.canvas.contains(&0) {
            return Err("invalid project schema or canvas");
        }
        project.time_base.validate()?;
        validate_frames(&project.frames)?;
        let mut states = HashMap::new();
        for layer in &project.layers {
            if states
                .insert(layer.id.clone(), LayerState::default())
                .is_some()
            {
                return Err("duplicate layer id");
            }
            layer.validate(project.frames.len(), project.canvas)?;
        }
        let mode = if project.layers.is_empty() {
            ReconstructionMode::SourceReference
        } else {
            ReconstructionMode::LayersLinear
        };
        let mut sim = Self {
            canvas: project.canvas,
            origin: [0; 2],
            frame_id: 0,
            states,
            mode,
            source: Source::Project(Box::new(project)),
        };
        sim.restore_edits()?;
        Ok(sim)
    }

    /// Standalone assets use the asset id as the sole layer id. The union of all
    /// anchor-relative rectangles keeps a stable canvas across differently sized crops.
    pub fn from_asset(asset: MediaAsset) -> Result<Self, &'static str> {
        asset.validate_timeline()?;
        let mut bounds = asset
            .samples()
            .iter()
            .filter(|s| s.visibility != Visibility::Occluded)
            .map(|s| s.rect);
        let first = bounds.next().ok_or("empty asset")?;
        let [mut left, mut top, mut right, mut bottom] = [
            i64::from(first.x),
            i64::from(first.y),
            i64::from(first.x) + i64::from(first.width),
            i64::from(first.y) + i64::from(first.height),
        ];
        for r in bounds {
            left = left.min(i64::from(r.x));
            top = top.min(i64::from(r.y));
            right = right.max(i64::from(r.x) + i64::from(r.width));
            bottom = bottom.max(i64::from(r.y) + i64::from(r.height));
        }
        if right <= left
            || bottom <= top
            || right - left > i32::MAX as i64
            || bottom - top > i32::MAX as i64
        {
            return Err("invalid asset canvas");
        }
        Ok(Self {
            canvas: [(right - left) as u32, (bottom - top) as u32],
            origin: [left as i32, top as i32],
            frame_id: 0,
            states: HashMap::from([(asset.id.clone(), LayerState::default())]),
            mode: ReconstructionMode::LayersLinear,
            source: Source::Asset(Box::new(asset)),
        })
    }

    fn stamp(&self, id: u32) -> Option<FrameStamp> {
        match &self.source {
            Source::Project(p) => p.frames.get(id as usize).copied(),
            Source::Asset(a) => match &a.payload {
                MediaPayload::Image(_) => (id == 0).then_some(FrameStamp {
                    frame_id: 0,
                    pts: 0,
                    duration: 1,
                }),
                MediaPayload::Clip(c) => c.frames.get(id as usize).copied(),
            },
        }
    }

    pub fn frame_id(&self) -> u32 {
        self.frame_id
    }
    pub fn pts(&self) -> i64 {
        self.stamp(self.frame_id).unwrap().pts
    }

    fn restore_edits(&mut self) -> Result<(), &'static str> {
        for state in self.states.values_mut() {
            *state = LayerState::default();
        }
        if let Source::Project(p) = &self.source {
            for edit in &p.edits {
                Self::apply_edit(&mut self.states, edit)?;
            }
        }
        Ok(())
    }

    fn apply_edit(
        states: &mut HashMap<String, LayerState>,
        edit: &MediaEdit,
    ) -> Result<(), &'static str> {
        let state = states
            .get_mut(edit.checked_layer_id()?)
            .ok_or("unknown layer")?;
        match edit {
            MediaEdit::LayerTransform {
                transform_2d,
                opacity,
                ..
            } => {
                state.transform = *transform_2d;
                state.opacity = *opacity;
            }
            MediaEdit::LayerVisibility { visible, .. } => state.visible = *visible,
            MediaEdit::LayerParticle { field } => state.field = Some(field.clone()),
        }
        Ok(())
    }

    pub fn apply_packet(&mut self, packet: MediaPacket) -> Result<(), &'static str> {
        let edit = match packet {
            MediaPacket::SeekMediaFrame { frame_id } => {
                self.stamp(frame_id).ok_or("frame out of bounds")?;
                self.frame_id = frame_id;
                return Ok(());
            }
            MediaPacket::RestoreReconstruction { mode } => {
                if mode == ReconstructionMode::SourceReference
                    && matches!(self.source, Source::Asset(_))
                {
                    return Err("standalone asset has no original video");
                }
                self.restore_edits()?;
                self.mode = mode;
                return Ok(());
            }
            MediaPacket::SetLayerTransform {
                layer_id,
                transform_2d,
                opacity,
            } => MediaEdit::LayerTransform {
                layer_id,
                transform_2d,
                opacity,
            },
            MediaPacket::SetLayerVisible { layer_id, visible } => {
                MediaEdit::LayerVisibility { layer_id, visible }
            }
            MediaPacket::SetParticleField { field } => MediaEdit::LayerParticle { field },
        };
        Self::apply_edit(&mut self.states, &edit)?;
        self.mode = ReconstructionMode::LayersLinear;
        Ok(())
    }

    pub fn evaluate(&self) -> MediaFramePlan {
        let id = self.frame_id;
        let pts = self.pts();
        let mut layers = Vec::new();
        let mut fields = Vec::new();
        let mut add = |layer_id: &str,
                       entity_id: &str,
                       kind,
                       blend,
                       z_order,
                       sample: &LayerSample,
                       particle: &Option<ParticleFieldSpec>| {
            if self.mode == ReconstructionMode::SourceReference
                || sample.visibility == Visibility::Occluded
            {
                return;
            }
            let state = &self.states[layer_id];
            let mut sample = sample.clone();
            sample.rect.x -= self.origin[0];
            sample.rect.y -= self.origin[1];
            layers.push(VisibleLayerPlan {
                layer_id: layer_id.into(),
                entity_id: entity_id.into(),
                kind,
                blend,
                z_order,
                sample,
                transform_2d: state.transform,
                opacity: state.opacity,
                visible: state.visible,
            });
            if let Some(field) = &state.field {
                if state.visible && state.opacity > 0.0 && field.start_pts <= pts {
                    fields.push(ParticleFieldPlan {
                        state: field.clone(),
                        spec: particle.clone(),
                        mix_factor: smoothstep(0.0, 1.0, field.amount),
                    });
                }
            }
        };
        let color_space = match &self.source {
            Source::Project(project) => {
                for track in &project.layers {
                    let Ok(i) = track.samples.binary_search_by_key(&id, |s| s.frame_id) else {
                        continue;
                    };
                    let order = track.order.partition_point(|k| k.frame_id <= id);
                    let z = track.order[..order].last().map_or(0, |k| k.z_order);
                    add(
                        &track.id,
                        &track.entity_id,
                        track.kind,
                        track.blend,
                        z,
                        &track.samples[i],
                        &track.particle,
                    );
                }
                project.source.color_space
            }
            Source::Asset(asset) => {
                let (sample, kind, blend, space) = match &asset.payload {
                    MediaPayload::Image(s) => {
                        (s, LayerKind::Subject, BlendMode::Over, ColorSpaceTag::Srgb)
                    }
                    MediaPayload::Clip(c) => (
                        &c.samples[id as usize],
                        c.layer_kind,
                        c.blend,
                        c.color_space,
                    ),
                };
                add(
                    &asset.id,
                    &asset.entity_id,
                    kind,
                    blend,
                    0,
                    sample,
                    &asset.particle,
                );
                space
            }
        };
        layers.sort_by_key(|l| l.z_order);
        MediaFramePlan {
            frame_id: id,
            pts,
            canvas: self.canvas,
            color_space,
            layers,
            fields,
            reconstruction_mode: self.mode,
        }
    }
}
