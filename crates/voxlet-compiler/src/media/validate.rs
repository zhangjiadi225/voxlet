use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use super::storage::*;
use crate::ValidationReport;
use voxlet_format::media::*;

fn report(result: io::Result<()>) -> ValidationReport {
    let mut report = ValidationReport::default();
    if let Err(e) = result {
        report.errors.push(e.to_string());
    }
    report
}

fn schema(version: u32) -> io::Result<()> {
    if version != MEDIA_SCHEMA_VERSION {
        return Err(invalid(format!("unsupported media schema {version}")));
    }
    Ok(())
}

fn check_blob(root: &Path, b: &BlobRef) -> io::Result<()> {
    if b.width == 0 || b.height == 0 {
        return Err(invalid("empty blob"));
    }
    check_image(&local_path(root, &b.rel_path)?, [b.width, b.height])
}

fn check_particle(root: &Path, particle: Option<&ParticleFieldSpec>) -> io::Result<()> {
    if let Some(p) = particle {
        if !p.radius_px.is_finite()
            || p.radius_px < 0.0
            || !(0.0..=1.0).contains(&p.opacity)
            || p.sampling == ParticleSampling::Stride(0)
        {
            return Err(invalid("invalid particle spec"));
        }
        if let Some(mask) = &p.mask {
            check_blob(root, mask)?;
        }
    }
    Ok(())
}

pub(crate) fn check_target(t: &AnnotationTarget, [w, h]: [u32; 2], count: u32) -> io::Result<()> {
    check_id(&t.track_id)?;
    check_id(&t.entity_id)?;
    for p in &t.prompts {
        if p.frame >= count
            || p.bbox_xywh.is_some_and(|[x, y, width, height]| {
                !PixelRect {
                    x: x as i32,
                    y: y as i32,
                    width,
                    height,
                }
                .within([w, h])
            })
            || p.positive_points
                .iter()
                .chain(&p.negative_points)
                .any(|[x, y]| !(0.0..w as f32).contains(x) || !(0.0..h as f32).contains(y))
        {
            return Err(invalid(format!("invalid annotation for {}", t.track_id)));
        }
    }
    Ok(())
}

pub fn check_project(p: &VideoProject) -> io::Result<()> {
    schema(p.schema_version)?;
    check_id(&p.id)?;
    p.time_base.validate().map_err(invalid)?;
    validate_frames(&p.frames).map_err(invalid)?;
    let count = p.source.frame_count;
    let start = p.frames[0].pts;
    let last = p.frames.last().unwrap();
    let end = last.pts + last.duration;
    let span = end
        .checked_sub(start)
        .ok_or_else(|| invalid("timeline overflow"))?;
    if p.canvas.contains(&0)
        || p.canvas != [p.source.width, p.source.height]
        || p.frames.len() != count as usize
        || p.source.time_base != p.time_base
        || p.time_base.frame_time_us(span).map_err(invalid)? != p.source.duration_us
        || p.audio.len() != p.source.audio_tracks as usize
    {
        return Err(invalid("project and source metadata disagree"));
    }
    let mut ids = HashSet::new();
    for track in &p.audio {
        check_id(&track.id)?;
        if !ids.insert(track.id.as_str())
            || track.sample_rate == 0
            || track.channels == 0
            || track.duration_samples == 0
            || !(start..end).contains(&track.start_pts)
            || track.duration_samples
                > p.time_base
                    .sample_at(end - track.start_pts, track.sample_rate)
                    .map_err(invalid)? as u64
        {
            return Err(invalid(format!("invalid audio bounds for {}", track.id)));
        }
    }
    ids.clear();
    let mut next = 0;
    for s in &p.shots {
        check_id(&s.id)?;
        if !ids.insert(s.id.as_str())
            || s.start_frame != next
            || s.end_frame > count
            || !(s.start_frame..s.end_frame).contains(&s.keyframe_id)
        {
            return Err(invalid(format!(
                "invalid half-open shot range for {}",
                s.id
            )));
        }
        next = s.end_frame;
    }
    if next != count {
        return Err(invalid("shots must cover the timeline"));
    }
    ids.clear();
    for target in &p.annotations {
        check_target(target, p.canvas, count)?;
        if !ids.insert(target.track_id.as_str()) {
            return Err(invalid("duplicate annotation target"));
        }
    }
    ids.clear();
    for layer in &p.layers {
        check_id(&layer.id)?;
        check_id(&layer.entity_id)?;
        if !ids.insert(layer.id.as_str()) {
            return Err(invalid(format!("duplicate layer {}", layer.id)));
        }
        layer
            .validate(p.frames.len(), p.canvas)
            .map_err(|e| invalid(format!("layer {}: {e}", layer.id)))?;
    }
    for edit in &p.edits {
        let id = edit.checked_layer_id().map_err(invalid)?;
        if !ids.contains(id) {
            return Err(invalid(format!("invalid edit for layer {id}")));
        }
    }
    Ok(())
}

