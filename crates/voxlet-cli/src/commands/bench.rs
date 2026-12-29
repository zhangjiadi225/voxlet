use std::time::Instant;

use serde_json::json;
use voxlet_format::{ActorBehavior, SceneActorSpec, SurfaceMode};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;
use voxlet_sim::VoxletSimulation;

use super::load_or_compile_world;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut input: Option<String> = None;
    let mut target_actors: usize = 820;
    let mut frames: usize = 180;
    let mut width: u32 = 1920;
    let mut height: u32 = 1080;
    let mut upscale: u32 = 2;
    let mut surfel_compute: bool = false;
    let mut surfel_lod_bias: f32 = 1.0;
    let mut surfel_outline: Option<bool> = None;
    let mut as_json = false;
    let mut target_fps = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--upscale" => {
                i += 1;
                upscale = args
                    .get(i)
                    .ok_or("missing --upscale")?
                    .parse()
                    .map_err(|_| "invalid --upscale")?;
            }
            "--actors" => {
                i += 1;
                target_actors = args
                    .get(i)
                    .ok_or("missing --actors")?
                    .parse()
                    .map_err(|_| "invalid --actors")?;
            }
            "--frames" => {
                i += 1;
                frames = args
                    .get(i)
                    .ok_or("missing --frames")?
                    .parse()
                    .map_err(|_| "invalid --frames")?;
            }
            "--width" => {
                i += 1;
                width = args
                    .get(i)
                    .ok_or("missing --width")?
                    .parse()
                    .map_err(|_| "invalid --width")?;
            }
            "--height" => {
                i += 1;
                height = args
                    .get(i)
                    .ok_or("missing --height")?
                    .parse()
                    .map_err(|_| "invalid --height")?;
            }
            "--surfel-compute" => {
                surfel_compute = true;
            }
            "--surfel-lod-bias" => {
                i += 1;
                surfel_lod_bias = args
                    .get(i)
                    .ok_or("missing --surfel-lod-bias <f>")?
                    .parse()
                    .map_err(|_| "invalid --surfel-lod-bias")?;
            }
            "--surfel-outline" => {
                surfel_outline = Some(true);
            }
            "--no-surfel-outline" => {
                surfel_outline = Some(false);
            }
            "--target-fps" => {
                i += 1;
                let fps: f64 = args
                    .get(i)
                    .ok_or("missing --target-fps")?
                    .parse()
                    .map_err(|_| "invalid --target-fps")?;
                if !fps.is_finite() || fps <= 0. {
                    return Err("target FPS must be finite and positive".into());
                }
                target_fps = Some(fps);
            }
            "--json" => {
                as_json = true;
            }
            other if !other.starts_with('-') => {
                input = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    if frames == 0 {
        return Err("expected at least one frame".into());
    }
    let src = input.ok_or("missing <bundle.vxc | scene.json> input path")?;
    let mut bundle = load_or_compile_world(&src)?;

    // Generically clone land/elevated spline-patrolling actors from the scene up to `target_actors`
    let templates: Vec<SceneActorSpec> = bundle
        .actors
        .iter()
        .filter(|a| {
            matches!(a.behavior, ActorBehavior::SplinePatrol { .. })
                && a.surface_mode != SurfaceMode::WaterBuoyant
        })
        .cloned()
        .collect();

    if !templates.is_empty() {
        while bundle.actors.len() < target_actors {
            let idx = bundle.actors.len();
            let mut cloned = templates[idx % templates.len()].clone();
            cloned.id = format!("bench_actor_{idx}");
            cloned.outline_group = (200 + (idx % 60000)) as u16;
            if let ActorBehavior::SplinePatrol {
                ref mut speed_vps,
                ref mut initial_progress_u,
                ref mut lateral_offset,
                ref mut stops,
                ..
            } = cloned.behavior
            {
                *speed_vps = 5.0 + (idx % 5) as f32 * 0.6;
                *initial_progress_u = ((idx * 37) % 1000) as f32 / 1000.0;
                *lateral_offset = ((idx % 5) as f32 - 2.0) * 0.9;
                stops.clear();
            }
            bundle.actors.push(cloned);
        }
    }

    let mut renderer = VoxletGpuRenderer::new_headless(upscale).map_err(|e| e.to_string())?;
    renderer
        .try_upload_bundle(&bundle)
        .map_err(|e| format!("GPU upload failed for '{src}': {e}"))?;
    let out_tex = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut sim = VoxletSimulation::new(bundle);
    if surfel_compute || surfel_outline.is_some() || (surfel_lod_bias - 1.0).abs() > 1e-4 {
        sim.apply_packet(HostPacket::SetSurfelStyle {
            outline: surfel_outline,
            lod_bias: surfel_lod_bias,
            use_compute_skin: surfel_compute,
        });
    }
    for _ in 0..8 {
        let snap = sim.step(16.667);
        let _ = renderer.render_to_view(&sim.bundle, &snap, &out_view, width, height);
    }
    renderer
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;

    let mut sim_times_ms = Vec::with_capacity(frames);
    let mut total_frame_times_ms = Vec::with_capacity(frames);
    let mut last_stats = None;

    // Pass 1: Sustained pipelined GPU throughput (one wait at the end).
    let t_pipe = Instant::now();
    for _ in 0..frames {
        let snap = sim.step(16.667);
        last_stats = Some(renderer.render_to_view(&sim.bundle, &snap, &out_view, width, height));
    }
    renderer
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| e.to_string())?;
    let pipelined_avg_ms = (t_pipe.elapsed().as_secs_f64() * 1000.0) / frames.max(1) as f64;
    let pipelined_fps = 1000.0 / pipelined_avg_ms.max(0.001);

    // Pass 2: Per-frame sync latency (includes host-GPU wait round-trip).
    for _ in 0..frames {
        let t0 = Instant::now();
        let snap = sim.step(16.667);
        let sim_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let stats = renderer.render_to_view(&sim.bundle, &snap, &out_view, width, height);
        renderer
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;

        sim_times_ms.push(sim_ms);
        total_frame_times_ms.push(total_ms);
        last_stats = Some(stats);
    }

    sim_times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    total_frame_times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let p50_sim = sim_times_ms[frames / 2];
    let p95_sim = sim_times_ms[(frames * 95) / 100];
    let p50_tot = total_frame_times_ms[frames / 2];
    let p95_tot = total_frame_times_ms[(frames * 95) / 100];
    let st = last_stats.unwrap();
    let (adapter_name, adapter_backend, adapter_device_type) = renderer
        .adapter_info
        .as_ref()
        .map(|info| {
            (
                info.name.clone(),
                format!("{:?}", info.backend),
                format!("{:?}", info.device_type),
            )
        })
        .unwrap_or_else(|| ("unknown".into(), "unknown".into(), "unknown".into()));

    let warning = target_fps.filter(|fps| p95_tot > 1000. / *fps).map(|fps| {
        format!(
            "p95 synchronous frame {p95_tot:.2} ms exceeds {:.2} ms at {fps} FPS",
            1000. / fps
        )
    });
    if let Some(message) = &warning {
        eprintln!("warning: {message}");
    }
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "adapter_name": adapter_name,
                "adapter_backend": adapter_backend,
                "adapter_device_type": adapter_device_type,
                "width": width,
                "height": height,
                "virtual_width": st.virtual_width,
                "virtual_height": st.virtual_height,
                "upscale": upscale,
                "frames": frames,
                "actors": sim.bundle.actors.len(),
                "sim_p50_ms": p50_sim,
                "sim_p95_ms": p95_sim,
                "pipelined_avg_ms": pipelined_avg_ms,
                "pipelined_fps": pipelined_fps,
                "total_p50_ms": p50_tot,
                "total_p95_ms": p95_tot,
                "target_fps":target_fps,"frame_budget_warning":warning,
                "fps_p50": 1000.0 / p50_tot.max(0.01),
                "fps_p95": 1000.0 / p95_tot.max(0.01),
                "visible_chunks": st.visible_chunks,
                "bricks": st.brick_instances,
                "cards": st.card_instances,
                "surfel_instances": st.surfel_instances,
                "active_surfels": st.active_surfels,
                "surfel_compute": surfel_compute,
                "compute_dispatches": st.surfel_compute_draws,
                "ewa_draws": st.surfel_ewa_draws,
                "point_draws": st.surfel_point_draws,
                "voxel_pool_bytes": st.voxel_pool_bytes,
                "voxel_pool_mib": st.voxel_pool_bytes as f64 / (1024.0 * 1024.0),
            }))
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "=== Voxlet Offscreen Benchmark ({} actors, {frames} frames per pass) ===\n  \
             GPU Adapter                : {} ({} / {})\n  \
             Last frame size            : {}x{} internal -> {width}x{height} output\n  \
             Simulation + IK + Crowd AI : p50 = {:.3} ms | p95 = {:.3} ms\n  \
             Pipelined throughput       : avg = {:.3} ms ({:.0} offscreen frames/s)\n  \
             Total Sim + GPU Sync Frame : p50 = {:.3} ms | p95 = {:.3} ms\n  \
             GPU Draw Batching          : {} visible chunks, {} bricks, {} cards, {} surfel instances ({} surfels)\n  \
             Last frame                 : surfel_compute={}, compute_dispatches={}, ewa_draws={}, point_draws={}, voxel_pool_mib={:.3}",
            sim.bundle.actors.len(),
            adapter_name,
            adapter_backend,
            adapter_device_type,
            st.virtual_width,
            st.virtual_height,
            p50_sim,
            p95_sim,
            pipelined_avg_ms,
            pipelined_fps,
            p50_tot,
            p95_tot,
            st.visible_chunks,
            st.brick_instances,
            st.card_instances,
            st.surfel_instances,
            st.active_surfels,
            surfel_compute,
            st.surfel_compute_draws,
            st.surfel_ewa_draws,
            st.surfel_point_draws,
            st.voxel_pool_bytes as f64 / (1024.0 * 1024.0),
        );
    }
    Ok(())
}
