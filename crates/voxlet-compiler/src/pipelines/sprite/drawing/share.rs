//! The share directory contains only selected drawings and public clip metadata.
use super::Sheet;
use crate::media::storage;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clip {
    action: String,
    cells: Vec<u16>,
    edges_ms: Vec<u32>,
    #[serde(default)]
    looped: bool,
    #[serde(default)]
    anchors: BTreeMap<String, Vec<[f32; 2]>>,
    #[serde(default)]
    events: Vec<Event>,
    #[serde(default, skip_serializing)]
    contacts: Vec<Contact>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Event {
    name: String,
    time_ms: u32,
}

/// A reviewed anchor during an inclusive planted interval. Travel is the
/// cumulative screen-space offset of the cell origin at each sampled pose.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contact {
    anchor: String,
    first: usize,
    last: usize,
    #[serde(default)]
    travel_px: Vec<[f32; 2]>,
}

impl Clip {
    fn check(&self, reports: &mut Vec<Value>, remaining: &mut usize) -> Result<(), String> {
        if self.cells.is_empty()
            || self.edges_ms.len() != self.cells.len() + 1
            || self.edges_ms[0] != 0
            || self.edges_ms.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(format!(
                "{}: expected one increasing start per cell from zero and an exclusive end",
                self.action
            ));
        }
        if self
            .events
            .iter()
            .any(|e| e.name.trim().is_empty() || e.time_ms >= *self.edges_ms.last().unwrap())
        {
            return Err("expected named events inside the clip".into());
        }
        for (name, points) in &self.anchors {
            if name.trim().is_empty()
                || points.len() != self.cells.len()
                || points.iter().flatten().any(|p| !p.is_finite())
            {
                return Err("expected one finite point per pose for each named anchor".into());
            }
        }
        for contact in &self.contacts {
            let points = self
                .anchors
                .get(&contact.anchor)
                .and_then(|p| p.get(contact.first..=contact.last))
                .filter(|p| p.len() >= 2)
                .ok_or("contact needs a known anchor and at least two poses")?;
            if !contact.travel_px.is_empty()
                && (contact.travel_px.len() != points.len()
                    || contact.travel_px.iter().flatten().any(|p| !p.is_finite()))
            {
                return Err("expected a finite travel offset for every contact pose".into());
            }
            // Many overlapping requests can expand a short list of labels into
            // a quadratic number of JSON samples. Share the sheet result budget.
            let cost = points.len() * size_of::<Value>() + self.action.len() + contact.anchor.len();
            *remaining = remaining
                .checked_sub(cost)
                .ok_or("contact report exceeds the workspace budget")?;
            let point = |i: usize| {
                let offset = contact.travel_px.get(i).copied().unwrap_or_default();
                glam::DVec2::from(points[i].map(f64::from))
                    + glam::DVec2::from(offset.map(f64::from))
            };
            let start = point(0);
            let drift: Vec<_> = (0..points.len())
                .map(|i| point(i).distance(start))
                .collect();
            reports.push(
                json!({"action":self.action,"anchor":contact.anchor,"first":contact.first,
                "last":contact.last,"drift_px":drift}),
            );
        }
        Ok(())
    }
}

impl Sheet {
    pub(super) fn share(&self, out: &Path, mut clips: Vec<Clip>) -> Result<Value, String> {
        if clips.is_empty() {
            return Err("select at least one clip".into());
        }
        let mut names = BTreeSet::new();
        let mut slots = BTreeMap::new();
        let mut reports = Vec::new();
        let mut remaining = voxlet_format::VoxletLimits::default().max_uncompressed_bytes;
        for clip in &mut clips {
            if clip.action.trim().is_empty() || !names.insert(clip.action.clone()) {
                return Err("expected distinct, named clips".into());
            }
            clip.check(&mut reports, &mut remaining)?;
            for cell in &mut clip.cells {
                self.origin(*cell)?;
                let next = slots.len() as u16;
                *cell = *slots.entry(*cell).or_insert(next);
            }
        }
        let count = slots.len() as u16;
        let cols = count.min(self.options.grid[0]);
        let grid = [cols, count.div_ceil(cols)];
        let mut atlas = self.layout(grid)?;
        let [w, h] = self.canvas;
        for (cell, slot) in slots {
            self.copy(
                cell,
                &mut atlas,
                u32::from(slot % cols) * w,
                u32::from(slot / cols) * h,
            )?;
        }
        // Invisible samples can still carry private color data.
        for pixel in atlas.pixels_mut() {
            if pixel[3] == 0 {
                pixel.0 = [0; 4];
            }
        }
        let manifest = json!({"version":1,"image":"atlas.png","grid":grid,"cell_size":self.canvas,"clips":clips});
        let path = out.join("atlas.png");
        storage::save_rgba8(&path, &atlas).map_err(|e| e.to_string())?;
        storage::write_json(&out.join("animation.json"), &manifest).map_err(|e| e.to_string())?;
        let png = fs::read(path).map_err(|e| e.to_string())?;
        // Insert the untrusted names last, as JSON text, never HTML or script.
        let html = include_str!("player.html")
            .replace("{{atlas}}", &STANDARD.encode(&png))
            .replace(
                "{{manifest}}",
                &manifest.to_string().replace('<', "\\u003c"),
            );
        fs::write(out.join("index.html"), &html).map_err(|e| e.to_string())?;
        Ok(
            json!({"kind":"share","atlas_bytes":png.len(),"html_bytes":html.len(),
            "unique_cells":count,"clips":clips.len(),"contacts":reports}),
        )
    }
}

#[test]
fn repeated_intervals_share_one_contact_budget() {
    let clip: Clip =
        serde_json::from_value(json!({"action":"plant","cells":[0,1],"edges_ms":[0,60,120],
        "anchors":{"toe":[[1,2],[1,2]]},"contacts":[{"anchor":"toe","first":0,"last":1}]}))
        .unwrap();
    let mut reports = Vec::new();
    let mut remaining = 3 * size_of::<Value>();
    clip.check(&mut reports, &mut remaining).unwrap();
    assert!(clip.check(&mut reports, &mut remaining).is_err());
    assert_eq!(reports.len(), 1);
}
