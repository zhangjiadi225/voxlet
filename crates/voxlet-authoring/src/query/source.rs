//! Read the exact editable inputs at the current revision, independently of
//! compression, draw order, and the selected playback frame.
use serde_json::{json, Value};
use voxlet_compiler::entity::{Document, Representation, SourceMap};
use voxlet_compiler::pipelines::sprite::{parse_hex_rgba, parts::PixelArt};

/// Counts use the exact per-beat visibility map used by RecolorVisible. Do
/// not infer a source swatch from the composited (possibly blended) color.
pub(super) fn pixel_colors(
    doc: &Document,
    locations: &SourceMap,
    rep: &str,
    action: &str,
    part: &str,
) -> Result<Value, String> {
    let Some(Representation::Pixels(art)) = doc.representations.get(rep) else {
        return Err("expected a pixel representation".into());
    };
    let SourceMap::Pixels { frames } = locations else {
        return Err("palette edits require a baked pixel layer".into());
    };
    let layer = art
        .layers
        .iter()
        .find(|layer| layer.part == part)
        .ok_or("missing pixel layer")?;
    let mut beats = Vec::new();
    for frame in frames.iter().filter(|f| f.action == action) {
        let region = frame.parts.get(part).ok_or("missing pixel ownership")?;
        let rows = layer
            .frames
            .get(region.source_frame)
            .ok_or("missing source frame")?;
        let hits = region.visible_glyphs(rows, art.glyph_width())?;
        let sampled = doc
            .actions
            .get(action)
            .map_or(frame.beat, |a| a.sampled_beat(frame.beat));
        beats.push(json!({
            "beat":frame.beat, "sampled_beat":sampled, "time_ms":frame.time_ms,
            "source_frame":region.source_frame, "hits":hits
        }));
    }
    if beats.is_empty() {
        return Err("unknown pixel action".into());
    }
    let mut palette = Vec::new();
    for (glyph, color) in &art.palette {
        palette.push(json!({"glyph":glyph,"rgba":parse_hex_rgba(color)?}));
    }
    Ok(
        json!({"pixel_colors":{"part":part,"action":action,"rep":rep,"units":"canvas_px",
        "locked":doc.parts[part].locked,"palette":palette,"beats":beats}}),
    )
}

/// Keep describe lightweight. A source request also returns the exact PNG
/// inputs for the requested local drawings, without unrelated layers.
pub(super) fn live_layer(
    art: &PixelArt,
    part: &str,
    frame: Option<usize>,
    include_tiles: bool,
) -> Result<Value, String> {
    let live = art.live.as_ref().ok_or("missing live layers")?;
    let (index, layer) = live
        .layers
        .iter()
        .enumerate()
        .find(|(_, l)| l.part == part)
        .ok_or("missing source layer")?;
    let frames = match frame {
        Some(i) => std::slice::from_ref(layer.frames.get(i).ok_or("unknown source frame")?),
        None => layer.frames.as_slice(),
    };
    let mut data = json!({"kind":"pixels","canvas":art.canvas,"layer_index":index,"live":true,
        "pivot":layer.pivot,"anchors":layer.anchors,"sampling":layer.sampling,
        "keys":layer.keys,"frame_count":layer.frames.len(),"first_frame":frame.unwrap_or(0),"frames":frames});
    if let Some(mask) = &layer.mask {
        data["mask"] = json!(mask);
    }
    if layer.mask_only {
        data["mask_only"] = json!(true);
    }
    if include_tiles {
        for name in frames {
            data["tiles"][name] = json!(live.tiles.get(name).ok_or("missing tile")?);
        }
    }
    Ok(data)
}

pub(super) fn inspect(
    doc: &Document,
    rep: &str,
    part: &str,
    frame: Option<usize>,
    patch: Option<&str>,
    point_id: Option<&str>,
) -> Result<Value, String> {
    let spec = doc.parts.get(part).ok_or("unknown part")?;
    let source = match doc
        .representations
        .get(rep)
        .ok_or("unknown representation")?
    {
        Representation::Pixels(art) if art.live.is_some() => {
            if patch.is_some() || point_id.is_some() {
                return Err("pixel source uses a layer and optional frame index".into());
            }
            live_layer(art, part, frame, true)?
        }
        Representation::Pixels(art) => {
            if patch.is_some() || point_id.is_some() {
                return Err("pixel source uses a layer and optional frame index".into());
            }
            let (index, layer) = art
                .layers
                .iter()
                .enumerate()
                .find(|(_, l)| l.part == part)
                .ok_or("missing source layer")?;
            let frames = match frame {
                Some(i) => std::slice::from_ref(layer.frames.get(i).ok_or("unknown source frame")?),
                None => layer.frames.as_slice(),
            };
            json!({"kind":"pixels","canvas":art.canvas,"palette":art.palette,"layer_index":index,
                "offset":layer.offset,"pivot":layer.pivot,"anchors":layer.anchors,"poses":layer.poses,"keys":layer.keys,
                "reverse_angle":layer.reverse_angle,"frame_count":layer.frames.len(),
                "first_frame":frame.unwrap_or(0),"frames":frames,"glyph_width":art.glyph_width(),
                "observed":art.observed.as_ref().map(|o|json!({"source_id":o.source_id,"grid":o.grid,"group":o.group,
                    "regions":o.regions.get(part),"hidden_pixels":"unknown"}))})
        }
        Representation::Surface(model) => {
            if frame.is_some() {
                return Err("particle sources are in rest coordinates".into());
            }
            let node = model.nodes.get(part).ok_or("missing source node")?;
            let name = patch.ok_or("specify a patch from describe")?;
            let p = node.patches.get(name).ok_or("unknown source patch")?;
            let data = if let Some(id) = point_id {
                let (sample, visible, material) = p.point(id)?;
                json!({"point_id":id,"point":sample,"visible":visible,"material":material,
                    "center":p.center,"rotation_deg":p.rotation_deg})
            } else {
                json!(p)
            };
            json!({"kind":"surface","offset":node.offset,"axis":node.axis,"binding":node.binding,"anchors":node.anchors,
                "spacing":p.spacing.unwrap_or(model.spacing),"patch":name,"data":data})
        }
    };
    Ok(json!({"rep":rep,"part":part,"spec":spec,"source":source}))
}
