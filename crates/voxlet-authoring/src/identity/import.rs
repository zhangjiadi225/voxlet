//! Unconfirmed named identity suggestions derived from aligned source-plane imports.
mod regions;

use super::{links, Links, Table};
use crate::playback::Particle;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::{Document, Representation},
    pipelines::{image::IdentityImport, sprite::parts::LiveArt, surface::SurfaceModel},
};

// Reject explicit `rect: null` while still allowing omitted `rect`.
fn present_rect<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<[u32; 4]>, D::Error> {
    <[u32; 4]>::deserialize(deserializer).map(Some)
}

/// Caller-supplied region on the sampled canvas for grouping authored ink pixels.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRegion {
    pub part: String,
    pub group: String,
    /// Half-open `[x, y, width, height]` on the sampled canvas; omit to select all ink.
    #[serde(default, deserialize_with = "present_rect")]
    pub rect: Option<[u32; 4]>,
}

/// Assemble unconfirmed named identity suggestions from a real aligned source import.
pub fn suggest_import(import: &IdentityImport, regions: &[ImportRegion]) -> Result<Value, String> {
    let (tables, unconfirmed) = regions::select(import, regions)?;
    let split = import.split();
    let doc = &split.candidate;
    let Some(Representation::Surface(model)) = doc.representations.get("dots") else {
        return Err("expected a particle representation".into());
    };
    let Some(Representation::Pixels(front)) = doc.representations.get("front") else {
        return Err("expected a pixel representation".into());
    };
    let live = front.live.as_ref().ok_or("expected live pixel layers")?;
    let origins: BTreeMap<&str, [u16; 2]> = import
        .layers()
        .iter()
        .map(|l| (l.part.as_str(), l.origin))
        .collect();
    for table in &tables {
        verify_table(table, doc, live, model, &origins)?;
    }

    let point_counts = split.source_point_counts();
    let layers: Vec<Value> = import
        .layers()
        .iter()
        .map(|layer| {
            let excluded: usize = point_counts.get(layer.part.as_str()).map_or(0, |patches| {
                patches
                    .iter()
                    .filter(|e| *e.0 != "ink")
                    .map(|(_, n)| *n)
                    .sum()
            });
            json!({
                "part": layer.part,
                "input_index": layer.input_index,
                "origin": layer.origin,
                "visible": layer.samples.len(),
                "excluded": excluded,
            })
        })
        .collect();
    let unconfirmed: Vec<Value> = unconfirmed
        .into_iter()
        .map(|r| json!({ "part": r.part, "group": r.group, "reason": "no_visible_ink" }))
        .collect();

    Ok(json!({
        "basis": "sampled_ink",
        "confirmed": false,
        "source_size": import.source_size(),
        "canvas": split.canvas,
        "layers": layers,
        "tables": tables,
        "unconfirmed": unconfirmed,
    }))
}

fn verify_table(
    table: &Table,
    doc: &Document,
    live: &LiveArt,
    model: &SurfaceModel,
    origins: &BTreeMap<&str, [u16; 2]>,
) -> Result<(), String> {
    let trace_origin = *origins
        .get(table.part.as_str())
        .ok_or_else(|| format!("unknown layer {}", table.part))?;
    let Links::Groups { groups } = &table.links else {
        return Err("suggested identity tables must use explicit groups".into());
    };
    let ink = model
        .nodes
        .get(&table.part)
        .and_then(|node| node.patches.get("ink"))
        .ok_or("missing ink surface patch")?;

    let total: usize = groups.iter().map(|g| g.cells.len()).sum();
    let (mut cells, mut point_ids) = (Vec::with_capacity(total), Vec::with_capacity(total));
    for group in groups {
        if group.cells.len() != group.particles.len() {
            return Err(format!(
                "{}/{}: cell count {} does not match particle count {}",
                table.part,
                group.id,
                group.cells.len(),
                group.particles.len()
            ));
        }
        for (&cell, particle) in group.cells.iter().zip(&group.particles) {
            let point_id = match particle {
                Particle::Point { patch, point_id } if patch == "ink" => point_id.as_str(),
                _ => return Err("suggested identity tables only bind ink surface points".into()),
            };
            cells.push(cell);
            point_ids.push((group.id.as_str(), point_id));
        }
    }

    let (frame, rgba) = doc.source_cells(
        &table.pixels,
        &table.part,
        &table.action,
        table.beat,
        &cells,
    )?;
    if rgba.len() != point_ids.len() {
        return Err(format!("{}: source pixel count mismatch", table.part));
    }
    let tile_origin = live_tile_origin(live, &table.part, frame)?;
    if tile_origin != trace_origin {
        return Err(format!(
            "{}: live tile origin {:?} does not match sampled layer origin {:?}",
            table.part, tile_origin, trace_origin
        ));
    }
    for ((cell, (group_id, point_id)), px) in cells.into_iter().zip(point_ids).zip(rgba) {
        let [x, y] = links::grid_cell(point_id)?;
        if x.checked_sub(tile_origin[0]) != Some(cell[0])
            || y.checked_sub(tile_origin[1]) != Some(cell[1])
        {
            return Err(format!(
                "{}/{}: local cell {:?} does not match sampled point {}",
                table.part, group_id, cell, point_id
            ));
        }
        let (_, visible, material) = ink.point(point_id)?;
        if !visible || px[3] == 0 || px[..3] != material.rgb {
            return Err(format!(
                "{}: suggested identity pixel and surface colors disagree",
                table.part
            ));
        }
    }
    Ok(())
}

fn live_tile_origin(live: &LiveArt, part: &str, frame: usize) -> Result<[u16; 2], String> {
    let layer = live
        .layers
        .iter()
        .find(|l| l.part == part)
        .ok_or_else(|| format!("missing live layer {part}"))?;
    let tile_name = layer
        .frames
        .get(frame)
        .ok_or_else(|| format!("missing drawing frame {frame} for {part}"))?;
    live.tiles
        .get(tile_name)
        .map(|tile| tile.origin)
        .ok_or_else(|| format!("missing drawing tile {tile_name}"))
}
