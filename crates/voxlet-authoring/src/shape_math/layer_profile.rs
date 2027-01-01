//! Uncropped source drawings, registered by their PNG origins. No pose,
//! variant selection, painter occlusion or display quantization is applied.
use serde::{Deserialize, Serialize};
use voxlet_compiler::{
    entity::{Document, Representation, REST},
    pipelines::sprite::parts::LiveArt,
};
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub rep: String,
    pub part: String,
    /// Canvas rows for additional span detail. Totals always cover the tile.
    #[serde(default)]
    pub rows: Vec<u16>,
    /// Optional second set of row intervals at alpha >= n/255. Does not
    /// change nonzero support, bounds or drawing selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_alpha_min: Option<u8>,
}

#[derive(Debug, Serialize)]
pub struct Report<'a> {
    pub basis: &'static str,
    pub units: &'static str,
    pub coordinates: &'static str,
    pub rep: &'a str,
    pub canvas: [u16; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_alpha_min: Option<u8>,
    #[serde(flatten)]
    pub drawing: Drawing<'a>,
    pub mask_consumers: Vec<&'a str>,
    pub source: Support,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<Drawing<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub masked: Option<Support>,
    /// Pixels excluded entirely by the mask. Partial attenuation affects mass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded_pixels: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct Drawing<'a> {
    pub part: &'a str,
    pub tile: &'a str,
    pub origin: [u16; 2],
    pub size: [u16; 2],
    pub mask_only: bool,
}

#[derive(Debug, Serialize)]
pub struct Support {
    pub nonzero_pixels: u32,
    pub alpha_mass_px: f64,
    /// Canvas x, y, width, height. Empty support has no bounds.
    pub bounds: Option<[u16; 4]>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub y: u16,
    pub spans: Vec<[u16; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spans_at_min: Option<Vec<[u16; 2]>>,
}

struct Plane<'a> {
    drawing: Drawing<'a>,
    alpha: Vec<u8>,
    mask: Option<&'a str>,
}

pub(super) fn mask_consumers<'a>(live: &'a LiveArt, part: &str) -> Vec<&'a str> {
    live.layers
        .iter()
        .filter(|l| l.mask.as_deref() == Some(part))
        .map(|l| l.part.as_str())
        .collect()
}

fn charge(remaining: &mut usize, bytes: usize) -> Result<(), String> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or("layer profile exceeds the workspace budget, request fewer rows")?;
    Ok(())
}

fn extend(spans: &mut Vec<[u16; 2]>, x: u16, remaining: &mut usize) -> Result<(), String> {
    if let Some(last) = spans.last_mut().filter(|s| s[1] == x) {
        last[1] += 1;
    } else {
        charge(remaining, 256)?;
        spans.push([x, x + 1]);
    }
    Ok(())
}

impl<'a> Plane<'a> {
    fn read(
        doc: &Document,
        live: &'a LiveArt,
        canvas: [u16; 2],
        part: &str,
        remaining: &mut usize,
    ) -> Result<Self, String> {
        let layer = live
            .layers
            .iter()
            .find(|l| l.part == part)
            .ok_or("missing live layer")?;
        let (name, _) = layer.editable_tile(&doc.actions, REST, 0)?;
        let tile = live.tiles.get(name).ok_or("missing rest tile")?;
        let (w, h, pixels) = tile.rgba(canvas)?;
        // The PNG reader verifies both axes against the u16 canvas. Release
        // the color channels before decoding the second plane.
        charge(remaining, pixels.len() / 4)?;
        Ok(Self {
            drawing: Drawing {
                part: &layer.part,
                tile: name,
                origin: tile.origin,
                size: [w as u16, h as u16],
                mask_only: layer.mask_only,
            },
            alpha: pixels.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
            mask: layer.mask.as_deref(),
        })
    }

    fn at(&self, x: u16, y: u16) -> u8 {
        let [ox, oy] = self.drawing.origin;
        let [w, h] = self.drawing.size;
        if x < ox || y < oy || x - ox >= w || y - oy >= h {
            return 0;
        }
        self.alpha[usize::from(y - oy) * usize::from(w) + usize::from(x - ox)]
    }

