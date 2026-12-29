use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use image::{Rgba, RgbaImage};
use voxlet_compiler::{
    run_registered_media_pipeline, validate_world_bundle, MediaPipelineContext, PipelineArtifact,
    PipelineJobContext,
};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_gpu::{GpuError, VoxletGpuRenderer};
use voxlet_sim::VoxletSimulation;

use super::video::{self, Manifest, Session};

#[derive(Default)]
struct BatchJobResult {
    id: String,
    kind: String,
    label: String,
    license: String,
    dissect_ms: f64,
    compile_ms: f64,
    check_ok: bool,
    raw_input_bytes: u64,
    vxc_bytes: u64,
    frames: usize,
    active_voxels: usize,
    surfel_count: usize,
    surfel_vram_bytes: usize,
    clip_count: usize,
    representation: String,
    occupancy_pct: f32,
    resolution: String,
    vxc_path: PathBuf,
    media_dir: Option<PathBuf>,
    gpu_p50_ms: f64,
    gpu_p95_ms: f64,
    fps_p50: f64,
    fps_p95: f64,
    error: Option<String>,
}

impl BatchJobResult {
    // The renderer may still be bound to a previous job after an upload error.
    // Mark this job failed before the next stage can count it or record timings.
    fn record_upload(&mut self, stage: &str, upload: Result<(), GpuError>) -> bool {
        if let Err(err) = upload {
            let error = format!("{stage} GPU upload failed: {err}");
            eprintln!("  {}: {error}", self.id);
            self.error = Some(error);
            self.check_ok = false;
            return false;
        }
        true
    }

    fn record_timings(&mut self, times: &mut [f64]) {
        times.sort_by(f64::total_cmp);
        self.gpu_p50_ms = times[times.len() / 2];
        self.gpu_p95_ms = times[times.len() * 95 / 100];
        self.fps_p50 = 1000.0 / self.gpu_p50_ms.max(0.01);
        self.fps_p95 = 1000.0 / self.gpu_p95_ms.max(0.01);
    }
}

fn run_single_batch_job(
    job: &serde_json::Value,
    base_dir: &Path,
    out_dir: &Path,
    limits: &VoxletLimits,
) -> BatchJobResult {
    let id = job["id"].as_str().unwrap_or("unnamed").to_string();
    let kind = job["kind"].as_str().unwrap_or("unknown").to_string();
    let label = job["label"].as_str().unwrap_or(&id).to_string();
    let license = job["license"].as_str().unwrap_or("unspecified").to_string();
    let vxc_path = out_dir.join("bundles").join(format!("{id}.vxc"));

    let mut res = BatchJobResult {
        id: id.clone(),
        kind: kind.clone(),
        label,
        license,
        vxc_path: vxc_path.clone(),
        ..Default::default()
    };

    // The compiler registry uses canonical ids. Accept the same CLI spellings
    // in media job manifests without changing any world pipeline parameters.
    let mut normalized;
    let job = match (kind.as_str(), job["adapter_id"].as_str()) {
        ("image_hd" | "video_hd", Some(id @ ("builtin-luma" | "builtin-box"))) => {
            normalized = job.clone();
            normalized["adapter_id"] = id.replace('-', "_").into();
            &normalized
        }
        _ => job,
    };
    let ctx = PipelineJobContext {
        id: &id,
        job,
        base_dir,
        out_dir,
        limits,
    };
    let started = Instant::now();
    // Video promotion rebuilds a shared library catalog. Serialize only those jobs.
    static CATALOG: Mutex<()> = Mutex::new(());
    let _catalog =
        (kind == "video_hd" && !job["promote"].is_null()).then(|| CATALOG.lock().unwrap());
    let ctx = MediaPipelineContext {
        job: ctx,
        adapters: &[],
    };
    let out = match run_registered_media_pipeline(&kind, &ctx) {
        Ok(PipelineArtifact::World(o)) => o,
        Ok(media) => {
            res.dissect_ms = started.elapsed().as_secs_f64() * 1000.0;
            res.raw_input_bytes = job["src"]
                .as_str()
                .and_then(|p| fs::metadata(base_dir.join(p)).ok())
                .map_or(0, |metadata| metadata.len());
            res.error = record_media(media, out_dir, &mut res).err();
            res.check_ok = res.error.is_none();
            return res;
        }
        Err(e) => {
            res.error = Some(e);
            return res;
        }
    };

    res.dissect_ms = out.dissect_ms;
    res.compile_ms = out.compile_ms;
    res.raw_input_bytes = out.raw_input_bytes;
    res.frames = out.frames;
    res.active_voxels = out.active_voxels;
    res.surfel_count = out.surfel_count;
    res.surfel_vram_bytes = out.surfel_vram_bytes;
    res.clip_count = out.clip_count;
    res.representation = out.representation;
    res.occupancy_pct = out.occupancy_pct;
    res.resolution = out.resolution;

    let report = validate_world_bundle(&out.bundle, limits);
    if !report.is_valid() {
        res.error = Some(format!("validation failed: {:?}", report.errors));
        return res;
    }

    if out.pre_encoded_vxc {
        res.vxc_bytes = out.vxc_bytes;
    } else {
        let encoded = match out.bundle.encode_vxc() {
            Ok(b) => b,
            Err(e) => {
                res.error = Some(e.to_string());
                return res;
            }
        };
        res.vxc_bytes = encoded.len() as u64;
        if let Err(e) = fs::write(&vxc_path, encoded) {
            res.error = Some(e.to_string());
            return res;
        }
    }
    res.check_ok = true;
    res
}

