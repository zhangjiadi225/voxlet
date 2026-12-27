//! Render an isolated replay from checked artifacts. This operation never changes a live session.
mod deviation;
pub(super) use deviation::calibration_deviation;
#[cfg(test)]
mod tests;
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path, time::Instant};
use voxlet_authoring::{
    playback::Replay,
    repository::{load_product, Allocation, Capture, ImageProof, Review, SceneView},
};
use voxlet_compiler::{
    entity::{EntityBuildReport, SourceMap, REST},
    media::storage,
    pipelines::surface::probes::Detail,
};
use voxlet_format::{fnv1a_64, VoxletWorldBundle};
use voxlet_gpu::VoxletGpuRenderer;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Render {
    op: String,
    reps: Vec<String>,
    action: String,
    times_ms: Vec<u32>,
    /// Absolute camera yaw and pitch in degrees. Empty selects the asset's camera.
    views_deg: Vec<[f32; 2]>,
    size: [u32; 2],
    detail: Option<Detail>,
    particle_budget: Option<u32>,
    /// Additional leave-one-part-out comparison on rigid or skinned particle draws.
    compare_part: Option<String>,
}
impl Default for Render {
    fn default() -> Self {
        Self {
            op: "render".into(),
            reps: vec![],
            action: REST.into(),
            times_ms: vec![0],
            views_deg: vec![],
            size: [640, 520],
            detail: None,
            particle_budget: None,
            compare_part: None,
        }
    }
}

pub(super) fn save(
    root: &Path,
    artifact: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
    capture: Option<Capture>,
) -> Result<ImageProof, String> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    let image_id = format!("{:016x}", fnv1a_64(&bytes));
    let path = ImageProof::file_path(artifact, &image_id, capture.as_ref())?;
    let p = storage::local_path(root, &path).map_err(|e| e.to_string())?;
    crate::commands::write_once(&p, &bytes)?;
    Ok(ImageProof {
        artifact: artifact.into(),
        path,
        image_id,
        capture,
    })
}

fn capture(
    world: &VoxletWorldBundle,
    frame: &voxlet_sim::SimFrameSnapshot,
    pose: &voxlet_sim::observation::ActorPose,
    size: [u32; 2],
    detail: Option<Detail>,
    rendered: &voxlet_gpu::InspectedFrame,
) -> Result<Capture, String> {
    let camera = &frame.camera;
    let allocations = rendered
        .allocations
        .iter()
        .map(|draw| {
            let i = &frame.surfel_instances[draw.index];
            let asset = &world.surfels[i.surfel_index as usize];
            Allocation {
                actor: world.actors[i.actor_index as usize].id.clone(),
                asset: asset.id.clone(),
                total: asset.point_count() as u32,
                desired: draw.desired,
                drawn: draw.count,
                sample_interval: draw.sample_interval,
                radius_multiplier: draw.radius_mul,
                compute: draw.compute,
                point_list: draw.point_list,
            }
        })
        .collect();
    Ok(Capture {
        actor: pose.actor_id.clone(),
        requested_clip: pose.requested.clone(),
        actual_clip: pose.resolved.clone().ok_or("unresolved action")?,
        time_ms: frame.time_ms,
        view_rad: [camera.yaw_rad, camera.pitch_rad],
        target: camera.target.to_array(),
        ortho_height: camera.ortho_height_voxels,
        size,
        detail,
        budget: rendered.budget,
        expected_particle_draws: Some(frame.surfel_instances.len()),
        allocations,
        calibration_revision: None,
        view_id: None,
        variant_basis: pose.variant_basis.clone(),
        active_params: pose
            .resolved_params
            .iter()
            .map(|p| (p.id.clone(), p.value))
            .collect(),
    })
}

/// Keep exact RGBA8 differences and their magnitude. Independent runs on
/// the same GPU can differ by one code value at a few splatted pixels.
fn difference(actual: &[u8], other: &[u8], width: u32) -> Value {
    debug_assert_eq!(actual.len(), other.len());
    debug_assert_eq!(actual.len() % 4, 0);
    let width = width as usize;
    let pixels = actual.len() / 4;
    let mut edges = [false; 4];
    let mut changed = 0usize;
    let mut above_one = 0usize;
    let mut peak = 0u8;
    for (i, (a, b)) in actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(other.as_chunks::<4>().0)
        .enumerate()
    {
        let delta = (0..4)
            .map(|i| a[i].abs_diff(b[i]))
            .max()
            .unwrap_or_default();
        changed += usize::from(delta > 0);
        if delta > 1 {
            above_one += 1;
            // Contact can also come from shading. Report the evidence without
            // guessing that geometry extends beyond the camera.
            let x = i % width;
            edges[0] |= x == 0;
            edges[1] |= x == width - 1;
            edges[2] |= i < width;
            edges[3] |= i >= pixels - width;
        }
        peak = peak.max(delta);
    }
    let touched: Vec<_> = ["left", "right", "top", "bottom"]
        .into_iter()
        .zip(edges)
        .filter_map(|(name, hit)| hit.then_some(name))
        .collect();
    json!({"changed_pixels":changed,"above_one_level_pixels":above_one,
        "max_channel_delta":peak,"difference_edges":touched})
}

