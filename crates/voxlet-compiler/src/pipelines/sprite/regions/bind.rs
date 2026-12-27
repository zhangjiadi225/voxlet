use super::super::parts::{Budget, Layer, LayerKey, PixelArt};
use super::{Analysis, Candidate};
use crate::entity::{Action, Document, Part, Representation, AUTHORING_VERSION};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub source_id: String,
    pub entity_id: String,
    pub rep: String,
    #[serde(default)]
    pub license: String,
    pub parts: Vec<Assignment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<Clip>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub action: String,
    /// One start per source frame followed by the exclusive end time.
    pub edges_ms: Vec<u32>,
    #[serde(default)]
    pub looped: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub part: String,
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    /// One list of assigned region numbers per frame. Empty means unobserved.
    pub regions: Vec<Vec<u32>>,
    /// Confirmed canvas positions. The default keeps a fixed canvas origin.
    #[serde(default)]
    pub pivots: Vec<[u16; 2]>,
}

type Palette = BTreeMap<[u8; 4], String>;

fn palette(images: &[RgbaImage]) -> Result<Palette, String> {
    // A confirmed color lives in a sorted set, an editable swatch and the
    // host's serialized result. Stop before allocating all three for a photo.
    let capacity = voxlet_format::VoxletLimits::default().max_uncompressed_bytes / 256;
    let mut colors = BTreeSet::new();
    for px in images
        .iter()
        .flat_map(|im| im.pixels())
        .filter(|p| p[3] != 0)
    {
        colors.insert(px.0);
        if colors.len() > capacity {
            return Err("editable palette exceeds the workspace budget".into());
        }
    }
    let width = format!("{:x}", colors.len().saturating_sub(1)).len();
    Ok(colors
        .into_iter()
        .enumerate()
        .map(|(i, c)| (c, format!("{i:0width$x}")))
        .collect())
}

impl Confirmation {
    pub(super) fn bind(
        &self,
        analysis: &Analysis,
        images: &[RgbaImage],
    ) -> Result<Document, String> {
        let count = images.len();
        let mut actions = BTreeMap::new();
        if let Some(clip) = &self.clip {
            if clip.edges_ms.len() != count + 1 {
                return Err("expected one start per frame and an end time".into());
            }
            actions.insert(
                clip.action.clone(),
                Action {
                    beats_ms: clip.edges_ms.clone(),
                    looped: clip.looped,
                    ..Action::default()
                },
            );
        } else if count != 1 {
            return Err("multiple frames require a confirmed clip clock".into());
        }
        let mut budget = Budget::new(
            analysis.canvas,
            1 + self.clip.as_ref().map_or(0, |c| c.edges_ms.len()),
            self.parts.len(),
        )?;
        let mut parts = BTreeMap::new();
        let mut assigned: Vec<_> = analysis
            .frames
            .iter()
            .map(|f| vec![false; f.regions.len()])
            .collect();
        let mut bindings = BTreeMap::new();
        for a in &self.parts {
            if bindings.insert(&a.part, a).is_some() {
                return Err(format!("duplicate part {}", a.part));
            }
            if a.regions.len() != count || (!a.pivots.is_empty() && a.pivots.len() != count) {
                return Err(format!(
                    "{}: expected assignments and any supplied pivots for every frame",
                    a.part
                ));
            }
            if a.pivots
                .iter()
                .any(|p| p[0] > analysis.canvas[0] || p[1] > analysis.canvas[1])
            {
                return Err("pivot outside the source canvas".into());
            }
            for (i, ids) in a.regions.iter().enumerate() {
                for id in ids {
                    let index = id.checked_sub(1).ok_or("region numbers start at one")? as usize;
                    let used = assigned[i]
                        .get_mut(index)
                        .ok_or_else(|| format!("frame {i}: unknown region {id}"))?;
                    if std::mem::replace(used, true) {
                        return Err(format!("frame {i}: region {id} already assigned"));
                    }
                }
            }
            parts.insert(
                a.part.clone(),
                Part {
                    role: a.role.clone(),
                    parent: a.parent.clone(),
                    side: a.side.clone(),
                    tags: vec![],
                    locked: Default::default(),
                    limits_deg: None,
                },
            );
        }
        if assigned.iter().flatten().any(|used| !*used) {
            return Err("every visible region needs an explicit owner".into());
        }
        let colors = palette(images)?;
        let mut layers = Vec::new();
        for a in &self.parts {
            let parent = match &a.parent {
                Some(id) => Some(*bindings.get(id).ok_or("unknown parent")?),
                None => None,
            };
            layers.push(a.layer(
                parent,
                analysis,
                images,
                &colors,
                self.clip.as_ref(),
                &mut budget,
            )?);
        }
        let art = PixelArt {
            canvas: analysis.canvas,
            live: None,
            observed: Some(super::Origin {
                source_id: analysis.source_id.clone(),
                grid: analysis.grid,
                group: analysis.group,
                regions: self
                    .parts
                    .iter()
                    .map(|a| (a.part.clone(), a.regions.clone()))
                    .collect(),
            }),
            world_height: None,
            layers,
            palette: colors
                .into_iter()
                .map(|(rgba, key)| (key, format!("#{:08x}", u32::from_be_bytes(rgba))))
                .collect(),
        };
        let doc = Document {
            schema_version: AUTHORING_VERSION,
            entity_id: self.entity_id.clone(),
            display_name: String::new(),
            license: self.license.clone(),
            tags: vec![],
            parts,
            actions,
            action_provenance: BTreeMap::new(),
            model_provenance: None,
            sockets: Default::default(),
            params: BTreeMap::new(),
            drivers: BTreeMap::new(),
            direction_variants: BTreeMap::new(),
            representations: BTreeMap::from([(self.rep.clone(), Representation::Pixels(art))]),
        };
        // Compare the actual decoded card. Hidden RGB under zero alpha has no
        // visible owner and is normalized to transparent black in editable rows.
        let product = doc.encode(&self.rep)?.decode()?;
        let card = &product.bundle.cards[0];
        for (i, frame) in images.iter().enumerate() {
            let index = if self.clip.is_some() { i + 1 } else { 0 };
            let pixels = card
                .decode_true_color_frame_rgba(index)
                .ok_or("missing imported frame")?;
            if pixels.len() != frame.as_raw().len()
                || frame
                    .pixels()
                    .zip(pixels.as_chunks::<4>().0)
                    .any(|(a, b)| a[3] != b[3] || (b[3] != 0 && a.0 != *b))
            {
                return Err(format!("visible pixels changed at frame {i}"));
            }
        }
        Ok(doc)
    }
}

