use super::{args::range, export, MediaResult, Options, Session};
use std::{fs, path::Path, time::Instant};
use voxlet_compiler::media::storage::save_rgba8;
use voxlet_format::media::{FieldEffect, ParticleFieldState, ReconstructionMode};
use voxlet_gpu::media::MediaBackdrop;
use voxlet_sim::media::MediaPacket;

pub(super) fn burst(layer_id: &str, [w, h]: [u32; 2], start_pts: i64) -> ParticleFieldState {
    ParticleFieldState {
        layer_id: layer_id.into(),
        amount: 1.,
        origin_px: [w as f32 / 2., h as f32 / 2.],
        displacement_px: w.min(h) as f32 * 0.35,
        radius_px: 2.5,
        start_pts,
        seed: 42,
        effect: FieldEffect::Burst,
    }
}

fn particle_envelope(id: u32, range: &std::ops::Range<u32>, ramp: u32) -> f32 {
    if !range.contains(&id) {
        return 0.0;
    }
    if ramp == 0 {
        return 1.0;
    }
    let into = id - range.start + 1;
    let remaining = range.end - id;
    let edge = into.min(remaining) as f32 / ramp as f32;
    let t = edge.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn run(path: &Path, mut opts: Options<'_>) -> MediaResult<()> {
    let out = opts.path("--out")?;
    let mut session = Session::open(path)?;
    let count = session.frames.len() as u32;
    let start = opts.number("--start")?.unwrap_or(0);
    let end = opts.number("--end")?.unwrap_or(count);
    if start >= end || end > count {
        return Err("render range outside timeline".into());
    }
    let canvas = session.sim.evaluate().canvas;
    for layer_id in opts.many("--hide-layer") {
        session.sim.apply_packet(MediaPacket::SetLayerVisible {
            layer_id,
            visible: false,
        })?;
    }
    for movement in opts.many("--move-layer") {
        let parts: Vec<_> = movement.split(':').collect();
        let [id, x, y] = parts.as_slice() else {
            return Err("expected --move-layer id:dx:dy".into());
        };
        // A sparse track can be occluded at the start of the selection. Read
        // its first available transform to preserve authored scale and opacity.
        let mut transform_2d = [1., 0., 0., 1., 0., 0.];
        let mut opacity = 1.;
        for frame in start..end {
            if let Some(layer) = session
                .seek(frame)?
                .layers
                .iter()
                .find(|l| l.layer_id == *id)
            {
                transform_2d = layer.transform_2d;
                opacity = layer.opacity;
                break;
            }
        }
        transform_2d[4] += x.parse::<f32>()?;
        transform_2d[5] += y.parse::<f32>()?;
        session.sim.apply_packet(MediaPacket::SetLayerTransform {
            layer_id: (*id).into(),
            transform_2d,
            opacity,
        })?;
    }
    let mut particle_range = 0..count;
    let mut particle_base_amount = 1.0f32;
    let mut particle_ramp = 0u32;
    let particle_layer = opts.one("--particle-layer")?;
    if let Some(id) = particle_layer {
        if let Some(r) = opts.one("--particle-range")? {
            particle_range = range(r)?;
        }
        if particle_range.end > count {
            return Err("particle range outside timeline".into());
        }
        particle_ramp = opts.number("--particle-ramp")?.unwrap_or(0);
        let mut field = burst(
            id,
            canvas,
            session.frames[particle_range.start as usize].pts,
        );
        particle_base_amount = opts.number("--particle-amount")?.unwrap_or(1.);
        field.amount = particle_base_amount;
        if let Some(effect) = opts.one("--particle-effect")? {
            field.effect = serde_json::from_value(effect.into())?;
        }
        session
            .sim
            .apply_packet(MediaPacket::SetParticleField { field })?;
    }
    if opts.one("--dense-particles")?.is_some() {
        session
            .sim
            .apply_packet(MediaPacket::RestoreReconstruction {
                mode: ReconstructionMode::DenseParticleField,
            })?;
    } else if opts.one("--source-ref")?.is_some() {
        session
            .sim
            .apply_packet(MediaPacket::RestoreReconstruction {
                mode: ReconstructionMode::SourceReference,
            })?;
    }
    opts.finish()?;
    let wall_start = Instant::now();
    let mut gpu = session.renderer()?;
    let mp4 = out
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
    // yuv420p has no alpha channel. Composite coverage before conversion so
    // a translucent texel does not become opaque when the encoder drops alpha.
    let backdrop = if mp4 {
        MediaBackdrop::Solid([0, 0, 0, 255])
    } else {
        MediaBackdrop::Transparent
    };
    let mut encoder = if mp4 {
        Some(export::Encoder::start(
            &session,
            &session.frames[start as usize..end as usize],
            canvas,
            out,
        )?)
    } else {
        fs::create_dir_all(out)?;
        None
    };
    let mut total_particles: u64 = 0;
    let mut total_gpu_ms: f64 = 0.0;
    let mut peak_pool_bytes: usize = 0;
    for id in start..end {
        let mut plan = session.seek(id)?;
        if let Some(layer_id) = particle_layer {
            let env = particle_envelope(id, &particle_range, particle_ramp);
            if env <= 0.0 {
                plan.fields.retain(|f| f.state.layer_id != layer_id);
            } else if particle_ramp > 0 {
                for field in &mut plan.fields {
                    if field.state.layer_id == layer_id {
                        let amount = (particle_base_amount * env).clamp(0.0, 1.0);
                        field.state.amount = amount;
                        field.mix_factor = amount * amount * (3.0 - 2.0 * amount);
                    }
                }
            }
        }
        let (image, stats) = session.draw_with_stats(&mut gpu, &plan, backdrop)?;
        total_particles += stats.particles_drawn as u64;
        total_gpu_ms += stats.render_ms;
        peak_pool_bytes = peak_pool_bytes.max(stats.pool_peak_bytes);
        match &mut encoder {
            Some(enc) => enc.write(&image)?,
            None => save_rgba8(&out.join(format!("f_{id:05}.png")), &image)?,
        }
    }
    if let Some(enc) = encoder {
        enc.finish()?;
    }
    let wall_s = wall_start.elapsed().as_secs_f64();
    let rendered = (end - start) as f64;
    println!(
        "{} frames at {}x{} -> {} (wall={:.2}s, gpu={:.2}s, {:.2} ms/frame, particles={}, peak_pool={:.1} MiB)",
        end - start,
        canvas[0],
        canvas[1],
        out.display(),
        wall_s,
        total_gpu_ms / 1000.0,
        total_gpu_ms / rendered.max(1.0),
        total_particles,
        peak_pool_bytes as f64 / (1024.0 * 1024.0),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::particle_envelope;

    #[test]
    fn particle_envelope_ramps_smoothly_and_zeroes_outside_range() {
        let r = 10..30;
        assert_eq!(particle_envelope(9, &r, 5), 0.0);
        assert_eq!(particle_envelope(30, &r, 5), 0.0);
        assert_eq!(particle_envelope(15, &r, 0), 1.0);
        let start = particle_envelope(10, &r, 5);
        let mid = particle_envelope(20, &r, 5);
        let end = particle_envelope(29, &r, 5);
        assert!(start > 0.0 && start < 0.25);
        assert_eq!(mid, 1.0);
        assert!((start - end).abs() < 1e-6);
    }
}