fn record_media(
    artifact: PipelineArtifact,
    out_dir: &Path,
    res: &mut BatchJobResult,
) -> Result<(), String> {
    let dir = match artifact {
        PipelineArtifact::Image { asset_dir } => {
            Manifest::Asset.validate(&asset_dir)?;
            asset_dir
        }
        PipelineArtifact::Video {
            project_dir,
            asset_dirs,
        } => {
            Manifest::Video.validate(&project_dir)?;
            if !asset_dirs.is_empty() {
                Manifest::Library.validate(&out_dir.join("library.vxlib"))?;
            }
            project_dir
        }
        PipelineArtifact::World(_) => unreachable!(),
    };
    let session = Session::open(&dir).map_err(|e| e.to_string())?;
    let [w, h] = session.sim.evaluate().canvas;
    res.resolution = format!("{w}x{h}");
    res.frames = session.frames.len();
    res.media_dir = Some(dir);
    Ok(())
}

fn build_contact_sheet(tiles: &[(String, RgbaImage)], tile_size: u32, cols: usize) -> RgbaImage {
    let cols = cols.max(1).min(tiles.len().max(1));
    let rows = tiles.len().div_ceil(cols).max(1);
    let pad = 12u32;
    let border = 2u32;
    let cell = tile_size + border * 2;
    let sheet_w = pad + (cols as u32) * (cell + pad);
    let sheet_h = pad + (rows as u32) * (cell + pad);
    let mut sheet = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([17, 22, 32, 255]));
    let frame_col = Rgba([40, 52, 74, 255]);

    for (idx, (_, img)) in tiles.iter().enumerate() {
        let r = (idx / cols) as u32;
        let c = (idx % cols) as u32;
        let x0 = pad + c * (cell + pad);
        let y0 = pad + r * (cell + pad);
        for y in y0..(y0 + cell) {
            for x in x0..(x0 + cell) {
                sheet.put_pixel(x, y, frame_col);
            }
        }
        let inner_x = x0 + border;
        let inner_y = y0 + border;
        let iw = img.width().min(tile_size);
        let ih = img.height().min(tile_size);
        for y in 0..ih {
            for x in 0..iw {
                sheet.put_pixel(inner_x + x, inner_y + y, *img.get_pixel(x, y));
            }
        }
    }
    sheet
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut num_jobs: usize = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let mut render_qa = false;
    let mut qa_size: u32 = 360;
    let mut bench_frames: usize = 0;
    let mut upscale: u32 = 2;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out_dir = args.get(i).map(PathBuf::from);
            }
            "--jobs" => {
                i += 1;
                num_jobs = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(num_jobs)
                    .max(1);
            }
            "--render-qa" => {
                render_qa = true;
            }
            "--qa-size" => {
                i += 1;
                qa_size = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(360)
                    .max(64);
            }
            "--bench-frames" => {
                i += 1;
                bench_frames = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(60);
            }
            "--upscale" => {
                i += 1;
                upscale = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(2).max(1);
            }
            other if !other.starts_with('-') => {
                manifest_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown batch flag '{other}'")),
        }
        i += 1;
    }

    let manifest_path = manifest_path.ok_or("usage: voxlet batch <manifest.json> --out <dir>")?;
    let out_dir = out_dir.ok_or("missing --out <dir>")?;
    let raw_manifest = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read '{}': {e}", manifest_path.display()))?;
    let doc: serde_json::Value =
        serde_json::from_str(&raw_manifest).map_err(|e| format!("invalid manifest JSON: {e}"))?;
    let jobs = doc["jobs"]
        .as_array()
        .ok_or("manifest JSON missing 'jobs' array")?;
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(out_dir.join("bundles")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out_dir.join("packs")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out_dir.join("scenes")).map_err(|e| e.to_string())?;
    if render_qa {
        fs::create_dir_all(out_dir.join("qa")).map_err(|e| e.to_string())?;
    }

    let limits = VoxletLimits::default();
    let workers = num_jobs.min(jobs.len().max(1));
    println!(
        "=== Voxlet Asset Factory: {} jobs across {workers} CPU thread(s) ===",
        jobs.len()
    );

    let t_cpu = Instant::now();
    let next_idx = AtomicUsize::new(0);
    let results_mu: Mutex<Vec<(usize, BatchJobResult)>> =
        Mutex::new(Vec::with_capacity(jobs.len()));

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= jobs.len() {
                    break;
                }
                let r = run_single_batch_job(&jobs[idx], base_dir, &out_dir, &limits);
                let output = match &r.media_dir {
                    Some(path) => path.display().to_string(),
                    None => format!("vxc={:6.1}KB", r.vxc_bytes as f64 / 1024.0),
                };
                println!(
                    "  [{}/{}] {:<20} ({:<14}) dissect={:7.1}ms compile={:5.1}ms {} {}",
                    idx + 1,
                    jobs.len(),
                    r.id,
                    r.kind,
                    r.dissect_ms,
                    r.compile_ms,
                    output,
                    if r.check_ok {
                        "OK"
                    } else {
                        r.error.as_deref().unwrap_or("ERR")
                    }
                );
                results_mu.lock().unwrap().push((idx, r));
            });
        }
    });

    let cpu_stage_wall_ms = t_cpu.elapsed().as_secs_f64() * 1000.0;
    let mut indexed = results_mu.into_inner().unwrap();
    indexed.sort_by_key(|(idx, _)| *idx);
    let mut results: Vec<BatchJobResult> = indexed.into_iter().map(|(_, r)| r).collect();
    let compiled = results.iter().filter(|r| r.check_ok).count();

    let mut gpu_qa_wall_ms = 0.0f64;
    let mut gpu_bench_wall_ms = 0.0f64;
    let (bw, bh) = (1280u32, 720u32);

    if render_qa || bench_frames > 0 {
        let has_world = results.iter().any(|r| r.check_ok && r.media_dir.is_none());
        let mut renderer_qa = if render_qa && has_world {
            Some(VoxletGpuRenderer::new_headless(1).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let mut renderer_bench = if bench_frames > 0 && has_world {
            Some(VoxletGpuRenderer::new_headless(upscale).map_err(|e| e.to_string())?)
        } else {
            None
        };

        let mut qa_tiles: Vec<(String, RgbaImage)> = Vec::new();
        if render_qa {
            let t_qa = Instant::now();
            for r in &mut results {
                if !r.check_ok {
                    continue;
                }
                if let Some(dir) = &r.media_dir {
                    let out = out_dir.join("qa").join(&r.id);
                    video::qa::run(dir, &out, None).map_err(|e| e.to_string())?;
                    let image = image::open(out.join("layers-only-composite.png"))
                        .map_err(|e| e.to_string())?;
                    qa_tiles.push((r.id.clone(), image.thumbnail(qa_size, qa_size).into_rgba8()));
                    continue;
                }
                let rend = renderer_qa.as_mut().unwrap();
                let bytes = fs::read(&r.vxc_path).map_err(|e| e.to_string())?;
                let bundle =
                    VoxletWorldBundle::decode_vxc(&bytes, &limits).map_err(|e| e.to_string())?;
                if !r.record_upload("QA", rend.try_upload_bundle(&bundle)) {
                    continue;
                }
                let mut sim = VoxletSimulation::new(bundle);
                let snap = if r.kind == "mesh" {
                    let has_skeletal_anim = sim
                        .bundle
                        .rigs
                        .first()
                        .map(|rig| {
                            rig.clips
                                .iter()
                                .any(|c| c.id != "turntable" && c.id != "stand")
                        })
                        .unwrap_or(false);
                    if has_skeletal_anim {
                        sim.reset_and_seek(500);
                    }
                    sim.evaluate_snapshot()
                } else {
                    sim.step(16.667)
                };
                let (rgba, _) = rend
                    .render_rgba8_frame(&sim.bundle, &snap, qa_size, qa_size)
                    .map_err(|e| e.to_string())?;
                let img = RgbaImage::from_raw(qa_size, qa_size, rgba)
                    .ok_or("QA frame dimension mismatch")?;
                img.save(out_dir.join("qa").join(format!("{}.png", r.id)))
                    .map_err(|e| e.to_string())?;
                qa_tiles.push((r.id.clone(), img));
            }
            if !qa_tiles.is_empty() {
                let cols = if qa_tiles.len() <= 4 {
                    qa_tiles.len()
                } else if qa_tiles.len() == 9 {
                    3
                } else {
                    5
                };
                let sheet = build_contact_sheet(&qa_tiles, qa_size, cols);
                sheet
                    .save(out_dir.join("factory-contact-sheet.png"))
                    .map_err(|e| e.to_string())?;
            }
            gpu_qa_wall_ms = t_qa.elapsed().as_secs_f64() * 1000.0;
        }

        if bench_frames > 0 {
            let start = Instant::now();
            for result in &mut results {
                let Some(dir) = &result.media_dir else {
                    continue;
                };
                let mut session = Session::open(dir).map_err(|e| e.to_string())?;
                let mut gpu = session.renderer().map_err(|e| e.to_string())?;
                let mut times = Vec::with_capacity(bench_frames);
                for i in 0..bench_frames {
                    let start = Instant::now();
                    let plan = session
                        .seek((i % session.frames.len()) as u32)
                        .map_err(|e| e.to_string())?;
                    session
                        .draw(&mut gpu, &plan, Default::default())
                        .map_err(|e| e.to_string())?;
                    times.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                result.record_timings(&mut times);
            }
            gpu_bench_wall_ms = start.elapsed().as_secs_f64() * 1000.0;
        }
        if let Some(rend) = renderer_bench.as_mut() {
            let t_bench = Instant::now();
            let out_tex = rend.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("batch-bench-target"),
                size: wgpu::Extent3d {
                    width: bw,
                    height: bh,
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

            for r in &mut results {
                if !r.check_ok || r.media_dir.is_some() {
                    continue;
                }
                let bytes = fs::read(&r.vxc_path).map_err(|e| e.to_string())?;
                let bundle =
                    VoxletWorldBundle::decode_vxc(&bytes, &limits).map_err(|e| e.to_string())?;
                if !r.record_upload("Benchmark", rend.try_upload_bundle(&bundle)) {
                    continue;
                }
                let mut sim = VoxletSimulation::new(bundle);
                for _ in 0..5 {
                    let snap = sim.step(16.667);
                    let _ = rend.render_to_view(&sim.bundle, &snap, &out_view, bw, bh);
                }
                rend.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .map_err(|e| e.to_string())?;
                let mut times = Vec::with_capacity(bench_frames);
                for _ in 0..bench_frames {
                    let t0 = Instant::now();
                    let snap = sim.step(16.667);
                    let _ = rend.render_to_view(&sim.bundle, &snap, &out_view, bw, bh);
                    rend.device
                        .poll(wgpu::PollType::wait_indefinitely())
                        .map_err(|e| e.to_string())?;
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
                r.record_timings(&mut times);
            }
            gpu_bench_wall_ms += t_bench.elapsed().as_secs_f64() * 1000.0;
        }
    }

    let jobs_total = results.len();
    let jobs_passed = results.iter().filter(|r| r.check_ok).count();
    let total_frames: usize = results.iter().map(|r| r.frames).sum();
    let total_voxels: usize = results.iter().map(|r| r.active_voxels).sum();
    let total_surfels: usize = results.iter().map(|r| r.surfel_count).sum();
    let total_raw_bytes: u64 = results.iter().map(|r| r.raw_input_bytes).sum();
    let total_vxc_bytes: u64 = results.iter().map(|r| r.vxc_bytes).sum();
    let total_raw_kb = total_raw_bytes as f64 / 1024.0;
    let total_vxc_kb = total_vxc_bytes as f64 / 1024.0;
    let media_count = results.iter().filter(|r| r.media_dir.is_some()).count();
    let world_inputs: u64 = results
        .iter()
        .filter(|r| r.media_dir.is_none())
        .map(|r| r.raw_input_bytes)
        .sum();
    let compression_ratio = if world_inputs > 0 {
        total_vxc_bytes as f64 / world_inputs as f64
    } else {
        0.0
    };
    let assets_per_sec = if cpu_stage_wall_ms > 0.0 {
        (compiled as f64) / (cpu_stage_wall_ms / 1000.0)
    } else {
        0.0
    };

    let jobs_json: Vec<serde_json::Value> = results
        .iter()
        .map(|r| {
            let mut job = serde_json::json!({
                "id": r.id,
                "kind": r.kind,
                "label": r.label,
                "license": r.license,
                "dissect_ms": r.dissect_ms,
                "compile_ms": r.compile_ms,
                "check_ok": r.check_ok,
                "raw_input_bytes": r.raw_input_bytes,
                "vxc_bytes": r.vxc_bytes,
                "frames": r.frames,
                "active_voxels": r.active_voxels,
                "surfel_count": r.surfel_count,
                "surfel_vram_bytes": r.surfel_vram_bytes,
                "clip_count": r.clip_count,
                "representation": r.representation,
                "occupancy_pct": r.occupancy_pct,
                "resolution": r.resolution,
                "gpu_p50_ms": r.gpu_p50_ms,
                "gpu_p95_ms": r.gpu_p95_ms,
                "fps_p50": r.fps_p50,
                "fps_p95": r.fps_p95,
                "error": r.error,
            });
            if let Some(path) = &r.media_dir {
                job["media_dir"] = serde_json::json!(path);
            }
            job
        })
        .collect();

    let report_json = serde_json::json!({
        "jobs_total": jobs_total,
        "jobs_passed": jobs_passed,
        "threads": workers,
        "cpu_stage_wall_ms": cpu_stage_wall_ms,
        "gpu_qa_wall_ms": gpu_qa_wall_ms,
        "gpu_bench_wall_ms": gpu_bench_wall_ms,
        "total_frames": total_frames,
        "total_voxels": total_voxels,
        "total_surfels": total_surfels,
        "total_raw_kb": total_raw_kb,
        "total_vxc_kb": total_vxc_kb,
        "compression_ratio": compression_ratio,
        "assets_per_sec": assets_per_sec,
        "jobs": jobs_json,
    });
    fs::write(
        out_dir.join("factory-report.json"),
        serde_json::to_string_pretty(&report_json).unwrap(),
    )
    .map_err(|e| e.to_string())?;

    let payload = if media_count == 0 {
        format!("{total_raw_kb:.1} KB raw -> {total_vxc_kb:.1} KB .vxc")
    } else {
        format!("{total_raw_kb:.1} KB input, {media_count} native media directories, {total_vxc_kb:.1} KB .vxc")
    };
    let totals = if media_count == 0 {
        format!("`{total_raw_kb:.1} KB` raw → `{total_vxc_kb:.1} KB` `.vxc` (`{compression_ratio:.2}×`)")
    } else {
        payload.clone()
    };
    let mut md = format!(
        "# Voxlet Asset Factory Report\n\n\
         - **Jobs**: {jobs_passed} / {jobs_total} passed\n\
         - **CPU Stage**: `{cpu_stage_wall_ms:.1} ms` across **{workers}** thread(s) (**{assets_per_sec:.2} assets/s**)\n\
         - **GPU QA Wall**: `{gpu_qa_wall_ms:.1} ms` | **GPU Bench Wall**: `{gpu_bench_wall_ms:.1} ms`\n\
         - **Totals**: `{total_frames}` RGBA8 frames · `{total_surfels}` hollow 3D surfels · `{total_voxels}` sparse 3D voxels · {totals}\n\n\
         | Asset | Kind | Asset resolution | Content | Dissect | Compile | Raw KB | `.vxc` KB | Offscreen p50 / p95 | Status |\n\
         | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n",
    );
    for r in &results {
        let content = if r.surfel_count > 0 {
            if r.clip_count > 0 {
                format!(
                    "{} surfels ({:.1}% · {} clips)",
                    r.surfel_count, r.occupancy_pct, r.clip_count
                )
            } else {
                format!("{} surfels ({:.1}%)", r.surfel_count, r.occupancy_pct)
            }
        } else if r.active_voxels > 0 {
            format!("{} vox ({:.1}%)", r.active_voxels, r.occupancy_pct)
        } else {
            format!("{}f", r.frames)
        };
        let gpu_col = if r.gpu_p50_ms > 0.0 {
            format!("{:.2} / {:.2} ms", r.gpu_p50_ms, r.gpu_p95_ms)
        } else {
            "—".to_string()
        };
        let status = if r.check_ok { "PASS" } else { "FAIL" };
        md.push_str(&format!(
            "| `{}` | `{}` | `{}` | {} | {:.1} ms | {:.1} ms | {:.1} | {:.1} | {} | {} |\n",
            r.id,
            r.kind,
            r.resolution,
            content,
            r.dissect_ms,
            r.compile_ms,
            r.raw_input_bytes as f64 / 1024.0,
            r.vxc_bytes as f64 / 1024.0,
            gpu_col,
            status
        ));
    }
    if bench_frames > 0 {
        md.push_str(&format!(
            "\nOffscreen timings cover {bench_frames} frames per measured asset. Scene timings include simulation, rendering and GPU wait at {bw}×{bh} output (requested upscale {upscale}×). Native media timings include seeking, drawing and pixel readback.\n"
        ));
    }
    fs::write(out_dir.join("factory-report.md"), &md).map_err(|e| e.to_string())?;

    println!(
        "\n=== Factory Summary ===\n  Passed          : {jobs_passed}/{jobs_total}\n  CPU Wall ({workers}t)  : {cpu_stage_wall_ms:.1} ms ({assets_per_sec:.2} assets/s)\n  GPU QA Wall     : {gpu_qa_wall_ms:.1} ms\n  GPU Bench Wall  : {gpu_bench_wall_ms:.1} ms\n  Payload         : {payload}\n  Report          : {}",
        out_dir.join("factory-report.md").display()
    );
    if jobs_passed != jobs_total {
        return Err(format!(
            "{} of {} factory jobs failed (see factory-report.md)",
            jobs_total - jobs_passed,
            jobs_total
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_upload_fails_only_its_job_and_skips_timings() {
        let mut job = BatchJobResult {
            check_ok: true,
            ..Default::default()
        };
        assert!(job.record_upload("QA", Ok(())));
        assert!(job.check_ok);
        let error = GpuError::PoolTooLarge {
            bytes: 128,
            limit: 64,
        };
        if job.record_upload("Benchmark", Err(error)) {
            job.record_timings(&mut [1.]);
        }
        assert!(!job.check_ok);
        assert!(job.error.unwrap().contains("Benchmark GPU upload failed"));
        assert_eq!(job.fps_p50, 0.);
    }
}
