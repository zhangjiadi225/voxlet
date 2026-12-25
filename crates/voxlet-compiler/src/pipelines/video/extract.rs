use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use super::adapter::*;
use crate::media::storage::*;
use crate::media::validate::{check_project, check_target};
use crate::media::{save_sample, AnchorMode, SampleInput};
use voxlet_format::media::*;

#[derive(Clone, Debug, Default)]
pub struct ExtractOptions {
    /// Explicit targets replace the annotation selection for this invocation.
    pub targets: Vec<AnnotationTarget>,
    /// Empty selects every target in the selection.
    pub track_ids: Vec<String>,
    pub anchor: AnchorMode,
    pub pad_px: u32,
}

fn merge_shot(
    layers: &mut Vec<VideoLayerTrack>,
    target: &AnnotationTarget,
    shot: &ShotSpec,
    samples: Vec<LayerSample>,
    stamp: AdapterStamp,
) -> io::Result<()> {
    let track = if let Some(i) = layers.iter().position(|l| l.id == target.track_id) {
        let track = &mut layers[i];
        if track.entity_id != target.entity_id
            || track.kind != target.kind
            || track.blend != target.blend
        {
            return Err(invalid(format!(
                "incompatible track metadata for {}",
                track.id
            )));
        }
        track
    } else {
        let z_order = if target.kind == LayerKind::Background {
            -1
        } else {
            layers.len() as i32
        };
        layers.push(VideoLayerTrack {
            id: target.track_id.clone(),
            entity_id: target.entity_id.clone(),
            kind: target.kind,
            blend: target.blend,
            order: vec![OrderKeyframe {
                frame_id: 0,
                z_order,
            }],
            samples: vec![],
            particle: None,
            adapters: Default::default(),
        });
        layers.last_mut().unwrap()
    };
    let start = track
        .samples
        .partition_point(|s| s.frame_id < shot.start_frame);
    let end = track
        .samples
        .partition_point(|s| s.frame_id < shot.end_frame);
    track.samples.splice(start..end, samples);
    track.adapters.insert(shot.id.clone(), stamp);
    Ok(())
}

fn extract_shot(
    layers: &mut Vec<VideoLayerTrack>,
    annotations: &[AnnotationTarget],
    revision: u32,
    req: &AdapterRequest<'_>,
    adapter: &dyn VideoAdapter,
    opts: &ExtractOptions,
    stage: &Path,
) -> io::Result<()> {
    let result = run_checked(adapter, req)?;
    let stamp = AdapterStamp {
        id: adapter.id().into(),
        version: result.adapter_version,
    };
    let target = req.target;
    let prefix = format!("tracks/{}/", target.track_id);
    let mut samples = Vec::new();
    let mut plates = Vec::new();
    let has_plate = target.kind != LayerKind::Background
        && result.frames.iter().any(|f| f.background.is_some());
    let plate_id = format!("{}.background", target.track_id);
    if has_plate && annotations.iter().any(|t| t.track_id == plate_id) {
        return Err(invalid(format!(
            "clean plate conflicts with annotation {plate_id}"
        )));
    }
    for frame in result.frames {
        let id = frame.frame_id;
        let source = load_rgba8(&req.frames_dir.join(format!("f_{id:05}.png")))?;
        let sample = if let Some(rgba) = apply_matte(req, &frame, source)? {
            let emission = rgba_output(req.output_dir, frame.emission.as_ref())?;
            save_sample(
                stage,
                &prefix,
                SampleInput {
                    frame_id: id,
                    revision: Some(revision),
                    rgba: &rgba,
                    emission: emission.as_ref(),
                    confidence: frame.confidence,
                    provenance: ProvenanceKind::Estimated,
                    visibility: frame.visibility,
                    background: target.kind == LayerKind::Background,
                },
                opts.pad_px,
                opts.anchor,
            )?
        } else {
            let mut sample = LayerSample::occluded(id);
            sample.provenance = ProvenanceKind::Estimated;
            sample.confidence = frame.confidence;
            sample
        };
        samples.push(sample);
        if has_plate {
            let plate = if let Some(rgba) = rgba_output(req.output_dir, frame.background.as_ref())?
            {
                save_sample(
                    stage,
                    &format!("tracks/{plate_id}/"),
                    SampleInput {
                        frame_id: id,
                        revision: Some(revision),
                        rgba: &rgba,
                        emission: None,
                        confidence: frame.confidence,
                        provenance: ProvenanceKind::Estimated,
                        visibility: Visibility::Visible,
                        background: true,
                    },
                    opts.pad_px,
                    opts.anchor,
                )?
            } else {
                LayerSample::occluded(id)
            };
            plates.push(plate);
        }
    }
    merge_shot(layers, target, req.shot, samples, stamp.clone())?;
    if has_plate {
        let plate = AnnotationTarget {
            track_id: plate_id.clone(),
            entity_id: plate_id.clone(),
            label: plate_id,
            kind: LayerKind::Background,
            blend: BlendMode::Over,
            prompts: vec![],
        };
        merge_shot(layers, &plate, req.shot, plates, stamp)?;
    }
    Ok(())
}

