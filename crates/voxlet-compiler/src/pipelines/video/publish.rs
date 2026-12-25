use crate::media::storage::*;
use crate::media::validate::{check_project, checked_asset};
use crate::media::write_asset;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use voxlet_format::media::*;

/// Listing a slice is the explicit review decision. No automatic publication of drafts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReviewedSlice {
    pub asset_id: String,
    pub track_id: String,
    pub shot_id: String,
    /// Optional half-open subrange in original project frames.
    pub frame_range: Option<[u32; 2]>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub action_name: String,
    #[serde(default)]
    pub facing: String,
    #[serde(default)]
    pub loopable: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PromoteOptions {
    pub slices: Vec<ReviewedSlice>,
}

#[derive(Clone, Debug, Default)]
pub struct AssetQuery {
    pub entity_id: Option<String>,
    pub kind: Option<MediaAssetKind>,
    pub tags: Vec<String>,
    pub action: Option<String>,
    pub facing: Option<String>,
}

fn copy_blob(project: &Path, asset: &Path, blob: &mut BlobRef, rel: String) -> io::Result<()> {
    let source = local_path(project, &blob.rel_path)?;
    check_image(&source, [blob.width, blob.height])?;
    let dest = local_path(asset, &rel)?;
    fs::create_dir_all(dest.parent().unwrap())?;
    fs::copy(source, dest)?;
    blob.rel_path = rel;
    Ok(())
}

fn stage_slice(
    project_dir: &Path,
    project: &VideoProject,
    dir: &Path,
    slice: &ReviewedSlice,
) -> io::Result<()> {
    let track = project
        .layers
        .iter()
        .find(|t| t.id == slice.track_id)
        .ok_or_else(|| invalid("unknown track"))?;
    let shot = project
        .shots
        .iter()
        .find(|s| s.id == slice.shot_id)
        .ok_or_else(|| invalid("unknown shot"))?;
    let [start, end] = slice
        .frame_range
        .unwrap_or([shot.start_frame, shot.end_frame]);
    if start < shot.start_frame || end > shot.end_frame || start >= end {
        return Err(invalid("reviewed range outside shot"));
    }
    let mut frames = project.frames[start as usize..end as usize].to_vec();
    let origin = frames[0].pts;
    let mut samples = Vec::with_capacity(frames.len());
    let mut sum = 0.0f64;
    for stamp in &mut frames {
        let index = track
            .samples
            .binary_search_by_key(&stamp.frame_id, |s| s.frame_id)
            .map_err(|_| invalid(format!("missing reviewed frame {}", stamp.frame_id)))?;
        let mut sample = track.samples[index].clone();
        stamp.frame_id -= start;
        stamp.pts = stamp
            .pts
            .checked_sub(origin)
            .ok_or_else(|| invalid("clip timestamp overflow"))?;
        sample.frame_id = stamp.frame_id;
        sample.rect.x = -(sample.anchor_px[0].round() as i32);
        sample.rect.y = -(sample.anchor_px[1].round() as i32);
        for (name, channel) in [
            ("color", &mut sample.color),
            ("alpha", &mut sample.alpha),
            ("emission", &mut sample.emission),
            ("flow", &mut sample.flow),
            ("depth", &mut sample.depth),
        ] {
            if let Some(blob) = channel {
                copy_blob(
                    project_dir,
                    dir,
                    blob,
                    format!("{name}/f_{:05}.png", sample.frame_id),
                )?;
            }
        }
        sum += f64::from(sample.confidence);
        samples.push(sample);
    }
    let mean_confidence = (sum / samples.len() as f64) as f32;
    let mut particle = track.particle.clone();
    if let Some(mask) = particle.as_mut().and_then(|p| p.mask.as_mut()) {
        copy_blob(project_dir, dir, mask, "particle/mask.png".into())?;
    }
    let adapter = track.adapters.get(&shot.id);
    let mut asset = MediaAsset {
        schema_version: MEDIA_SCHEMA_VERSION,
        id: slice.asset_id.clone(),
        revision: 1,
        entity_id: track.entity_id.clone(),
        kind: match track.kind {
            LayerKind::Background => MediaAssetKind::BackgroundPlate,
            LayerKind::Subject => MediaAssetKind::CharacterClip,
            LayerKind::Effect | LayerKind::Overlay => MediaAssetKind::EffectClip,
        },
        tags: slice.tags.clone(),
        dominant_colors: vec![],
        preview_rel_path: "preview.png".into(),
        payload: MediaPayload::Clip(MediaClip {
            time_base: project.time_base,
            color_space: project.source.color_space,
            layer_kind: track.kind,
            blend: track.blend,
            frames,
            samples,
            action_name: slice.action_name.clone(),
            facing: slice.facing.clone(),
            loopable: slice.loopable,
        }),
        particle,
        quality: AssetQuality {
            status: QualityStatus::Reviewed,
            mean_confidence,
            psnr_db: None,
            ssim: None,
        },
        provenance: AssetProvenance {
            source_project_id: Some(project.id.clone()),
            source_shot_id: Some(shot.id.clone()),
            source_frame_range: Some([start, end]),
            adapter_id: adapter.map(|a| a.id.clone()),
            adapter_version: adapter.map(|a| a.version.clone()),
        },
    };
    write_asset(dir, &mut asset)?;
    checked_asset(dir)?;
    Ok(())
}

