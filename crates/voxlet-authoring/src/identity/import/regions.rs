//! Select explicit named identity groups from aligned sampled RGBA layers.
use crate::identity::{Group, Links, Table};
use crate::playback::Particle;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::{
    entity::REST,
    pipelines::image::{IdentityImport, SourceLayer},
};

type RectBounds = ([u32; 2], [u32; 2]);
type Request<'a> = (&'a super::ImportRegion, Option<RectBounds>);

pub(super) fn select(
    import: &IdentityImport,
    regions: &[super::ImportRegion],
) -> Result<(Vec<Table>, Vec<super::ImportRegion>), String> {
    if regions.is_empty() {
        return Err("expected at least one import region".into());
    }

    let split = import.split();
    let layers = import.layers();
    let layer_index: BTreeMap<&str, usize> = layers
        .iter()
        .enumerate()
        .map(|(index, layer)| (layer.part.as_str(), index))
        .collect();

    let mut requests: Vec<Vec<Request<'_>>> = vec![Vec::new(); layers.len()];
    let mut seen_groups = BTreeSet::new();
    for region in regions {
        if region.part.trim().is_empty() {
            return Err("import region part must not be blank".into());
        }
        let Some(&index) = layer_index.get(region.part.as_str()) else {
            return Err(format!("unknown import part {}", region.part));
        };
        if region.group.trim().is_empty() {
            return Err(format!(
                "import region group for part {} must not be blank",
                region.part
            ));
        }
        if !seen_groups.insert((index, region.group.as_str())) {
            return Err(format!(
                "duplicate import group {} for part {}",
                region.group, region.part
            ));
        }
        let bounds = region
            .rect
            .map(|rect| validate_rect(rect, split.canvas))
            .transpose()?;
        requests[index].push((region, bounds));
    }

    let revision = split.candidate.revision()?;
    let entity_id = &split.candidate.entity_id;
    let mut tables = Vec::new();
    let mut missed = Vec::new();

    for (layer, layer_requests) in layers.iter().zip(requests) {
        if layer_requests.is_empty() {
            continue;
        }
        let groups = select_layer(layer, &layer_requests, &mut missed)?;
        if groups.is_empty() {
            continue;
        }
        Links::validate_groups(&groups)?;
        tables.push(Table {
            entity_id: entity_id.clone(),
            revision: revision.clone(),
            part: layer.part.clone(),
            pixels: "front".into(),
            surface: "dots".into(),
            action: REST.into(),
            beat: 0,
            links: Links::Groups { groups },
        });
    }

    Ok((tables, missed))
}

fn validate_rect(
    [x, y, width, height]: [u32; 4],
    [canvas_w, canvas_h]: [u32; 2],
) -> Result<RectBounds, String> {
    if width == 0 || height == 0 {
        return Err("import region rect width and height must be positive".into());
    }
    let x_end = x
        .checked_add(width)
        .ok_or_else(|| "import region rect x + width overflowed".to_string())?;
    let y_end = y
        .checked_add(height)
        .ok_or_else(|| "import region rect y + height overflowed".to_string())?;
    if x_end > canvas_w || y_end > canvas_h {
        return Err("import region rect exceeds sampled canvas".into());
    }
    Ok(([x, y], [x_end, y_end]))
}

fn select_layer(
    layer: &SourceLayer,
    requests: &[Request<'_>],
    missed: &mut Vec<super::ImportRegion>,
) -> Result<Vec<Group>, String> {
    let samples = layer.samples.as_slice();
    let [ox, oy] = layer.origin;
    let mut claimed = vec![false; samples.len()];
    let mut groups = Vec::new();

    for &(region, bounds) in requests {
        let mut cells = Vec::new();
        let mut particles = Vec::new();
        visit_samples(samples, bounds, |idx| {
            let [x, y] = samples[idx];
            if std::mem::replace(&mut claimed[idx], true) {
                return Err(format!(
                    "overlapping import regions on part {} at ({x}, {y})",
                    layer.part
                ));
            }
            cells.push([x - ox, y - oy]);
            particles.push(Particle::Point {
                patch: "ink".into(),
                point_id: format!("p{x}_{y}"),
            });
            Ok(())
        })?;
        if cells.is_empty() {
            missed.push(region.clone());
        } else {
            groups.push(Group {
                id: region.group.clone(),
                cells,
                particles,
            });
        }
    }

    Ok(groups)
}

/// Walk row-major source samples inside `bounds` using binary search on `y` and each row's `x`.
fn visit_samples(
    samples: &[[u16; 2]],
    bounds: Option<RectBounds>,
    mut visit: impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    let Some(([x0, y0], [x1, y1])) = bounds else {
        for idx in 0..samples.len() {
            visit(idx)?;
        }
        return Ok(());
    };
    let mut cursor = samples.partition_point(|&[_, y]| u32::from(y) < y0);
    let y_end = cursor + samples[cursor..].partition_point(|&[_, y]| u32::from(y) < y1);
    while cursor < y_end {
        let row_y = samples[cursor][1];
        let row_len = samples[cursor..y_end].partition_point(|&[_, y]| y == row_y);
        let row = &samples[cursor..cursor + row_len];
        let x_start = row.partition_point(|&[x, _]| u32::from(x) < x0);
        let x_end = x_start + row[x_start..].partition_point(|&[x, _]| u32::from(x) < x1);
        for offset in x_start..x_end {
            visit(cursor + offset)?;
        }
        cursor += row_len;
    }
    Ok(())
}