#[test]
fn frame_comparison_distinguishes_a_single_level_from_a_visible_change() {
    let reference = [0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    let actual = [0, 0, 0, 255, 0, 1, 0, 255, 0, 0, 6, 252];
    assert_eq!(
        difference(&actual, &reference, 3),
        json!({"changed_pixels":2,"above_one_level_pixels":1,"max_channel_delta":6,
            "difference_edges":["right","top","bottom"]})
    );
    let mut center = [0u8; 36];
    center[0] = 1;
    center[16] = 200;
    assert_eq!(
        difference(&center, &[0; 36], 3)["difference_edges"],
        json!([])
    );
}

fn force_detail(bundle: &mut VoxletWorldBundle, detail: Option<Detail>) -> Result<(), String> {
    if let Some(detail) = detail {
        for s in &mut bundle.surfels {
            let tier = detail
                .level(&s.lod_levels)
                .copied()
                .ok_or("missing detail tier")?;
            s.lod_levels = vec![tier];
        }
    }
    Ok(())
}

fn part_index(bundle: &VoxletWorldBundle, map: &SourceMap, part: &str) -> Result<u32, String> {
    let SourceMap::Surface { parts } = map else {
        return Err("use visibility probes for individual pixel layers".into());
    };
    let asset = parts
        .get(part)
        .and_then(|p| p.surfel_id.as_ref())
        .ok_or("no draw for comparison part")?;
    let index = bundle
        .surfels
        .iter()
        .position(|s| s.id == *asset)
        .ok_or("unbound comparison part")?;
    Ok(index as u32)
}

/// Omit a single instance (or its particle part) at the same evaluated instant.
/// This measures a change in the rendered frame, including shading and shadows.
pub(super) fn compare(root: &Path, view: SceneView, request: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Compare {
        op: String,
        actor: String,
        camera: String,
        time_ms: u32,
        size: [u32; 2],
        #[serde(default)]
        compare_part: Option<String>,
        #[serde(default)]
        detail: Option<Detail>,
        #[serde(default)]
        particle_budget: Option<u32>,
    }
    let req: Compare = serde_json::from_value(request).map_err(|e| e.to_string())?;
    let [w, h] = req.size;
    if !req.size.iter().all(|d| (16..=4096).contains(d)) {
        return Err("expected dimensions in 16..4096".into());
    }
    let scene = view.scene();
    let artifact = format!(
        "scene-{:016x}",
        fnv1a_64(&serde_json::to_vec(&scene.stage).map_err(|e| e.to_string())?)
    );
    let map = scene.source_map(&req.actor)?;
    let camera = scene.camera(&req.camera)?;
    let idx = req
        .compare_part
        .as_deref()
        .map(|part| part_index(&scene.world, map, part))
        .transpose()?;
    let mut world = view.into_world();
    force_detail(&mut world, req.detail)?;
    let bundle = &world;
    let mut replay = Replay::new(bundle);
    replay.sim.camera = camera;
    let observed = replay.at_view(req.time_ms)?;
    let pose = observed.actor(&req.actor)?;
    let mut renderer = VoxletGpuRenderer::new_headless(1).map_err(|e| e.to_string())?;
    renderer
        .try_upload_bundle(bundle)
        .map_err(|e| format!("scene render GPU upload failed: {e}"))?;
    if let Some(limit) = req.particle_budget {
        renderer.set_max_surfel_points_per_frame(limit);
    }
    let inspection = renderer
        .inspect_frame(bundle, &observed.frame, req.size, Some((pose, idx)))
        .map_err(|e| e.to_string())?;
    let proof = capture(
        bundle,
        &observed.frame,
        pose,
        req.size,
        req.detail,
        &inspection,
    )?;
    let (reference, other) = inspection.reference.ok_or("missing reference frame")?;
    let actual = inspection.rgba;
    let mut result = difference(&actual, &reference, w);
    result["without_particles"] = json!(other.active_surfels);
    result["requested_clip"] = json!(pose.requested);
    result["fixed_particle_plan"] = json!(true);
    result["op"] = json!(req.op);
    result["actor"] = json!(req.actor);
    result["actual_clip"] = json!(pose.resolved);
    result["time_ms"] = json!(observed.frame.time_ms);
    result["camera"] = json!(req.camera);
    result["size"] = json!(req.size);
    result["detail"] = json!(req.detail);
    result["particles"] = json!(inspection.stats.active_surfels);
    result["without_part"] = json!(req.compare_part);
    result["image"] = json!(save(root, &artifact, w, h, &actual, Some(proof))?);
    result["reference"] = json!(save(root, &artifact, w, h, &reference, None)?);
    Ok(result)
}

pub(super) fn render(
    root: &Path,
    build: &EntityBuildReport,
    calibration_revision: Option<String>,
    req: Render,
) -> Result<Value, String> {
    let [width, height] = req.size;
    if req.op != "render"
        || !req.size.iter().all(|d| (16..=4096).contains(d))
        || req.times_ms.is_empty()
        || req.times_ms.windows(2).any(|v| v[0] >= v[1])
        || req
            .views_deg
            .iter()
            .any(|[y, p]| !y.is_finite() || !(-90.0..=90.0).contains(p))
    {
        return Err("expected increasing times, finite views and dimensions in 16..4096".into());
    }
    let mut renderer = VoxletGpuRenderer::new_headless(1).map_err(|e| e.to_string())?;
    if let Some(limit) = req.particle_budget {
        renderer.set_max_surfel_points_per_frame(limit);
    }
    let mut images = BTreeMap::new();
    let mut evidence = vec![];
    let mut revision = None;
    let reps = if req.reps.is_empty() {
        build.representations.keys().cloned().collect()
    } else {
        req.reps
    };
    for key in reps {
        let rep = build
            .representations
            .get(&key)
            .ok_or("missing representation")?;
        let asset = rep.asset.as_ref().ok_or("missing artifact")?;
        if revision
            .replace(&asset.revision)
            .is_some_and(|r| r != &asset.revision)
        {
            return Err("render representations belong to different revisions".into());
        }
        let artifact = &asset.artifact;
        let mut product = load_product(root, rep)?;
        let bundle = &mut product.bundle;
        force_detail(bundle, req.detail)?;
        let actor = &bundle.actors.first().ok_or("missing preview actor")?.id;
        let isolate = match (&product.locations, &req.compare_part) {
            (SourceMap::Surface { .. }, Some(id)) => {
                Some(part_index(bundle, &product.locations, id)?)
            }
            _ => None,
        };
        renderer
            .try_upload_bundle(bundle)
            .map_err(|e| format!("GPU upload failed for representation '{key}': {e}"))?;
        let mut frames = Vec::new();
        let views: Vec<_> = if req.views_deg.is_empty() {
            vec![None]
        } else {
            req.views_deg.iter().copied().map(Some).collect()
        };
        for view in views {
            let mut replay = Replay::new(bundle);
            if let Some([yaw, pitch]) = view {
                replay.sim.camera.yaw_rad = yaw.to_radians();
                replay.sim.camera.pitch_rad = pitch.to_radians();
            }
            replay.play(actor, &req.action)?;
            for &time in &req.times_ms {
                let observed = replay.at_view(time)?;
                let pose = observed.actor(actor)?;
                let clip = &pose.resolved;
                let frame = &observed.frame;
                let t = Instant::now();
                let inspection = renderer
                    .inspect_frame(
                        bundle,
                        frame,
                        req.size,
                        isolate.map(|idx| (pose, Some(idx))),
                    )
                    .map_err(|e| e.to_string())?;
                let elapsed = t.elapsed().as_secs_f64() * 1000.;
                let mut info = capture(bundle, frame, pose, req.size, req.detail, &inspection)?;
                info.calibration_revision = calibration_revision.clone();
                let proof = save(root, artifact, width, height, &inspection.rgba, Some(info))?;
                let comparison = if let Some((without, other)) = inspection.reference {
                    let mut diff = difference(&inspection.rgba, &without, width);
                    diff["without_particles"] = json!(other.active_surfels);
                    diff["fixed_particle_plan"] = json!(true);
                    diff["without"] = json!(req.compare_part);
                    diff["reference"] = json!(save(root, artifact, width, height, &without, None)?);
                    Some(diff)
                } else {
                    None
                };
                evidence.push(json!({"rep":key,"time_ms":frame.time_ms,"actor":actor,"actual_clip":clip,
                    "yaw":frame.camera.yaw_rad,"pitch":frame.camera.pitch_rad,"target":frame.camera.target,"size":req.size,
                    "ortho_height":frame.camera.ortho_height_voxels,"detail":req.detail,"particles":inspection.stats.active_surfels,
                    "render_ms":elapsed,"includes_comparison":comparison.is_some(),"image":proof,"comparison":comparison}));
                frames.push(proof);
            }
        }
        images.insert(key, frames);
    }
    Ok(
        json!({"revision":revision,"frames":evidence,"review":Review{reviewer:String::new(),images,calibration_revision}}),
    )
}
