//! Skeleton-aware 2D authoring. Layer order controls compositing; parent order controls motion.
use super::pack_writer::{build_dissected_world_bundle, PackWriteParams};
use crate::entity::{Action, Document, REST};
use crate::media::{composite_linear, storage::content_hash};
use glam::{Affine2, Vec2};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::{
    media::{BlendMode, ColorSpaceTag},
    BoneKeyframe, BoneTrack, EasingKind, LoopMode, MotionClip3D, VoxletLimits, VoxletWorldBundle,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelArt {
    pub canvas: [u16; 2],
    pub palette: BTreeMap<String, String>,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub world_height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<super::regions::Origin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    pub part: String,
    /// Pivot location relative to the parent pivot (canvas origin for roots).
    pub offset: [f32; 2],
    #[serde(default)]
    pub pivot: [f32; 2],
    #[serde(default)]
    pub anchors: BTreeMap<String, [f32; 2]>,
    pub frames: Vec<Vec<String>>,
    /// Named local poses can travel between layers with different drawings.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub poses: BTreeMap<String, LayerKey>,
    #[serde(default)]
    pub keys: BTreeMap<String, Vec<LayerKey>>,
    #[serde(default)]
    pub reverse_angle: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LayerKey {
    pub frame: usize,
    pub shift: [f32; 2],
    pub hidden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameMap {
    pub action: String,
    pub beat: usize,
    pub time_ms: u32,
    pub image_id: String,
    pub parts: BTreeMap<String, Region>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Region {
    pub source_frame: usize,
    pub transform: [f32; 6],
    pub pivot: [f32; 2],
    pub anchors: BTreeMap<String, [f32; 2]>,
    pub clipped: u32,
    pub projected: u32,
    pub visible: u32,
    pub occluded_by: BTreeSet<String>,
    /// Visible scanline intervals [y, x_start, x_end_exclusive]. Transparent contributors can overlap.
    pub runs: Vec<[u16; 3]>,
}

impl Region {
    pub fn contains(&self, x: u16, y: u16) -> bool {
        self.runs
            .iter()
            .any(|&[row, left, right]| y == row && x >= left && x < right)
    }

    pub fn source_pixel(&self, x: u16, y: u16) -> Option<[u32; 2]> {
        self.contains(x, y).then(|| {
            let local = Affine2::from_cols_array(&self.transform)
                .inverse()
                .transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
            [local.x.floor() as u32, local.y.floor() as u32]
        })
    }

    pub(crate) fn recolor(&self, rows: &mut [String], from: &str, to: &str) -> Result<(), String> {
        let inverse = Affine2::from_cols_array(&self.transform).inverse();
        let mut found = false;
        for &[y, left, right] in &self.runs {
            for x in left..right {
                let local = inverse
                    .transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5))
                    .floor();
                let start = local.x as usize * from.len();
                let row = rows.get_mut(local.y as usize).ok_or("bad source row")?;
                let range = start..start + from.len();
                if row.get(range.clone()) == Some(from) {
                    row.replace_range(range, to);
                    found = true;
                }
            }
        }
        if !found {
            return Err("source glyph is not visible on this part".into());
        }
        Ok(())
    }

    fn cover(&mut self, x: u16, y: u16) {
        self.visible += 1;
        if let Some(last) = self.runs.last_mut() {
            if last[0] == y && last[2] == x {
                last[2] += 1;
                return;
            }
        }
        self.runs.push([y, x, x + 1]);
    }
}

impl Layer {
    /// Frame zero is also the default drawing for future actions. Pin previous
    /// actions to the old drawing without manufacturing a new clip for a still.
    pub(crate) fn replace_rest(&mut self, rows: Vec<String>, actions: &BTreeMap<String, Action>) {
        let prior = std::mem::replace(&mut self.frames[0], rows);
        let mut used = false;
        for (name, clip) in actions {
            self.keys
                .entry(name.clone())
                .or_insert_with(|| vec![LayerKey::default(); clip.beats_ms.len()]);
        }
        for key in self
            .keys
            .values_mut()
            .flatten()
            .chain(self.poses.values_mut())
            .filter(|k| k.frame == 0)
        {
            key.frame = self.frames.len();
            used = true;
        }
        if used {
            self.frames.push(prior);
        }
    }

    fn key(&self, action: &str, beat: usize) -> LayerKey {
        self.keys
            .get(action)
            .map_or_else(LayerKey::default, |keys| keys[beat])
    }
}

struct Colors {
    width: usize,
    values: BTreeMap<Vec<u8>, [u8; 4]>,
}

impl PixelArt {
    /// Original pixel grids use one byte. Fixed-width ASCII keys also represent
    /// the full palette of a multicolor import without quantization.
    pub fn glyph_width(&self) -> usize {
        self.palette.keys().next().map_or(1, String::len)
    }

    pub(super) fn check_budget(
        [w, h]: [u16; 2],
        poses: usize,
        layers: usize,
    ) -> Result<(), String> {
        let pixels = usize::from(w) * usize::from(h);
        let cost = pixels
            .saturating_mul(poses)
            .saturating_mul(layers)
            .saturating_mul(16);
        if cost > VoxletLimits::default().max_uncompressed_bytes {
            return Err("pixel frames and ownership maps exceed the workspace budget".into());
        }
        Ok(())
    }

    fn prepare(&self, doc: &Document) -> Result<(Colors, Vec<usize>), String> {
        let [w, h] = self.canvas;
        let height = self.world_height.unwrap_or(h as f32);
        if w == 0 || h == 0 || !height.is_finite() || height <= 0.0 {
            return Err("invalid canvas dimensions or world height".into());
        }
        let poses = 1 + doc
            .actions
            .values()
            .map(|a| a.beats_ms.len())
            .sum::<usize>();
        Self::check_budget(self.canvas, poses, self.layers.len())?;
        let width = self.glyph_width();
        if width == 0 {
            return Err("empty palette glyph".into());
        }
        let mut colors = Colors {
            width,
            values: BTreeMap::from([(vec![b'.'; width], [0; 4]), (vec![b' '; width], [0; 4])]),
        };
        for (glyph, hex) in &self.palette {
            if glyph.len() != width || !glyph.is_ascii() || !hex.is_ascii() {
                return Err(format!("invalid palette entry {glyph}"));
            }
            colors
                .values
                .insert(glyph.as_bytes().to_vec(), super::parse_hex_rgba(hex)?);
        }
        let mut by_id = BTreeMap::new();
        for (i, layer) in self.layers.iter().enumerate() {
            let part = &layer.part;
            if !Vec2::from(layer.pivot).is_finite()
                || layer.anchors.values().any(|v| !Vec2::from(*v).is_finite())
            {
                return Err(format!("{part}: invalid pixel anchor or pivot"));
            }
            if !doc.parts.contains_key(part) || by_id.insert(part.as_str(), i).is_some() {
                return Err(format!("unbound or duplicate layer {part}"));
            }
            if layer.frames.is_empty()
                || layer.frames.iter().any(|rows| {
                    rows.is_empty()
                        || rows[0].is_empty()
                        || rows.iter().any(|row| {
                            row.len() != rows[0].len()
                                || !row.len().is_multiple_of(width)
                                || row
                                    .as_bytes()
                                    .chunks_exact(width)
                                    .any(|v| !colors.values.contains_key(v))
                        })
                })
            {
                return Err(format!(
                    "{part}: missing frame, ragged rows or unknown color"
                ));
            }
            let invalid =
                |k: &LayerKey| k.frame >= layer.frames.len() || !Vec2::from(k.shift).is_finite();
            for (name, pose) in &layer.poses {
                if crate::media::storage::check_id(name).is_err() || invalid(pose) {
                    return Err(format!("{part}: invalid named pose {name}"));
                }
            }
            for (action, keys) in &layer.keys {
                if doc.actions.get(action).is_none_or(|a| {
                    a.beats_ms.len() != keys.len() || (a.looped && keys.first() != keys.last())
                }) || keys.iter().any(invalid)
                {
                    return Err(format!("{part}: invalid frames for action {action}"));
                }
            }
        }
        let order = doc
            .part_order()?
            .into_iter()
            .map(|id| {
                by_id
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("{id}: missing layer"))
            })
            .collect::<Result<_, _>>()?;
        Ok((colors, order))
    }
}

// One inverse transform per layer keeps color, visible regions and picking in the same pixel grid.
struct Projection<'a> {
    layer: &'a Layer,
    rows: &'a [String],
    hidden: bool,
    inverse: Affine2,
    region: Region,
}