/// Rework only the chosen shots and targets. All PNGs go to new revision paths;
/// the atomic project.json replacement is the commit point for readers.
pub fn extract_video_layers(
    project_dir: &Path,
    shot_ids: &[String],
    adapter: &dyn VideoAdapter,
    opts: &ExtractOptions,
) -> io::Result<VideoProject> {
    let root = project_dir.canonicalize()?;
    let manifest = local_path(&root, "project.json")?;
    let mut project: VideoProject = read_json(&manifest)?;
    check_project(&project)?;
    let shots: Vec<_> = project
        .shots
        .iter()
        .filter(|s| shot_ids.is_empty() || shot_ids.contains(&s.id))
        .cloned()
        .collect();
    if shot_ids.iter().any(|id| !shots.iter().any(|s| s.id == *id)) {
        return Err(invalid("unknown shot id"));
    }
    let annotations = if opts.targets.is_empty() {
        &project.annotations
    } else {
        &opts.targets
    };
    let targets: Vec<_> = annotations
        .iter()
        .filter(|t| opts.track_ids.is_empty() || opts.track_ids.contains(&t.track_id))
        .cloned()
        .collect();
    if targets.is_empty()
        || opts
            .track_ids
            .iter()
            .any(|id| !targets.iter().any(|t| t.track_id == *id))
    {
        return Err(invalid("empty or unknown extraction target"));
    }
    let mut seen = HashSet::new();
    for t in &targets {
        check_target(t, project.canvas, project.source.frame_count)?;
        if !seen.insert(&t.track_id) {
            return Err(invalid("duplicate extraction target"));
        }
        if !opts.targets.is_empty() {
            if let Some(old) = project
                .annotations
                .iter_mut()
                .find(|a| a.track_id == t.track_id)
            {
                let in_scope = |p: &AnnotationPrompt| {
                    shots
                        .iter()
                        .any(|s| (s.start_frame..s.end_frame).contains(&p.frame))
                };
                old.prompts.retain(|p| !in_scope(p));
                old.prompts
                    .extend(t.prompts.iter().filter(|p| in_scope(p)).cloned());
                old.prompts.sort_by_key(|p| p.frame);
                old.label.clone_from(&t.label);
                old.entity_id.clone_from(&t.entity_id);
                old.kind = t.kind;
                old.blend = t.blend;
            } else {
                project.annotations.push(t.clone());
            }
        }
    }
    project.revision = project
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid("revision overflow"))?;
    let stage = ScratchDir::new(&root)?;
    let frames_dir = local_path(&root, "source/frames")?;
    for shot in &shots {
        let frames = &project.frames[shot.start_frame as usize..shot.end_frame as usize];
        for target in &targets {
            let mut scoped = target.clone();
            scoped
                .prompts
                .retain(|p| (shot.start_frame..shot.end_frame).contains(&p.frame));
            let out = ScratchDir::new(&stage.0)?;
            let req = AdapterRequest {
                protocol: ADAPTER_PROTOCOL,
                frames_dir: &frames_dir,
                output_dir: &out.0,
                canvas: project.canvas,
                time_base: project.time_base,
                frames,
                shot,
                target: &scoped,
            };
            extract_shot(
                &mut project.layers,
                &project.annotations,
                project.revision,
                &req,
                adapter,
                opts,
                &stage.0,
            )?;
        }
    }
    check_project(&project)?;
    // Avoid filesystem probes for every unchanged PNG in a large project.
    let version = format!("/r{}/", project.revision);
    for blob in project
        .layers
        .iter()
        .flat_map(|t| &t.samples)
        .flat_map(LayerSample::blobs)
        .filter(|b| b.rel_path.contains(&version))
    {
        let path = local_path(&stage.0, &blob.rel_path)?;
        if path.is_file() {
            let dest = local_path(&root, &blob.rel_path)?;
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::rename(path, dest)?;
        }
    }
    write_json(&manifest, &project)?;
    Ok(project)
}
