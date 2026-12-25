use super::{args::range, export, MediaResult, Options, Session};
use image::RgbaImage;
use std::{
    fs,
    path::Path,
    sync::mpsc::{sync_channel, Receiver, SyncSender},
    thread,
    time::Instant,
};
use voxlet_compiler::media::storage::save_rgba8;
use voxlet_format::media::{FieldEffect, ParticleFieldState, ReconstructionMode};
use voxlet_gpu::media::{
    decode_plan_planes, MediaBackdrop, MediaRenderStats, MediaRenderer, PredecodedFrame,
    MAX_FRAMES_IN_FLIGHT,
};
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
    let dense = opts.one("--dense-particles")?.is_some();
    if !dense && opts.one("--source-ref")?.is_some() {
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
    let encoder = if mp4 {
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
    // Seek and decode lazily on the same worker. The simulator is never shared,
    // and long clips do not require a second timeline of materialized plans.
    let decode = (start..end).map(move |id| -> MediaResult<PredecodedFrame> {
        let mut plan = session.seek(id)?;
        if dense {
            // RestoreReconstruction would discard the selected transform/field edits.
            plan.reconstruction_mode = ReconstructionMode::DenseParticleField;
        }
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
        let source = session.source_for_plan(&plan)?;
        Ok(decode_plan_planes(&session.root, &plan, source.as_deref())?)
    });
    let count = decode.len();
    let totals = run_pipeline(
        decode,
        |rx, tx| render_frames(&mut gpu, backdrop, rx, tx),
        encoder,
        out,
    )?;
    let wall_s = wall_start.elapsed().as_secs_f64();
    println!(
        "{count} frames at {}x{} -> {} (wall={wall_s:.3}s, fps={:.2}, \
         decode={:.2}ms, upload={:.2}ms, gpu_submit={:.2}ms, readback={:.2}ms, encode={:.2}ms, \
         aligned_dense={}, gaussian_splat={}, source_ref={}, composite={}, particles={}, peak_pool={:.1} MiB)",
        canvas[0], canvas[1], out.display(), count as f64 / wall_s,
        totals.decode_ms, totals.upload_ms, totals.gpu_submit_ms, totals.readback_ms, totals.encode_ms,
        totals.aligned_dense, totals.gaussian_splat, totals.source_ref, totals.composite, totals.particles,
        totals.peak_pool as f64 / (1024.0 * 1024.0),
    );
    Ok(())
}

type RenderedFrame = (u32, Vec<u8>, MediaRenderStats);

fn run_pipeline(
    decode: impl ExactSizeIterator<Item = MediaResult<PredecodedFrame>> + Send,
    render: impl FnOnce(Receiver<PredecodedFrame>, SyncSender<RenderedFrame>) -> MediaResult<()>,
    encoder: Option<export::Encoder>,
    out: &Path,
) -> MediaResult<Totals> {
    let count = decode.len();
    thread::scope(|scope| {
        let (decoded_tx, decoded_rx) = sync_channel(MAX_FRAMES_IN_FLIGHT);
        let (rendered_tx, rendered_rx) = sync_channel(MAX_FRAMES_IN_FLIGHT);
        let decoder = scope.spawn(move || -> Result<(), String> {
            for frame in decode {
                let frame = frame.map_err(|err| err.to_string())?;
                if decoded_tx.send(frame).is_err() {
                    break;
                }
            }
            Ok(())
        });
        let writer = scope.spawn(move || {
            encode_frames(rendered_rx, encoder, out, count).map_err(|err| err.to_string())
        });
        // Both endpoints are dropped on every return path before joining. A failed
        // writer unblocks the GPU, which in turn unblocks a full decode channel.
        let render = render(decoded_rx, rendered_tx);
        let encoded = writer.join().map_err(|_| "video encoder panicked")?;
        let decoded = decoder.join().map_err(|_| "video decoder panicked")?;
        let totals = encoded?;
        render?;
        decoded?;
        totals.ok_or_else(|| "incomplete video frame range".into())
    })
}

fn render_frames(
    gpu: &mut MediaRenderer,
    backdrop: MediaBackdrop,
    decoded: Receiver<PredecodedFrame>,
    rendered: SyncSender<RenderedFrame>,
) -> MediaResult<()> {
    let drain_one = |gpu: &mut MediaRenderer| -> MediaResult<()> {
        rendered
            .send(gpu.recv_completed_frame()?)
            .map_err(|_| "video encoder stopped".into())
    };
    for frame in decoded {
        gpu.enqueue_plan(frame, backdrop)?;
        if gpu.in_flight_frames() == MAX_FRAMES_IN_FLIGHT {
            drain_one(gpu)?;
        }
    }
    while gpu.in_flight_frames() != 0 {
        drain_one(gpu)?;
    }
    Ok(())
}

#[derive(Default)]
struct Totals {
    decode_ms: f64,
    upload_ms: f64,
    gpu_submit_ms: f64,
    readback_ms: f64,
    encode_ms: f64,
    aligned_dense: usize,
    gaussian_splat: usize,
    source_ref: usize,
    composite: usize,
    particles: u64,
    peak_pool: usize,
}

fn encode_frames(
    rendered: Receiver<RenderedFrame>,
    mut encoder: Option<export::Encoder>,
    out: &Path,
    count: usize,
) -> MediaResult<Option<Totals>> {
    let mut totals = Totals::default();
    for _ in 0..count {
        let Ok((id, rgba, stats)) = rendered.recv() else {
            // An upstream stage failed. Drop the encoder without publishing a partial movie.
            return Ok(None);
        };
        let start = Instant::now();
        if let Some(enc) = &mut encoder {
            enc.write(&rgba)
                .map_err(|err| format!("FFmpeg frame {id}: {err}"))?;
        } else {
            let image = RgbaImage::from_raw(stats.width, stats.height, rgba)
                .ok_or("invalid frame dimensions")?;
            let path = out.join(format!("f_{id:05}.png"));
            save_rgba8(&path, &image).map_err(|err| format!("{}: {err}", path.display()))?;
        }
        totals.encode_ms += start.elapsed().as_secs_f64() * 1000.;
        totals.decode_ms += stats.decode_ms;
        totals.upload_ms += stats.upload_ms;
        totals.gpu_submit_ms += stats.gpu_submit_ms;
        totals.readback_ms += stats.readback_ms;
        totals.aligned_dense += stats.aligned_dense_layers;
        totals.gaussian_splat += stats.gaussian_splat_layers;
        totals.source_ref += stats.source_ref_layers;
        totals.composite += stats.composite_layers;
        totals.particles += stats.particles_drawn as u64;
        totals.peak_pool = totals.peak_pool.max(stats.pool_peak_bytes);
    }
    if let Some(enc) = encoder {
        let start = Instant::now();
        enc.finish()?;
        totals.encode_ms += start.elapsed().as_secs_f64() * 1000.;
    }
    Ok(Some(totals))
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_compiler::{
        media::storage::ScratchDir,
        pipelines::video::{ingest_frames_as_video_project, IngestOptions},
    };
    use voxlet_format::media::MediaTimeBase;

    #[test]
    fn bounded_workers_propagate_errors_without_an_adapter() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let project = dir.path().join("worker.vxvideo");
        let pixels = RgbaImage::from_pixel(16, 10, image::Rgba([53, 12, 167, 255]));
        let frames = vec![pixels.clone(); 16];
        ingest_frames_as_video_project(
            &frames,
            &project,
            MediaTimeBase { num: 1, den: 60 },
            &IngestOptions::default(),
        )
        .unwrap();
        let session = Session::open(&project).unwrap();
        // Keep the real scoped workers and channels, substituting known bytes
        // for the GPU so backpressure and shutdown are exercised even in CI.
        let decode = |fail_at| {
            let mut session = Session::open(&project).unwrap();
            (0..16).map(move |i| -> MediaResult<_> {
                if i == fail_at {
                    return Err("decode failed".into());
                }
                let plan = session.seek(i)?;
                let source = session.source_for_plan(&plan)?;
                Ok(decode_plan_planes(&session.root, &plan, source.as_deref())?)
            })
        };
        let render =
            |rx: Receiver<PredecodedFrame>, tx: SyncSender<RenderedFrame>| -> MediaResult<()> {
                for (id, frame) in rx.into_iter().enumerate() {
                    let stats = MediaRenderStats {
                        width: 16,
                        height: 10,
                        decode_ms: frame.decode_ms,
                        aligned_dense_layers: 1,
                        particles_drawn: 160,
                        ..Default::default()
                    };
                    tx.send((id as u32, pixels.as_raw().clone(), stats))
                        .map_err(|_| "writer closed")?;
                }
                Ok(())
            };
        let out = dir.path().join("frames");
        let failure = |result: MediaResult<Totals>| result.err().unwrap().to_string();
        let gpu_error = run_pipeline(decode(16), |_, _| Err("GPU failed".into()), None, &out);
        assert_eq!(failure(gpu_error), "GPU failed");
        let blocked = dir.path().join("blocked");
        fs::create_dir_all(blocked.join("f_00000.png")).unwrap();
        let error = failure(run_pipeline(decode(16), render, None, &blocked));
        assert!(error.contains("f_00000.png"), "{error}");
        let totals = run_pipeline(decode(16), render, None, &out).unwrap();
        assert_eq!((totals.aligned_dense, totals.particles), (16, 2560));
        assert_eq!(
            image::open(out.join("f_00015.png")).unwrap().into_rgba8(),
            pixels
        );

        let movie = dir.path().join("movie.mp4");
        let error = failure(run_pipeline(decode(5), render, None, &out));
        assert_eq!(error, "decode failed");
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok()
        {
            let start = || {
                Some(export::Encoder::start(&session, &session.frames, [16, 10], &movie).unwrap())
            };
            run_pipeline(decode(16), render, start(), &movie).unwrap();
            let original = fs::read(&movie).unwrap();
            assert!(!original.is_empty());
            let error = failure(run_pipeline(decode(5), render, start(), &movie));
            assert_eq!(error, "decode failed");
            assert_eq!(fs::read(movie).unwrap(), original);
        }
    }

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
