//! V5 source. Original drawings are inline so saving, transferring or reopening
//! the entity does not require a workstation, file URL resolver or source tree.
//! Part IDs own the hierarchy. The array owns only the painter's order.
mod motion;

use super::PixelArt;
use crate::entity::{unique_names, Document, Product, SourceMap, REST};
use crate::media::storage::{check_id, content_hash, tight_alpha_bbox_nonzero};
use crate::pipelines::sprite::{hand_drawn::read_png, pack_writer::sprite_stage};
use base64::{engine::general_purpose::STANDARD, Engine};
use glam::{Quat, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use voxlet_format::{
    BoneVisual, CardFacing, LayerSampling, LayerTile, LiveLayer, LiveLayers, PixelCardAsset,
    RigBoneSpec, RigTemplate, VoxletLimits, VoxletWorldBundle,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveArt {
    #[serde(deserialize_with = "unique_names")]
    pub tiles: BTreeMap<String, PngTile>,
    /// Back to front. Each part occurs exactly once, in any hierarchy order.
    pub layers: Vec<LayerSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PngTile {
    /// Standard padded base64, static straight RGBA8 PNG, tagged sRGB or untagged.
    pub png: String,
    /// Origin of the supplied rectangle before removing zero-alpha margins.
    #[serde(default)]
    pub origin: [u16; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerSource {
    pub part: String,
    /// Absolute canvas pixels. Top left is zero, Y increases downwards.
    pub pivot: [f32; 2],
    #[serde(default, deserialize_with = "unique_names")]
    pub anchors: BTreeMap<String, [f32; 2]>,
    /// Local drawing indices reference named source tiles. Unkeyed clips use zero.
    pub frames: Vec<String>,
    #[serde(default, deserialize_with = "unique_names")]
    pub keys: BTreeMap<String, Vec<DrawingKey>>,
    #[serde(default = "linear")]
    pub sampling: LayerSampling,
    /// Sample the named part's alpha in its own animated canvas transform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mask_only: bool,
}

fn linear() -> LayerSampling {
    LayerSampling::Linear
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DrawingKey {
    pub frame: u16,
    pub hidden: bool,
}

impl LayerSource {
    pub(crate) fn rest_frame(&self) -> Result<u16, String> {
        match self.keys.get(REST).map(Vec::as_slice) {
            None => Ok(0),
            Some([key]) if !key.hidden && usize::from(key.frame) < self.frames.len() => {
                Ok(key.frame)
            }
            _ => Err(format!("{}: expected one visible rest drawing", self.part)),
        }
    }
}

type TileMap = BTreeMap<String, LayerTile>;

impl LiveArt {
    pub(crate) fn validate(&self, doc: &Document, art: &PixelArt) -> Result<(), String> {
        if !art.layers.is_empty() || !art.palette.is_empty() || art.observed.is_some() {
            return Err("live layers cannot share a view with baked palette layers".into());
        }
        let [w, h] = art.canvas;
        let height = art.world_height.unwrap_or(h as f32);
        let max_bytes = VoxletLimits::default().max_uncompressed_bytes;
        if w == 0
            || h == 0
            || !height.is_finite()
            || height <= 0.
            || usize::from(w) * usize::from(h) >= max_bytes / 4
        {
            return Err("invalid live canvas dimensions or world height".into());
        }
        if self.tiles.len() > u16::MAX as usize || self.layers.len() != doc.parts.len() {
            return Err("expected one live layer per part and at most 65535 tiles".into());
        }
        let mut remaining = max_bytes;
        for (name, tile) in &self.tiles {
            check_id(name).map_err(|e| e.to_string())?;
            if tile.png.is_empty() || tile.origin[0] >= w || tile.origin[1] >= h {
                return Err(format!("{name}: missing tile PNG or origin outside canvas"));
            }
            remaining = remaining
                .checked_sub(tile.png.len())
                .ok_or("inline PNGs exceed byte budget")?;
        }
        let mut seen = BTreeSet::new();
        let mut masks = BTreeSet::new();
        for layer in &self.layers {
            let part = &layer.part;
            if part == "*" {
                return Err("'*' is reserved for resetting all layer overrides".into());
            }
            if !doc.parts.contains_key(part) || !seen.insert(part) {
                return Err(format!("unknown or duplicate live layer {part}"));
            }
            if let Some(mask) = &layer.mask {
                if layer.mask_only || part == mask || !doc.parts.contains_key(mask) {
                    return Err(format!("{part}: invalid live mask '{mask}'"));
                }
                masks.insert(mask);
            }
            if !(0.0..=w as f32).contains(&layer.pivot[0])
                || !(0.0..=h as f32).contains(&layer.pivot[1])
                || layer
                    .anchors
                    .iter()
                    .any(|(id, p)| check_id(id).is_err() || !Vec2::from(*p).is_finite())
            {
                return Err(format!("{part}: invalid canvas pivot or anchor"));
            }
            if layer.frames.is_empty() || layer.frames.len() > u16::MAX as usize {
                return Err(format!("{part}: expected 1..65535 local drawings"));
            }
            for name in &layer.frames {
                if !self.tiles.contains_key(name) {
                    return Err(format!("{part}: missing tile {name}"));
                }
            }
            for (action, keys) in &layer.keys {
                if action == REST {
                    layer.rest_frame()?;
                    continue;
                }
                if doc.actions.get(action).is_none_or(|a| {
                    keys.len() != a.beats_ms.len() || (a.looped && keys.first() != keys.last())
                }) || keys.iter().any(|k| k.frame as usize >= layer.frames.len())
                {
                    return Err(format!("{part}/{action}: invalid local drawing keys"));
                }
            }
        }
        for layer in &self.layers {
            if masks.contains(&layer.part) && layer.mask.is_some() {
                return Err(format!("{}: nested or circular live mask", layer.part));
            }
            if layer.mask_only && !masks.contains(&layer.part) {
                return Err(format!("{}: unused mask-only layer", layer.part));
            }
        }
        Ok(())
    }

    fn cards(&self, id: &str, canvas: [u16; 2]) -> Result<(Vec<PixelCardAsset>, TileMap), String> {
        let mut tiles = TileMap::new();
        let mut cards = Vec::<PixelCardAsset>::new();
        let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
        let mut by_content = BTreeMap::<_, Vec<usize>>::new();
        for (name, tile) in &self.tiles {
            let (origin, width, height, pixels) =
                tile.decode(canvas).map_err(|s| format!("{name}: {s}"))?;
            // Origins are independent of texture identity. Verify the bytes as
            // well as the digest so even a hash collision cannot alias drawings.
            let candidates = by_content
                .entry((width, height, content_hash(&pixels)))
                .or_default();
            let index = if let Some(&i) = candidates
                .iter()
                .find(|&&i| cards[i].rgba_frames[0] == pixels)
            {
                i
            } else {
                remaining = remaining
                    .checked_sub(pixels.len())
                    .ok_or("RGBA tiles exceed byte budget")?;
                let i = cards.len();
                candidates.push(i);
                cards.push(PixelCardAsset {
                    id: format!("{id}.tile.{name}"),
                    width,
                    height,
                    pivot_uv: [0., 1.],
                    facing: CardFacing::FixedPlane,
                    frames: vec![],
                    rgba_frames: vec![pixels],
                    card_palette: vec![],
                    indexed_delta_frames: vec![],
                });
                i
            };
            tiles.insert(
                name.clone(),
                LayerTile {
                    card_id: cards[index].id.clone(),
                    origin,
                },
            );
        }
        Ok((cards, tiles))
    }

    pub(crate) fn compile(
        &self,
        doc: &Document,
        art: &PixelArt,
        rep: &str,
        id: &str,
        drawings: Option<&Product>,
    ) -> Result<(VoxletWorldBundle, TileMap), String> {
        let (cards, tiles) = match drawings {
            Some(Product {
                bundle,
                locations: SourceMap::LiveLayers { tiles, .. },
            }) => (bundle.cards.clone(), tiles.clone()),
            _ => self.cards(id, art.canvas)?,
        };
        let height = art.world_height.unwrap_or(art.canvas[1] as f32);
        let pivots: BTreeMap<_, _> = self
            .layers
            .iter()
            .map(|l| (l.part.as_str(), Vec2::from(l.pivot)))
            .collect();
        let mut indices = BTreeMap::new();
        let mut bones = Vec::new();
        for part in doc.part_order()? {
            let parent = doc.parts[part].parent.as_deref();
            let delta = pivots[part] - parent.map_or(Vec2::ZERO, |p| pivots[p]);
            indices.insert(part, bones.len() as u16);
            bones.push(RigBoneSpec {
                id: part.into(),
                parent_index: parent.map(|p| indices[p]),
                rest_offset: delta.extend(0.).to_array(),
                rest_rotation_quat: Quat::IDENTITY.to_array(),
                rest_scale: [1.; 3],
                visual: BoneVisual::Empty,
            });
        }
        let layers = self
            .layers
            .iter()
            .map(|l| LiveLayer {
                bone_index: indices[l.part.as_str()],
                pivot: l.pivot,
                anchors: l.anchors.clone(),
                sampling: l.sampling,
                mask_bone: l.mask.as_deref().map(|part| indices[part]),
                mask_only: l.mask_only,
                frames: l.frames.iter().map(|name| tiles[name].clone()).collect(),
            })
            .collect();
        let extensions = doc.compile_live_extensions(
            rep,
            &indices,
            LiveLayers {
                canvas: art.canvas,
                world_height: height,
                layers,
            },
        )?;
        let rig = RigTemplate {
            id: format!("{id}.rig"),
            bones,
            clips: motion::clips(doc, rep, &self.layers)?,
            walk_reference_speed: 0.,
            sockets: vec![],
            extensions: Some(extensions),
        };
        let mut world = sprite_stage(id, rig, &[REST.into()], height, cards);
        world.meta.description = "Independent RGBA8 layers".into();
        world.scroll_tour.clear();
        let camera = &mut world.camera_presets[0];
        camera.target = [0., 0., height * 0.5];
        camera.pitch_rad = 0.;
        camera.ortho_height_voxels = height;
        Ok((world, tiles))
    }
}

impl PngTile {
    /// Encode straight RGBA8 samples for a portable live drawing.
    pub fn from_rgba(
        width: u32,
        height: u32,
        rgba: &[u8],
        origin: [u16; 2],
    ) -> Result<Self, String> {
        use image::ImageEncoder;
        if width == 0
            || height == 0
            || (width as usize)
                .checked_mul(height as usize)
                .and_then(|px| px.checked_mul(4))
                != Some(rgba.len())
        {
            return Err("Invalid drawing dimensions".into());
        }
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            png: STANDARD.encode(png),
            origin,
        })
    }

    /// Decode an uncropped source tile for authoring. Origin stays in canvas coordinates.
    pub fn rgba(&self, canvas: [u16; 2]) -> Result<(u32, u32, Vec<u8>), String> {
        let image = self.image(canvas)?;
        Ok((image.width(), image.height(), image.into_raw()))
    }

    pub(crate) fn image(&self, [w, h]: [u16; 2]) -> Result<image::RgbaImage, String> {
        let [x, y] = self.origin;
        if x >= w || y >= h || self.png.len() > VoxletLimits::default().max_uncompressed_bytes {
            return Err("drawing origin or PNG exceeds source limits".into());
        }
        let png = STANDARD.decode(&self.png).map_err(|e| e.to_string())?;
        read_png(Cursor::new(png), (1, 1), [(w - x).into(), (h - y).into()])
    }

    fn decode(&self, canvas: [u16; 2]) -> Result<([u16; 2], u16, u16, Vec<u8>), String> {
        let [x, y] = self.origin;
        let image = self.image(canvas)?;
        let bounds =
            tight_alpha_bbox_nonzero(&image, 0).ok_or("empty drawing, use a hidden key")?;
        let cropped = image::imageops::crop_imm(
            &image,
            bounds.x as u32,
            bounds.y as u32,
            bounds.width,
            bounds.height,
        )
        .to_image();
        Ok((
            [x + bounds.x as u16, y + bounds.y as u16],
            bounds.width as u16,
            bounds.height as u16,
            cropped.into_raw(),
        ))
    }
}