impl Projection<'_> {
    fn sample(&self, point: Vec2, colors: &Colors) -> Option<[u8; 4]> {
        if self.hidden {
            return None;
        }
        let p = self.inverse.transform_point2(point).floor();
        if p.min_element() < 0.0 {
            return None;
        }
        let start = (p.x as usize).checked_mul(colors.width)?;
        let key = self
            .rows
            .get(p.y as usize)?
            .as_bytes()
            .get(start..start.checked_add(colors.width)?)?;
        let color = colors.values[key];
        (color[3] > 0).then_some(color)
    }
}

fn straight_rgba(linear: [f32; 4]) -> Rgba<u8> {
    let alpha = linear[3];
    if alpha == 0.0 {
        return Rgba([0; 4]);
    }
    let srgb = |p: f32| {
        let c = p / alpha;
        let v = if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (255.0 * v).round() as u8
    };
    Rgba([
        srgb(linear[0]),
        srgb(linear[1]),
        srgb(linear[2]),
        (alpha * 255.0).round() as u8,
    ])
}

impl PixelArt {
    fn render(
        &self,
        doc: &Document,
        order: &[usize],
        colors: &Colors,
        key: (&str, usize, u32),
        inactive: &BTreeSet<String>,
    ) -> Result<(RgbaImage, FrameMap), String> {
        let (action, beat, time_ms) = key;
        let [w, h] = self.canvas;
        let mut poses = BTreeMap::<&str, Affine2>::new();
        for &i in order {
            let layer = &self.layers[i];
            let parent = doc.parts[&layer.part]
                .parent
                .as_deref()
                .map(|id| poses[id])
                .unwrap_or(Affine2::IDENTITY);
            let k = layer.key(action, beat);
            let ang = doc
                .actions
                .get(action)
                .map_or(0.0, |a| a.angle(&layer.part, beat));
            let angle = if layer.reverse_angle { -ang } else { ang };
            let pose = parent
                * Affine2::from_angle_translation(
                    angle.to_radians(),
                    Vec2::from(layer.offset) + Vec2::from(k.shift),
                );
            if !pose.is_finite() {
                return Err(format!("{}: non-finite layer pose", layer.part));
            }
            poses.insert(layer.part.as_str(), pose);
        }
        let mut projected = Vec::new();
        for layer in &self.layers {
            let k = layer.key(action, beat);
            let rows = &layer.frames[k.frame];
            let pose = poses[layer.part.as_str()];
            let transform = pose * Affine2::from_translation(-Vec2::from(layer.pivot));
            let mut clipped = 0;
            let hidden = k.hidden || inactive.contains(&layer.part);
            if !hidden {
                for (y, row) in rows.iter().enumerate() {
                    for (x, key) in row.as_bytes().chunks_exact(colors.width).enumerate() {
                        let p =
                            transform.transform_point2(Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
                        if colors.values[key][3] > 0
                            && (p.min_element() < 0.0 || p.x >= w as f32 || p.y >= h as f32)
                        {
                            clipped += 1;
                        }
                    }
                }
            }
            let anchors = layer
                .anchors
                .iter()
                .map(|(id, xy)| {
                    (
                        id.clone(),
                        transform.transform_point2(Vec2::from(*xy)).to_array(),
                    )
                })
                .collect();
            projected.push(Projection {
                layer,
                rows,
                hidden,
                inverse: transform.inverse(),
                region: Region {
                    source_frame: k.frame,
                    transform: transform.to_cols_array(),
                    pivot: pose.translation.to_array(),
                    anchors,
                    clipped,
                    projected: 0,
                    visible: 0,
                    occluded_by: BTreeSet::new(),
                    runs: Vec::new(),
                },
            });
        }
        let mut image = RgbaImage::new(w.into(), h.into());
        let mut hits = Vec::with_capacity(projected.len());
        for (x, y, px) in image.enumerate_pixels_mut() {
            hits.clear();
            let point = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let mut cover: Option<&str> = None;
            for surface in projected.iter_mut().rev() {
                if let Some(rgba) = surface.sample(point, colors) {
                    surface.region.projected += 1;
                    if let Some(front) = cover {
                        surface.region.occluded_by.insert(front.to_string());
                        continue;
                    }
                    surface.region.cover(x as u16, y as u16);
                    hits.push(rgba);
                    if rgba[3] == 255 {
                        cover = Some(&surface.layer.part);
                    }
                }
            }
            *px = match hits.as_slice() {
                [] => Rgba([0; 4]),
                [only] => Rgba(*only),
                _ => straight_rgba(hits.iter().rev().fold([0.0; 4], |dst, src| {
                    composite_linear(dst, *src, ColorSpaceTag::Srgb, 1.0, BlendMode::Over)
                })),
            };
        }
        let map = FrameMap {
            action: action.into(),
            beat,
            time_ms,
            image_id: format!("{:016x}", content_hash(image.as_raw())),
            parts: projected
                .into_iter()
                .map(|p| (p.layer.part.clone(), p.region))
                .collect(),
        };
        Ok((image, map))
    }

    pub(crate) fn compile(
        &self,
        doc: &Document,
        id: &str,
    ) -> Result<(VoxletWorldBundle, Vec<FrameMap>), String> {
        let (colors, order) = self.prepare(doc)?;
        let inactive = doc.inactive_parts(&Default::default())?;
        let mut frames = Vec::new();
        let mut maps = Vec::new();
        let mut clips = Vec::new();
        let rest = [0, 1000];
        for (name, times, mode) in std::iter::once((REST, rest.as_slice(), LoopMode::Hold)).chain(
            doc.actions
                .iter()
                .map(|(name, a)| (name.as_str(), a.beats_ms.as_slice(), a.mode())),
        ) {
            let duration_ms = *times.last().unwrap();
            let mut keyframes = Vec::new();
            for (beat, &t) in times.iter().enumerate() {
                if name != REST || beat == 0 {
                    let (image, map) =
                        self.render(doc, &order, &colors, (name, beat, t), &inactive)?;
                    frames.push(image);
                    maps.push(map);
                }
                keyframes.push(BoneKeyframe {
                    t: (f64::from(t) / f64::from(duration_ms)) as f32,
                    frame_index: (frames.len() - 1) as u16,
                    easing: EasingKind::StepHold,
                    ..Default::default()
                });
            }
            clips.push(MotionClip3D {
                id: name.into(),
                duration_ms,
                mode,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "sprite_body".into(),
                    keyframes,
                }],
            });
        }
        let [w, h] = self.canvas;
        let (mut bundle, _) = build_dissected_world_bundle(&PackWriteParams {
            id,
            norm_frames: &frames,
            frame_size: [w.into(), h.into()],
            clip_ranges: &[],
            world_height_voxels: self.world_height.unwrap_or(h as f32),
            detected_bg_rgb: None,
            indexed_delta: Some(false),
        });
        // The existing sprite importer has a 12-unit preview minimum. Authored layers
        // have explicit physical dimensions, including miniature attachments.
        let height = self.world_height.unwrap_or(h as f32);
        if let voxlet_format::BoneVisual::PixelCard { size_voxels, .. } =
            &mut bundle.rigs[0].bones[0].visual
        {
            *size_voxels = [height * w as f32 / h as f32, height];
        }
        let camera = &mut bundle.camera_presets[0];
        camera.target[2] = height * 0.5;
        camera.ortho_height_voxels = height * 1.2 * (w as f32 / h as f32).max(1.0);
        camera.pitch_rad = 0.0;
        bundle.scroll_tour.clear();
        bundle.meta.description = "Layered RGBA8 entity".into();
        bundle.rigs[0].clips = clips;
        bundle.actors[0].behavior = voxlet_format::ActorBehavior::Stationary {
            clip_id: REST.into(),
            phase_offset_ms: 0,
        };
        Ok((bundle, maps))
    }
}
