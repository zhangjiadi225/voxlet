//! Measure the decoded snapshot against project-owned, content-checked references.
//! Request annotations specify what to test. Observations always come from replay.
use super::{capture, force_detail, save, Detail, Replay, SourceMap, VoxletGpuRenderer};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use voxlet_authoring::{
    calibration::{AnchorRole, CalibrationRole, CalibrationView},
    playback::Marker,
    query::CalibrationFrame,
    repository::{load_product, Index, Review},
    scene::measure::{DeviationReport, ObservedViewMeasurement, OcclusionCheck},
};
use voxlet_compiler::{entity::Product, media::storage};
use voxlet_format::fnv1a_64;
use voxlet_sim::{packet::HostPacket, CameraState};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    op: String,
    rep: String,
    action: String,
    time_ms: Option<u32>,
    point_budget: Option<u32>,
    #[serde(default)]
    fitting_mode: bool,
    #[serde(default)]
    bindings: BTreeMap<String, Marker>,
    #[serde(default)]
    labels: BTreeMap<String, Labels>,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Labels {
    occlusions: Vec<Overlap>,
    fine_lines: Vec<Line>,
    conflicts: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Overlap {
    at: [u32; 2],
    pair: [String; 2],
    expected_front: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    part: String,
    pixels: Vec<[u32; 2]>,
}

fn pixels_changed<'a>(a: &'a [u8], b: &'a [u8]) -> impl Iterator<Item = bool> + 'a {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .map(|(aa, bb)| aa.iter().zip(bb).any(|(x, y)| x.abs_diff(*y) > 1))
}

fn reference(
    root: &Path,
    view: &CalibrationView,
    mask: &[bool],
) -> Result<(f32, &'static str), &'static str> {
    let r = view.reference.as_ref().ok_or("missing_reference_image")?;
    let path = storage::local_path(
        root,
        r.path_hint.as_deref().ok_or("missing_reference_path")?,
    )
    .map_err(|_| "invalid_reference_path")?;
    let bytes = std::fs::read(path).map_err(|_| "reference_unavailable")?;
    if format!("{:016x}", fnv1a_64(&bytes)) != r.content_id {
        return Err("reference_content_changed");
    }
    let t = view
        .locked_transform
        .as_ref()
        .filter(|_| view.locked)
        .ok_or("missing_frozen_registration")?;
    let image = image::load_from_memory(&bytes)
        .map_err(|_| "invalid_reference_image")?
        .into_rgba8();
    if image.dimensions() != r.natural_size.into() {
        return Err("reference_size_changed");
    }
    let [x, y, w, h] = r.crop_rect;
    // Use actual transparency or a light matte established from all four crop corners.
    // Never inspect neighboring crops, which may belong to the holdout set.
    let corners = [
        [x, y],
        [x + w - 1, y],
        [x, y + h - 1],
        [x + w - 1, y + h - 1],
    ]
    .map(|[u, v]| image.get_pixel(u, v).0);
    let alpha = corners.iter().all(|rgba| rgba[3] < 128);
    if !alpha && !corners.iter().all(|p| p[..3].iter().all(|c| *c >= 180)) {
        return Err("unknown_matte");
    }
    let (s, c) = t.rotation_rad.sin_cos();
    let mut union = 0;
    let mut intersection = 0;
    let mut reference_area = 0;
    let width = view.camera.size[0] as usize;
    for (index, &drawn) in mask.iter().enumerate() {
        let u = (index % width) as f32 + 0.5 - t.tx;
        let v = (index / width) as f32 + 0.5 - t.ty;
        let ix = ((u * c + v * s) / t.scale).floor();
        let iy = ((v * c - u * s) / t.scale).floor();
        if ix < x as f32 || ix >= (x + w) as f32 || iy < y as f32 || iy >= (y + h) as f32 {
            continue;
        }
        let px = image.get_pixel(ix as u32, iy as u32).0;
        let ink = if alpha {
            px[3] >= 128
        } else {
            px[..3].iter().any(|c| *c < 180)
        };
        reference_area += usize::from(ink);
        union += usize::from(ink || drawn);
        intersection += usize::from(ink && drawn);
    }
    if reference_area == 0 {
        return Err("empty_reference_mask");
    }
    Ok((
        intersection as f32 / union as f32,
        if alpha {
            "alpha_128"
        } else {
            "light_matte_min_rgb_180"
        },
    ))
}

fn marker(product: &Product, id: &str) -> Option<Marker> {
    let SourceMap::Surface { parts } = &product.locations else {
        return None;
    };
    let mut matches = parts.iter().filter(|(_, p)| p.anchors.contains_key(id));
    let (part, _) = matches.next()?;
    matches.next().is_none().then(|| Marker {
        part: part.clone(),
        anchor: Some(id.into()),
        particle: None,
    })
}

fn annotate(
    probe: &CalibrationFrame<'_>,
    labels: &Labels,
    mask: &[bool],
    size: [u32; 2],
    obs: &mut ObservedViewMeasurement,
) -> Result<(), String> {
    let visible = |[x, y]: [u32; 2]| x < size[0] && y < size[1] && mask[(y * size[0] + x) as usize];
    for overlap in &labels.occlusions {
        let at = overlap.at;
        if overlap.pair[0] == overlap.pair[1] || !overlap.pair.contains(&overlap.expected_front) {
            return Err(
                "occlusion test requires two distinct parts and an expected front member".into(),
            );
        }
        let actual_front = if visible(at)
            && overlap
                .pair
                .iter()
                .all(|part| probe.at(at, Some(part)).is_ok_and(|v| v["hit_pixels"] == 1))
        {
            probe.at(at, None)?["groups"][0]["part"]
                .as_str()
                .filter(|id| overlap.pair.iter().any(|p| p == id))
                .map(String::from)
        } else {
            None
        };
        obs.occlusion_checks.push(OcclusionCheck {
            pair: overlap.pair.clone(),
            expected_front: overlap.expected_front.clone(),
            ok: actual_front.as_ref().map(|p| p == &overlap.expected_front),
            actual_front,
        });
    }
    let mut known = !labels.fine_lines.is_empty();
    for line in &labels.fine_lines {
        if line.pixels.len() < 3
            || line
                .pixels
                .windows(2)
                .any(|p| p[0][0].abs_diff(p[1][0]).max(p[0][1].abs_diff(p[1][1])) != 1)
        {
            return Err("fine line requires a contiguous path of at least three pixels".into());
        }
        let mut last = false;
        for (i, &at) in line.pixels.iter().enumerate() {
            let sample = probe.at(at, None)?;
            let part = sample["groups"][0]["part"].as_str();
            let hit = visible(at) && part == Some(&line.part);
            if sample["ambiguous_pixels"] != 0 || ((i == 0 || i + 1 == line.pixels.len()) && !hit) {
                known = false;
            }
            if last && !hit {
                obs.fine_line_breaks += 1;
            }
            last = hit;
        }
    }
    if !known {
        obs.notes.push("unknown_fine_lines".into());
    }
    Ok(())
}

pub(in crate::commands::entity) fn calibration_deviation(
    root: &Path,
    request: Value,
    draft: Option<&str>,
) -> Result<Value, String> {
    let req: Request = serde_json::from_value(request).map_err(|e| e.to_string())?;
    if req.op != "calibration_deviation" {
        return Err("invalid calibration query".into());
    }
    let index = Index::open(root)?;
    let snapshot = match draft {
        Some(id) => index.draft(root, id)?,
        None => index.current(root)?,
    };
    snapshot.verify(root)?;
    let revision = &snapshot.report.revision;
    let calibration = snapshot
        .calibration_revision
        .as_deref()
        .ok_or("missing snapshot calibration")?;
    let mut project = index.calibration(root, calibration)?;
    project.validate()?;
    if project.entity_id != snapshot.build.entity_id {
        return Err("calibration entity mismatch".into());
    }
    project.views.retain(|_, v| {
        (!req.fitting_mode || v.role == CalibrationRole::Fit)
            && req.time_ms.is_none_or(|t| v.time_ms == t)
    });
    let first = project
        .views
        .values()
        .next()
        .ok_or("no matching calibration views")?;
    let budget = req.point_budget.unwrap_or(first.render.particle_budget);
    let rep = snapshot
        .build
        .representations
        .get(&req.rep)
        .ok_or("missing representation")?;
    let artifact = &rep.asset.as_ref().ok_or("missing artifact")?.artifact;
    let source = load_product(root, rep)?;
    let actor = &source
        .bundle
        .actors
        .first()
        .ok_or("missing preview actor")?
        .id;
    let mut renderer = VoxletGpuRenderer::new_headless(1).map_err(|e| e.to_string())?;
    let mut observations = BTreeMap::new();
    let mut proofs = Vec::new();
    let mut details = BTreeMap::new();
    for (id, view) in &project.views {
        let c = &view.camera;
        let r = &view.render;
        if budget == 0
            || budget != r.particle_budget
            || c.size.iter().any(|d| !(16..=4096).contains(d))
            || !matches!(r.shading.as_str(), "raw" | "anime")
            || !(0.25..=2.).contains(&r.lod_bias)
            || !matches!(r.lighting.as_str(), "studio" | "studio_neutral_day")
        {
            return Err(format!(
                "{id}: incompatible frozen camera, lighting, shading or point budget"
            ));
        }
        let detail = match r.detail.as_str() {
            "full" => Detail::Full,
            "coarse" => Detail::Coarse,
            _ => return Err("unsupported calibration detail".into()),
        };
        let mut product = source.clone();
        let world = &mut product.bundle;
        force_detail(world, Some(detail))?;
        if r.shading == "anime" {
            for surface in &mut world.surfels {
                surface.unlit_shading = true;
            }
        }
        renderer.set_raw_surfel_color(r.shading == "raw");
        renderer.set_max_surfel_points_per_frame(budget);
        renderer
            .try_upload_bundle(world)
            .map_err(|e| format!("calibration view upload failed: {e}"))?;
        let mut replay = Replay::new(world);
        replay.sim.tour_playing = false;
        replay.sim.parallax_strength = 0.;
        replay.sim.secondary_motion_enabled = false;
        replay.sim.camera = CameraState {
            target: c.target.into(),
            yaw_rad: c.yaw_deg.to_radians(),
            pitch_rad: c.pitch_deg.to_radians(),
            ortho_height_voxels: c.ortho_height,
        };
        replay.sim.try_apply_packet(HostPacket::SetSurfelStyle {
            outline: Some(r.outline),
            lod_bias: r.lod_bias,
            use_compute_skin: false,
        })?;
        replay.play(actor, &req.action)?;
        let base = replay.at(view.time_ms)?;
        let frame = replay.screen_view(&base, base.frame.camera);
        let pose = frame.actor(actor)?;
        let rendered = renderer
            .inspect_frame(world, &frame.frame, c.size, Some((pose, None)))
            .map_err(|e| e.to_string())?;
        let mut capture = capture(world, &frame.frame, pose, c.size, Some(detail), &rendered)?;
        capture.calibration_revision = Some(calibration.into());
        capture.view_id = Some(id.clone());
        let [w, h] = c.size;
        let (without, _) = rendered
            .reference
            .as_ref()
            .ok_or("missing isolated render")?;
        let mask: Vec<_> = pixels_changed(&rendered.rgba, without).collect();
        let visible = mask.iter().filter(|p| **p).count();
        let mut obs = ObservedViewMeasurement::default();
        let mut previous: Option<Vec<u8>> = None;
        let mut steps = Vec::new();
        for delta in [1.0f32, 2., 1., 0.] {
            let mut camera = base.frame.camera;
            camera.yaw_rad = (c.yaw_deg + delta).to_radians();
            let next = replay.screen_view(&base, camera);
            let (image, _) = renderer
                .render_rgba8_frame(world, &next.frame, w, h)
                .map_err(|e| e.to_string())?;
            steps.push(
                pixels_changed(previous.as_ref().unwrap_or(&rendered.rgba), &image)
                    .filter(|v| *v)
                    .count(),
            );
            previous = Some(image);
        }
        if let Some(returned) = previous.filter(|_| visible > 0) {
            let area = pixels_changed(&returned, without)
                .zip(&mask)
                .filter(|(now, old)| *now || **old)
                .count();
            let changed = pixels_changed(&rendered.rgba, &returned)
                .zip(pixels_changed(&returned, without))
                .zip(&mask)
                .filter(|((delta, now), old)| *delta && (*now || **old))
                .count();
            obs.round_trip_flicker = changed as f32 / area as f32;
        } else {
            obs.notes.push("unknown_round_trip".into());
        }
        let proof = save(root, artifact, w, h, &rendered.rgba, Some(capture))?;
        let empty = Labels::default();
        let labels = req.labels.get(id).unwrap_or(&empty);
        let mut regions = BTreeMap::new();
        let mut matte = None;
        if !labels.conflicts.is_empty() {
            obs.notes.extend(
                labels
                    .conflicts
                    .iter()
                    .map(|v| format!("reference_conflict:{v}")),
            );
        } else {
            match reference(root, view, &mask) {
                Ok((iou, kind)) => {
                    obs.contour_iou = Some(iou);
                    matte = Some(kind);
                }
                Err(reason) => obs.notes.push(reason.into()),
            }
        }
        if matte.is_some()
            && rendered.allocations.len() == frame.frame.surfel_instances.len()
            && rendered.allocations.iter().all(|a| a.count == a.desired)
        {
            let probe =
                CalibrationFrame::new(&product, &frame, actor, revision, &req.rep, c.size, detail)?;
            for label in &view.anchors {
                if !label.visible || label.role != AnchorRole::Validation {
                    continue;
                }
                let Some(binding) = req
                    .bindings
                    .get(&label.id)
                    .cloned()
                    .or_else(|| marker(&product, &label.id))
                else {
                    continue;
                };
                let Ok([x, y]) = probe.project(&binding) else {
                    continue;
                };
                if x < 0.
                    || x >= w as f32
                    || y < 0.
                    || y >= h as f32
                    || !mask[(y as u32 * w + x as u32) as usize]
                {
                    continue;
                }
                let address = probe.at([x as u32, y as u32], None)?;
                if address["hit_pixels"] != 1 {
                    continue;
                }
                obs.observed_anchors_px
                    .insert(label.id.clone(), Some([x, y]));
                regions.insert(
                    label.id.clone(),
                    json!({"projected":[x,y],"marker":binding,"probe_region":address}),
                );
            }
            annotate(&probe, labels, &mask, c.size, &mut obs)?;
        } else {
            obs.notes.push("unknown_fine_lines".into());
            if matte.is_some() {
                obs.notes.push("point_budget_reduced_visibility".into());
            }
        }
        observations.insert(id.clone(), obs);
        details.insert(id.clone(),json!({"time_ms":view.time_ms,"camera":c,"render":r,"matte":matte,"visible_pixels":visible,
            "image":proof,"regions":regions,"yaw_deltas_deg":[1,2,1,0],"step_changed_pixels":steps}));
        proofs.push(proof);
    }
    let mut report = DeviationReport::compute(
        &project,
        &req.rep,
        &req.action,
        req.time_ms.unwrap_or(first.time_ms),
        req.fitting_mode,
        budget,
        &observations,
    )?;
    report.calibration_revision = calibration.into();
    report.entity_revision = revision.clone();
    let mut result = json!(report);
    result["calibration_base_revision"] = json!(project.entity_revision);
    result["review"] = json!(Review {
        reviewer: String::new(),
        images: BTreeMap::from([(req.rep, proofs)]),
        calibration_revision: Some(calibration.into())
    });
    for (entry, view) in result["views"]
        .as_array_mut()
        .ok_or("missing report views")?
        .iter_mut()
        .zip(report.views)
    {
        if let Some(Value::Object(fields)) = details.remove(&view.view_id) {
            entry
                .as_object_mut()
                .ok_or("invalid view report")?
                .extend(fields);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_compiler::media::storage::ScratchDir;
    #[test]
    fn measurement_rejects_supplied_observations_and_checks_exact_crop_identity() {
        let temp = ScratchDir::new(&std::env::temp_dir()).unwrap();
        assert!(calibration_deviation(
            temp.path(),
            json!({"op":"calibration_deviation","action":"turn","rep":"solid","observations":{}}),
            None
        )
        .unwrap_err()
        .contains("unknown field"));
        let mut image = image::RgbaImage::new(8, 4);
        // Both halves have art. Only the declared left crop may contribute.
        for x in [1, 2, 5, 6] {
            image.put_pixel(x, 1, image::Rgba([0, 0, 0, 255]));
        }
        let path = temp.path().join("ref.png");
        storage::save_rgba8(&path, &image).unwrap();
        let digest = format!("{:016x}", fnv1a_64(&std::fs::read(&path).unwrap()));
        let view=serde_json::from_value(json!({"view_id":"view","role":"holdout","yaw_deg":0,"time_ms":0,
            "camera":{"target":[0,0,0],"yaw_deg":0,"pitch_deg":0,"ortho_height":8,"size":[8,4]},
            "render":{"lighting":"studio","shading":"raw","outline":false,"detail":"full","lod_bias":1,"particle_budget":200},
            "reference":{"content_id":digest,"path_hint":"ref.png","license_scope":"test","natural_size":[8,4],"crop_rect":[0,0,4,4]},
            "locked":true,"locked_transform":{"tx":0,"ty":0,"scale":1,"rotation_rad":0}})).unwrap();
        let mut drawn = [false; 32];
        drawn[9] = true;
        assert_eq!(
            reference(temp.path(), &view, &drawn),
            Ok((0.5, "alpha_128"))
        );
        drawn[10] = true;
        assert_eq!(
            reference(temp.path(), &view, &drawn),
            Ok((1.0, "alpha_128"))
        );
        std::fs::write(&path, b"changed").unwrap();
        assert_eq!(
            reference(temp.path(), &view, &drawn),
            Err("reference_content_changed")
        );
    }
}