pub fn validate_video_project(project_dir: &Path) -> ValidationReport {
    report((|| {
        let p: VideoProject = read_json(&local_path(project_dir, "project.json")?)?;
        check_project(&p)?;
        if read_json::<SourceMediaMeta>(&local_path(project_dir, "source/media.json")?)? != p.source
            || read_json::<Vec<FrameStamp>>(&local_path(project_dir, "source/frame-index.json")?)?
                != p.frames
        {
            return Err(invalid("source index does not match project"));
        }
        for stamp in &p.frames {
            let path = local_path(
                project_dir,
                &format!("source/frames/f_{:05}.png", stamp.frame_id),
            )?;
            check_image(&path, p.canvas)?;
        }
        for track in &p.audio {
            if !local_path(project_dir, &track.rel_path)?.is_file() {
                return Err(invalid(format!("missing audio {}", track.rel_path)));
            }
        }
        for layer in &p.layers {
            for blob in layer.samples.iter().flat_map(LayerSample::blobs) {
                check_blob(project_dir, blob)?;
            }
            check_particle(project_dir, layer.particle.as_ref())?;
        }
        Ok(())
    })())
}

pub(crate) fn checked_asset(dir: &Path) -> io::Result<MediaAsset> {
    let asset: MediaAsset = read_json(&local_path(dir, "asset.json")?)?;
    asset.validate_timeline().map_err(invalid)?;
    check_id(&asset.id)?;
    check_id(&asset.entity_id)?;
    if !(0.0..=1.0).contains(&asset.quality.mean_confidence)
        || read_json::<AssetProvenance>(&local_path(dir, "provenance.json")?)? != asset.provenance
    {
        return Err(invalid(format!(
            "invalid quality or provenance for {}",
            asset.id
        )));
    }
    for blob in asset.samples().iter().flat_map(LayerSample::blobs) {
        check_blob(dir, blob)?;
    }
    check_particle(dir, asset.particle.as_ref())?;
    image::image_dimensions(local_path(dir, &asset.preview_rel_path)?).map_err(io::Error::other)?;
    Ok(asset)
}

pub fn validate_media_asset(asset_dir: &Path) -> ValidationReport {
    report(checked_asset(asset_dir).map(|_| ()))
}

pub fn validate_asset_library(lib_dir: &Path) -> ValidationReport {
    report((|| {
        let cat: AssetCatalog = read_json(&local_path(lib_dir, "catalog.json")?)?;
        schema(cat.schema_version)?;
        let mut owners = HashMap::new();
        for entry in &cat.assets {
            let asset = checked_asset(&local_path(lib_dir, &entry.rel_path)?)?;
            if owners.insert(entry.id.as_str(), &entry.entity_id).is_some()
                || entry != &AssetSummary::from(&asset)
            {
                return Err(invalid(format!("stale catalog entry {}", entry.id)));
            }
        }
        let mut entities = HashSet::new();
        for file in std::fs::read_dir(local_path(lib_dir, "assets")?)? {
            let path = file?.path();
            if path.extension().is_some_and(|e| e == "vxasset") {
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| invalid("invalid asset path"))?;
                if !owners.contains_key(id) {
                    return Err(invalid(format!("unlisted asset {id}")));
                }
            }
        }
        for e in &cat.entities {
            check_id(&e.entity_id)?;
            let path = local_path(lib_dir, &format!("entities/{}.json", e.entity_id))?;
            if !entities.insert(&e.entity_id) || &read_json::<EntityRecord>(&path)? != e {
                return Err(invalid(format!("inconsistent entity {}", e.entity_id)));
            }
            for id in &e.asset_ids {
                if owners.remove(id.as_str()) != Some(&e.entity_id) {
                    return Err(invalid(format!("invalid catalog member {id}")));
                }
            }
        }
        if !owners.is_empty() {
            return Err(invalid("catalog has unassigned assets"));
        }
        Ok(())
    })())
}
