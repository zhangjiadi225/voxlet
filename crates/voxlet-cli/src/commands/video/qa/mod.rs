//! Native media reconstruction QA.
mod metrics;

use super::{render::burst, MediaResult, Session};
use image::{imageops, GrayImage, Luma, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::path::Path;
use voxlet_compiler::media::storage::*;
use voxlet_format::media::{LayerKind, ReconstructionMode};
use voxlet_gpu::media::{MediaBackdrop, MediaRenderer};
use voxlet_sim::media::{MediaFramePlan, MediaPacket};

/// Standalone assets no longer own the original footage. Decode their straight
/// planes independently, including signed-clip placement from the simulation.
fn reference(session: &Session, plan: &MediaFramePlan) -> MediaResult<RgbaImage> {
    if session.video {
        let frame = load_rgba8(&session.source(plan.frame_id)?)?;
        if frame.dimensions() != plan.canvas.into() {
            return Err("reference canvas mismatch".into());
        }
        return Ok(frame);
    }
    let [w, h] = plan.canvas;
    let mut frame = RgbaImage::new(w, h);
    if let Some(layer) = plan.layers.first() {
        let sample = &layer.sample;
        let r = sample.rect;
        let color = sample.color.as_ref().ok_or("missing asset color")?;
        let mut rgb = load_rgba8(&local_path(&session.root, &color.rel_path)?)?;
        if let Some(mask) = &sample.alpha {
            let alpha = load_alpha8(&local_path(&session.root, &mask.rel_path)?)?;
            if alpha.dimensions() != rgb.dimensions() {
                return Err("alpha plane size mismatch".into());
            }
            for (pixel, a) in rgb.pixels_mut().zip(alpha.pixels()) {
                pixel[3] = a[0];
                if a[0] == 0 {
                    *pixel = Rgba([0; 4]);
                }
            }
        }
        imageops::replace(&mut frame, &rgb, r.x.into(), r.y.into());
    }
    Ok(frame)
}

fn select(session: &mut Session, selected: Option<&str>) -> MediaResult<(u32, Option<String>)> {
    let mut fallback = None;
    for i in 0..session.frames.len() as u32 {
        let plan = session.seek(i)?;
        for layer in plan.layers.iter().filter(|l| l.visible && l.opacity > 0.) {
            if selected.map_or(layer.kind == LayerKind::Subject, |id| id == layer.layer_id) {
                return Ok((i, Some(layer.layer_id.clone())));
            }
            fallback.get_or_insert((i, layer.layer_id.clone()));
        }
    }
    if selected.is_some() {
        return Err("selected QA layer has no visible sample".into());
    }
    Ok(fallback.map_or((0, None), |(i, id)| (i, Some(id))))
}

fn save_comparison(out: &Path, source: &RgbaImage, image: &RgbaImage) -> MediaResult<()> {
    let (w, h) = image.dimensions();
    let mut pair = RgbaImage::new(w * 2, h);
    imageops::replace(&mut pair, source, 0, 0);
    imageops::replace(&mut pair, image, w.into(), 0);
    save_rgba8(&out.join("source-vs-reconstruction.png"), &pair)?;
    save_rgba8(&out.join("layers-only-composite.png"), image)?;
    let heat = RgbaImage::from_fn(w, h, |x, y| {
        let a = source.get_pixel(x, y);
        let b = image.get_pixel(x, y);
        let err = (0..4)
            .map(|k| a[k].abs_diff(b[k]))
            .max()
            .unwrap()
            .saturating_mul(4);
        Rgba([err, err.saturating_sub(128).saturating_mul(2), 0, 255])
    });
    save_rgba8(&out.join("reconstruction-error.png"), &heat)?;
    Ok(())
}

fn plates(
    session: &Session,
    gpu: &mut MediaRenderer,
    plan: &MediaFramePlan,
    id: Option<&str>,
    out: &Path,
) -> MediaResult<()> {
    let mut isolated = plan.clone();
    isolated.layers.retain(|l| Some(l.layer_id.as_str()) == id);
    let (img, _) = session.draw(gpu, &isolated, MediaBackdrop::Transparent)?;
    let alpha = GrayImage::from_fn(img.width(), img.height(), |x, y| {
        Luma([img.get_pixel(x, y)[3]])
    });
    save_alpha8(&out.join("character-alpha.png"), &alpha)?;
    for (name, color) in [
        ("black", [0, 0, 0, 255]),
        ("white", [255; 4]),
        ("replaced", [0, 235, 193, 255]),
    ] {
        let (img, _) = session.draw(gpu, &isolated, MediaBackdrop::Solid(color))?;
        save_rgba8(&out.join(format!("character-{name}-bg.png")), &img)?;
    }
    let mut clean = plan.clone();
    clean.layers.retain(|l| l.kind != LayerKind::Subject);
    let (plate, _) = session.draw(gpu, &clean, MediaBackdrop::Transparent)?;
    save_rgba8(&out.join("clean-plate.png"), &plate)?;
    Ok(())
}

fn transition(
    session: &mut Session,
    gpu: &mut MediaRenderer,
    plan: &MediaFramePlan,
    id: Option<&str>,
    out: &Path,
) -> MediaResult<(u8, usize)> {
    let [w, h] = plan.canvas;
    let mut strip = RgbaImage::new(w * 4, h);
    let mut peak = 0;
    let mut initial = None;
    let mut max_err = 0;
    for (i, amount) in [0., 0.35, 0.75, 0.].into_iter().enumerate() {
        let mut candidate = plan.clone();
        if let Some(id) = id {
            let mut field = burst(id, plan.canvas, plan.pts);
            if let Some(layer) = plan.layers.iter().find(|l| l.layer_id == id) {
                let r = layer.sample.rect;
                let [a, b, c, d, tx, ty] = layer.transform_2d;
                let x = r.x as f32 + r.width as f32 / 2.;
                let y = r.y as f32 + r.height as f32 / 2.;
                field.origin_px = [a * x + c * y + tx, b * x + d * y + ty];
            }
            field.amount = amount;
            session
                .sim
                .apply_packet(MediaPacket::SetParticleField { field })?;
            candidate.fields = session
                .sim
                .evaluate()
                .fields
                .into_iter()
                .filter(|f| f.state.layer_id == id)
                .collect();
        }
        let (image, bytes) = session.draw(gpu, &candidate, MediaBackdrop::Transparent)?;
        peak = peak.max(bytes);
        imageops::replace(&mut strip, &image, i as i64 * i64::from(w), 0);
        if i == 0 {
            initial = Some(image);
        } else if i == 3 {
            max_err = initial
                .as_ref()
                .unwrap()
                .iter()
                .zip(image.iter())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
        }
    }
    save_rgba8(&out.join("particle-transition.png"), &strip)?;
    Ok((max_err, peak))
}

pub fn run(path: &Path, out: &Path, selected: Option<&str>) -> MediaResult<Value> {
    run_with_mode(path, out, selected, ReconstructionMode::LayersLinear)
}

pub fn run_with_mode(
    path: &Path,
    out: &Path,
    selected: Option<&str>,
    mode: ReconstructionMode,
) -> MediaResult<Value> {
    let mut session = Session::open(path)?;
    session
        .sim
        .apply_packet(MediaPacket::RestoreReconstruction { mode })?;
    let (hero, layer) = select(&mut session, selected)?;
    let mut gpu = session.renderer()?;
    let count = session.frames.len();
    let n = count.min(8);
    let mut ids: Vec<_> = (0..n)
        .map(|i| (i * (count - 1) / (n - 1).max(1)) as u32)
        .collect();
    if let Err(index) = ids.binary_search(&hero) {
        ids.insert(index, hero);
    }
    let mut metrics = metrics::Metrics::default();
    let mut sheet = None;
    let mut particles_per_frame = 0usize;
    let mut pool_peak = 0usize;
    for (i, &id) in ids.iter().enumerate() {
        let mut plan = session.seek(id)?;
        plan.fields.clear();
        let (image, stats) = session.draw_with_stats(&mut gpu, &plan, MediaBackdrop::Transparent)?;
        particles_per_frame = particles_per_frame.max(stats.particles_drawn);
        pool_peak = pool_peak.max(stats.pool_peak_bytes);
        let source = reference(&session, &plan)?;
        metrics.compare(&source, &image);
        if id == hero {
            save_comparison(out, &source, &image)?;
            if mode != ReconstructionMode::DenseParticleField {
                plates(&session, &mut gpu, &plan, layer.as_deref(), out)?;
            }
        }
        let scale = (320.0 / image.width() as f64)
            .min(180.0 / image.height() as f64)
            .min(1.0);
        let scaled = |v: u32| (v as f64 * scale).round().max(1.0) as u32;
        let thumb = imageops::thumbnail(&image, scaled(image.width()), scaled(image.height()));
        let (tw, th) = thumb.dimensions();
        let columns = (ids.len() as u32).min(4);
        let sheet = sheet.get_or_insert_with(|| {
            RgbaImage::new(tw * columns, th * (ids.len() as u32).div_ceil(columns))
        });
        imageops::replace(
            sheet,
            &thumb,
            ((i as u32 % columns) * tw).into(),
            ((i as u32 / columns) * th).into(),
        );
    }
    save_rgba8(&out.join("temporal-contact-sheet.png"), &sheet.unwrap())?;
    let mut plan = session.seek(hero)?;
    plan.fields.clear();
    let (max_err, peak) = if mode == ReconstructionMode::DenseParticleField {
        (0, pool_peak)
    } else {
        transition(&mut session, &mut gpu, &plan, layer.as_deref(), out)?
    };
    let mut report = metrics.summary();
    report["reconstruction_mode"] = json!(mode);
    report["particles_per_frame"] = json!(particles_per_frame);
    report["particle_return_max_err"] = json!(max_err);
    report["pool_peak_bytes"] = json!(peak.max(pool_peak));
    report["frames_evaluated"] = json!(ids.len());
    report["frame_ids"] = json!(ids);
    report["reference"] = json!(if session.video {
        "source_frames"
    } else {
        "asset_planes"
    });
    report["particle_tested"] = json!(layer.is_some() || mode == ReconstructionMode::DenseParticleField);
    report["particle_layer"] = json!(layer);
    report["frame_id"] = json!(hero);
    write_json(&out.join("metrics.json"), &report)?;
    if max_err != 0 {
        return Err(format!("particle return error {max_err}").into());
    }
    Ok(report)
}