pub fn promote_assets_to_library(
    project_dir: &Path,
    library_dir: &Path,
    opts: &PromoteOptions,
) -> io::Result<Vec<PathBuf>> {
    let project: VideoProject = read_json(&local_path(project_dir, "project.json")?)?;
    check_project(&project)?;
    if opts.slices.is_empty() {
        return Err(invalid("no reviewed slices"));
    }
    let assets = local_path(library_dir, "assets")?;
    fs::create_dir_all(&assets)?;
    let mut ids = HashSet::new();
    let mut staged = Vec::new();
    for slice in &opts.slices {
        check_id(&slice.asset_id)?;
        let dest = local_path(&assets, &format!("{}.vxasset", slice.asset_id))?;
        if !ids.insert(&slice.asset_id) || dest.exists() {
            return Err(invalid(format!(
                "asset id already in use: {}",
                slice.asset_id
            )));
        }
        let tmp = ScratchDir::new(&assets)?;
        stage_slice(project_dir, &project, &tmp.0, slice)?;
        staged.push((tmp, dest));
    }
    let mut dirs = Vec::new();
    for (tmp, dest) in staged {
        tmp.publish(&dest)?;
        dirs.push(dest);
    }
    rebuild_asset_catalog(library_dir)?;
    Ok(dirs)
}

/// Rebuild from standalone manifests, including after an interrupted catalog write.
pub fn rebuild_asset_catalog(library_dir: &Path) -> io::Result<AssetCatalog> {
    let mut assets = Vec::new();
    let mut groups = BTreeMap::<String, EntityRecord>::new();
    for entry in fs::read_dir(local_path(library_dir, "assets")?)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir()
            || entry.path().extension().is_none_or(|ext| ext != "vxasset")
        {
            continue;
        }
        let asset: MediaAsset = read_json(&local_path(&entry.path(), "asset.json")?)?;
        check_id(&asset.id)?;
        check_id(&asset.entity_id)?;
        let summary = AssetSummary::from(&asset);
        if asset.schema_version != MEDIA_SCHEMA_VERSION
            || library_dir.join(&summary.rel_path) != entry.path()
        {
            return Err(invalid(format!(
                "invalid asset at {}",
                entry.path().display()
            )));
        }
        let entity = groups
            .entry(asset.entity_id.clone())
            .or_insert_with(|| EntityRecord {
                entity_id: asset.entity_id.clone(),
                display_name: asset.entity_id,
                tags: vec![],
                asset_ids: vec![],
            });
        entity.tags.extend(asset.tags);
        entity.asset_ids.push(asset.id);
        assets.push(summary);
    }
    assets.sort_by(|a, b| a.id.cmp(&b.id));
    let mut entities = Vec::new();
    for mut entity in groups.into_values() {
        let file = local_path(library_dir, &format!("entities/{}.json", entity.entity_id))?;
        if file.exists() {
            entity.display_name = read_json::<EntityRecord>(&file)?.display_name;
        }
        entity.tags.sort();
        entity.tags.dedup();
        entity.asset_ids.sort();
        write_json(&file, &entity)?;
        entities.push(entity);
    }
    let catalog = AssetCatalog {
        schema_version: MEDIA_SCHEMA_VERSION,
        entities,
        assets,
    };
    write_json(&local_path(library_dir, "catalog.json")?, &catalog)?;
    Ok(catalog)
}

pub fn search_asset_library(
    library_dir: &Path,
    query: &AssetQuery,
) -> io::Result<Vec<AssetSummary>> {
    let catalog: AssetCatalog = read_json(&local_path(library_dir, "catalog.json")?)?;
    if catalog.schema_version != MEDIA_SCHEMA_VERSION {
        return Err(invalid("unsupported catalog version"));
    }
    Ok(catalog
        .assets
        .into_iter()
        .filter(|a| {
            query.entity_id.as_ref().is_none_or(|id| id == &a.entity_id)
                && query.kind.is_none_or(|k| k == a.kind)
                && query.tags.iter().all(|t| a.tags.contains(t))
                && query
                    .action
                    .as_ref()
                    .is_none_or(|v| a.action.as_ref() == Some(v))
                && query
                    .facing
                    .as_ref()
                    .is_none_or(|v| a.facing.as_ref() == Some(v))
        })
        .collect())
}