    fn measure(
        &self,
        mask: Option<&Self>,
        input: &Request,
        slots: &[Option<usize>],
        remaining: &mut usize,
    ) -> Result<Support, String> {
        // Reserve the JSON object/array overhead as well as the compact
        // native vectors. Alternating alpha can produce a span per two pixels.
        let row_bytes = if input.row_alpha_min.is_some() {
            768
        } else {
            512
        };
        charge(remaining, row_bytes * input.rows.len())?;
        let minimum = u16::from(input.row_alpha_min.unwrap_or(0)) * 255;
        let mut rows: Vec<_> = input
            .rows
            .iter()
            .map(|&y| Row {
                y,
                spans: Vec::new(),
                spans_at_min: input.row_alpha_min.map(|_| Vec::new()),
            })
            .collect();
        let [ox, oy] = self.drawing.origin;
        let (mut left, mut top, mut right, mut bottom) = (u16::MAX, u16::MAX, 0, 0);
        let mut nonzero_pixels = 0;
        let mut mass = 0u64;
        for (j, row) in self
            .alpha
            .chunks_exact(usize::from(self.drawing.size[0]))
            .enumerate()
        {
            let y = oy + j as u16;
            let slot = slots[usize::from(y)];
            for (i, &a) in row.iter().enumerate() {
                if a == 0 {
                    continue;
                }
                let x = ox + i as u16;
                let product = u16::from(a) * u16::from(mask.map_or(255, |m| m.at(x, y)));
                if product == 0 {
                    continue;
                }
                nonzero_pixels += 1;
                mass += u64::from(product);
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
                if let Some(index) = slot {
                    let line = &mut rows[index];
                    extend(&mut line.spans, x, remaining)?;
                    if let Some(spans) = &mut line.spans_at_min {
                        if product >= minimum {
                            extend(spans, x, remaining)?;
                        }
                    }
                }
            }
        }
        Ok(Support {
            nonzero_pixels,
            alpha_mass_px: mass as f64 / 65025.,
            bounds: (nonzero_pixels > 0).then(|| [left, top, right - left, bottom - top]),
            rows,
        })
    }
}

pub fn solve<'a>(input: &'a Request, doc: &'a Document) -> Result<Report<'a>, String> {
    if input.row_alpha_min == Some(0) {
        return Err("row_alpha_min must be in 1..=255".into());
    }
    let Some(Representation::Pixels(art)) = doc.representations.get(&input.rep) else {
        return Err("layer_profile expects a pixel representation".into());
    };
    let live = art
        .live
        .as_ref()
        .ok_or("layer_profile requires live layers")?;
    let mut slots = vec![None; usize::from(art.canvas[1])];
    for (i, &y) in input.rows.iter().enumerate() {
        let slot = slots.get_mut(usize::from(y)).ok_or("row outside canvas")?;
        if slot.replace(i).is_some() {
            return Err("duplicate layer profile row".into());
        }
    }
    let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
    let plane = Plane::read(doc, live, art.canvas, &input.part, &mut remaining)?;
    let mask = plane
        .mask
        .map(|part| Plane::read(doc, live, art.canvas, part, &mut remaining))
        .transpose()?;
    let source = plane.measure(None, input, &slots, &mut remaining)?;
    let masked = mask
        .as_ref()
        .map(|m| plane.measure(Some(m), input, &slots, &mut remaining))
        .transpose()?;
    let excluded_pixels = masked
        .as_ref()
        .map(|m| source.nonzero_pixels - m.nonzero_pixels);
    Ok(Report {
        basis: "rest_source_alpha",
        units: "canvas_px",
        coordinates: "top-left origin, x right, y down, bounds [x,y,width,height], spans [x0,x1)",
        rep: &input.rep,
        canvas: art.canvas,
        row_alpha_min: input.row_alpha_min,
        drawing: plane.drawing,
        mask_consumers: mask_consumers(live, &input.part),
        source,
        mask: mask.map(|m| m.drawing),
        masked,
        excluded_pixels,
    })
}