impl Assignment {
    fn pivot(&self, frame: usize) -> [i32; 2] {
        self.pivots
            .get(frame)
            .copied()
            .unwrap_or_default()
            .map(i32::from)
    }

    fn layer(
        &self,
        parent: Option<&Self>,
        report: &Analysis,
        images: &[RgbaImage],
        palette: &Palette,
        clip: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Layer, String> {
        let regions = |i: usize| {
            self.regions[i]
                .iter()
                .map(move |&id| &report.frames[i].regions[id as usize - 1])
        };
        let offset = |i| {
            let [x, y] = self.pivot(i);
            let [a, b] = parent.map_or([0, 0], |p| p.pivot(i));
            [(x - a) as f32, (y - b) as f32]
        };
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for i in 0..images.len() {
            let [px, py] = self.pivot(i);
            for Candidate { bounds, .. } in regions(i) {
                let [x, y, w, h] = bounds.map(i32::from);
                left = left.min(x - px);
                top = top.min(y - py);
                right = right.max(x + w - px);
                bottom = bottom.max(y + h - py);
            }
        }
        if left == i32::MAX {
            return Err(format!("{}: no visible source region", self.part));
        }
        let stride = palette
            .values()
            .next()
            .ok_or("no visible source colors")?
            .len();
        // The editable rectangle follows the union relative to the moving pivot.
        let row_bytes = ((right - left) as usize).saturating_mul(stride);
        budget.charge(
            row_bytes
                .saturating_add(24)
                .saturating_mul((bottom - top) as usize)
                .saturating_mul(images.len()),
        )?;
        let mut frames = Vec::new();
        let mut track = Vec::new();
        let base = offset(0);
        for (i, image) in images.iter().enumerate() {
            let [px, py] = self.pivot(i);
            let mut rows = vec![".".repeat(row_bytes); (bottom - top) as usize];
            for region in regions(i) {
                for (x, y) in region.coords() {
                    let color = image.get_pixel(x.into(), y.into()).0;
                    let start = (i32::from(x) - px - left) as usize * stride;
                    rows[(i32::from(y) - py - top) as usize]
                        .replace_range(start..start + stride, &palette[&color]);
                }
            }
            let [x, y] = offset(i);
            track.push(LayerKey {
                frame: if frames.last() == Some(&rows) {
                    frames.len() - 1
                } else {
                    frames.push(rows);
                    frames.len() - 1
                },
                shift: [x - base[0], y - base[1]],
                hidden: self.regions[i].is_empty(),
            });
        }
        let mut keys = BTreeMap::new();
        if let Some(clip) = clip {
            let end = if clip.looped { 0 } else { track.len() - 1 };
            track.push(track[end]);
            keys.insert(clip.action.clone(), track);
        }
        Ok(Layer {
            part: self.part.clone(),
            offset: base,
            pivot: [-left as f32, -top as f32],
            anchors: BTreeMap::new(),
            frames,
            poses: BTreeMap::new(),
            keys,
            reverse_angle: false,
        })
    }
}
