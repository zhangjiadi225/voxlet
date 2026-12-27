//! Deterministic HD Video & Storyboard Renderer (`voxlet render-video`).
//!
//! Renders scenes or `.vxc` bundles with fixed-timestep GPU sampling to MP4, WebM, MOV, GIF,
//! or PNG sequences. Invokes external `ffmpeg` strictly via subprocess pipe (zero GPL linking).

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, RgbaImage};
use serde_json::json;
use voxlet_format::{
    AspectPreset, StoryboardEvent, StoryboardEventKind, StoryboardSequence, VoxletWorldBundle,
};
use voxlet_gpu::morph::extract_snapshot_morph_points;
use voxlet_gpu::{HeadlessFramePipeliner, VoxletGpuRenderer};
use voxlet_sim::packet::HostPacket;
use voxlet_sim::timeline::{sample_times, Timeline};
use voxlet_sim::{CameraState, SimFrameSnapshot, VoxletSimulation};

use super::load_or_compile_world;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Mp4,
    Webm,
    Mov,
    Gif,
    Webp,
    PngSeq,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum VideoClock {
    #[default]
    Legacy,
    Exact,
}

impl VideoClock {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "legacy" => Ok(Self::Legacy),
            "exact" => Ok(Self::Exact),
            _ => Err(format!(
                "invalid clock '{value}' (expected legacy or exact)"
            )),
        }
    }
}

struct VideoRenderArgs {
    input: String,
    clock: VideoClock,
    out: PathBuf,
    storyboard: Option<PathBuf>,
    fps: Option<u32>,
    duration_ms: Option<u64>,
    width: u32,
    height: u32,
    aspect: Option<AspectPreset>,
    upscale: u32,
    clip: Option<String>,
    preset: Option<String>,
    tour: bool,
    transparent: bool,
    format: Option<OutputFormat>,
    as_json: bool,
}

pub(crate) struct RenderVideoRequest {
    pub out: PathBuf,
    pub clock: VideoClock,
    pub storyboard: Option<StoryboardSequence>,
    pub storyboard_dir: Option<PathBuf>,
    pub fps: Option<u32>,
    pub duration_ms: Option<u64>,
    pub width: u32,
    pub height: u32,
    pub aspect: Option<AspectPreset>,
    pub upscale: u32,
    pub clip: Option<String>,
    pub preset: Option<String>,
    pub tour: bool,
    pub transparent: bool,
    pub format: Option<String>,
    /// Optional runtime camera, night blend, and initial HostPackets carried over from an interactive MCP session.
    pub initial_camera: Option<CameraState>,
    pub initial_night_blend: Option<f32>,
    pub initial_packets: Vec<HostPacket>,
}

pub(crate) struct RenderVideoSummary {
    pub out_path: String,
    pub format: String,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub transparent: bool,
    pub bytes: Option<u64>,
    pub elapsed_ms: f64,
}

struct VideoEncoderCtx {
    format: OutputFormat,
    out_path: PathBuf,
    width: u32,
    height: u32,
    fps: u32,
    transparent: bool,
}

enum FrameSink {
    PngSequence { dir: PathBuf, index: u32 },
    Gif { encoder: GifEncoder<fs::File>, delay_ms: u32 },
    Ffmpeg { child: Child, stdin: std::process::ChildStdin },
}

impl FrameSink {
    fn open(ctx: &VideoEncoderCtx) -> Result<Self, String> {
        match ctx.format {
            OutputFormat::PngSeq => {
                fs::create_dir_all(&ctx.out_path).map_err(|e| {
                    format!(
                        "failed creating PNG sequence dir '{}': {e}",
                        ctx.out_path.display()
                    )
                })?;
                Ok(Self::PngSequence {
                    dir: ctx.out_path.clone(),
                    index: 0,
                })
            }
            OutputFormat::Gif => {
                if let Some(parent) = ctx.out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                }
                let file = fs::File::create(&ctx.out_path).map_err(|e| e.to_string())?;
                let mut encoder = GifEncoder::new_with_speed(file, 10);
                encoder
                    .set_repeat(Repeat::Infinite)
                    .map_err(|e| e.to_string())?;
                let delay_ms = (1000 / ctx.fps.max(1)).max(10);
                Ok(Self::Gif { encoder, delay_ms })
            }
            OutputFormat::Mp4 | OutputFormat::Webm | OutputFormat::Mov | OutputFormat::Webp => {
                if let Some(parent) = ctx.out_path.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                }
                let ffmpeg = find_ffmpeg()?;
                let mut cmd = Command::new(&ffmpeg);
                cmd.args([
                    "-y",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "-s",
                    &format!("{}x{}", ctx.width, ctx.height),
                    "-r",
                    &ctx.fps.to_string(),
                    "-i",
                    "pipe:0",
                ]);
                match ctx.format {
                    OutputFormat::Mp4 => {
                        cmd.args([
                            "-c:v",
                            "libx264",
                            "-preset",
                            "medium",
                            "-crf",
                            "18",
                            "-pix_fmt",
                            "yuv420p",
                            "-movflags",
                            "+faststart",
                        ]);
                    }
                    OutputFormat::Webm => {
                        cmd.args([
                            "-c:v",
                            "libvpx-vp9",
                            "-crf",
                            "24",
                            "-b:v",
                            "0",
                            "-pix_fmt",
                            if ctx.transparent {
                                "yuva420p"
                            } else {
                                "yuv420p"
                            },
                        ]);
                    }
                    OutputFormat::Mov => {
                        if ctx.transparent {
                            cmd.args([
                                "-c:v",
                                "prores_ks",
                                "-profile:v",
                                "4444",
                                "-pix_fmt",
                                "yuva444p10le",
                            ]);
                        } else {
                            cmd.args([
                                "-c:v",
                                "prores_ks",
                                "-profile:v",
                                "3",
                                "-pix_fmt",
                                "yuv422p10le",
                            ]);
                        }
                    }
                    OutputFormat::Webp => {
                        if !ffmpeg_has_encoder(&ffmpeg, "libwebp_anim") {
                            return Err(format!(
                                "ffmpeg at '{}' was built without the 'libwebp_anim' encoder; install ffmpeg with libwebp support (e.g. `brew install ffmpeg-full`) or use `--format webm` / `--format gif`.",
                                ffmpeg.display()
                            ));
                        }
                        cmd.args([
                            "-c:v",
                            "libwebp_anim",
                            "-lossless",
                            "0",
                            "-quality",
                            "88",
                            "-loop",
                            "0",
                        ]);
                        if ctx.transparent {
                            cmd.args(["-pix_fmt", "yuva420p"]);
                        }
                    }
                    OutputFormat::Gif | OutputFormat::PngSeq => {}
                }
                cmd.arg(&ctx.out_path)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::inherit());

                let mut child = cmd.spawn().map_err(|e| {
                    format!("failed spawning ffmpeg ({}): {e}", ffmpeg.display())
                })?;
                let stdin = child
                    .stdin
                    .take()
                    .ok_or("failed opening stdin pipe to ffmpeg")?;
                Ok(Self::Ffmpeg { child, stdin })
            }
        }
    }

    fn write_frame(&mut self, rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
        match self {
            Self::PngSequence { dir, index } => {
                let path = dir.join(format!("frame_{index:05}.png"));
                *index += 1;
                let img = RgbaImage::from_raw(width, height, rgba.to_vec())
                    .ok_or("failed to wrap RGBA image buffer")?;
                img.save(&path)
                    .map_err(|e| format!("failed saving '{}': {e}", path.display()))
            }
            Self::Gif { encoder, delay_ms } => {
                let img = RgbaImage::from_raw(width, height, rgba.to_vec())
                    .ok_or("failed to wrap RGBA image buffer")?;
                let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(*delay_ms, 1));
                encoder.encode_frame(frame).map_err(|e| e.to_string())
            }
            Self::Ffmpeg { stdin, .. } => stdin
                .write_all(rgba)
                .map_err(|e| format!("failed writing raw RGBA frame to ffmpeg pipe: {e}")),
        }
    }

    fn finish(self) -> Result<(), String> {
        match self {
            Self::PngSequence { .. } | Self::Gif { .. } => Ok(()),
            Self::Ffmpeg { mut child, stdin } => {
                drop(stdin);
                let status = child
                    .wait()
                    .map_err(|e| format!("failed waiting for ffmpeg exit: {e}"))?;
                if !status.success() {
                    return Err(format!("ffmpeg exited with non-zero status: {status}"));
                }
                Ok(())
            }
        }
    }
}

pub(crate) fn render_bundle_video(
    mut bundle: VoxletWorldBundle,
    mut req: RenderVideoRequest,
) -> Result<RenderVideoSummary, String> {
    if let Some(seq) = req.storyboard.as_mut() {
        sort_storyboard_events(&mut seq.events);
    }
    let fps = req
        .fps
        .or_else(|| req.storyboard.as_ref().map(|s| s.fps))
        .unwrap_or(30)
        .clamp(1, 120);
    let duration_ms = req
        .duration_ms
        .or_else(|| req.storyboard.as_ref().map(|s| s.duration_ms))
        .unwrap_or(4000)
        .max(16);
    let samples = sample_times(duration_ms, fps)?;
    let total_frames = samples.len() as u32;
    let transparent = req.transparent || req.storyboard.as_ref().is_some_and(|s| s.transparent_bg);
    let format = match req.format.as_deref() {
        Some(f) => parse_format(f)?,
        None => infer_output_format(&req.out)?,
    };

    let (width, height) = match req.aspect.or_else(|| req.storyboard.as_ref().map(|s| s.aspect)) {
        Some(aspect) => aspect.resolve_dimensions(req.width, req.height),
        None => match format {
            OutputFormat::Mp4 | OutputFormat::Webm | OutputFormat::Mov | OutputFormat::Webp => {
                AspectPreset::Custom.resolve_dimensions(req.width, req.height)
            }
            OutputFormat::Gif | OutputFormat::PngSeq => (req.width.max(16), req.height.max(16)),
        },
    };

    let t_start = Instant::now();
    let mut renderer = VoxletGpuRenderer::new_headless(req.upscale.clamp(1, 8))
        .map_err(|e| format!("wgpu init error: {e}"))?;
    renderer.upload_bundle(&bundle);

    let mut sim = VoxletSimulation::new(bundle.clone());
    if let Some(cam) = req.initial_camera {
        sim.camera = cam;
    }
    if let Some(nb) = req.initial_night_blend {
        sim.apply_packet(HostPacket::SetNightBlend { value: nb });
    }
    if let Some(pid) = &req.preset {
        let preset = bundle
            .camera_presets
            .iter()
            .find(|p| p.id == *pid)
            .ok_or_else(|| format!("camera preset '{pid}' not found in scene"))?;
        sim.camera = preset.into();
    }
    for pkt in req.initial_packets {
        sim.try_apply_packet(pkt)?;
    }
    if let Some(cid) = &req.clip {
        sim.apply_packet(HostPacket::PlayActorClip {
            actor_id: "*".into(),
            clip_id: cid.clone(),
        });
    }
    if req.tour {
        sim.apply_packet(HostPacket::SetTourPlaying { playing: true });
    }
    if transparent {
        sim.apply_packet(HostPacket::SetRenderStyle {
            transparent_bg: true,
            parallax_strength: 0.0,
            dof_strength: 0.0,
            sprite_lighting: 0.0,
        });
    }

    let enc_ctx = VideoEncoderCtx {
        format,
        out_path: req.out.clone(),
        width,
        height,
        fps,
        transparent,
    };
    let mut sink = FrameSink::open(&enc_ctx)?;

    let dt_ms = 1000.0 / fps as f32;
    let events = req
        .storyboard
        .as_ref()
        .map(|s| s.events.as_slice())
        .unwrap_or(&[]);
    let mut timeline = Timeline::from_sorted(events, |event| event.time_ms)?;
    let mut legacy_cursor = 0;
    let mut dispatch_ctx = DispatchCtx {
        clock: req.clock,
        storyboard_dir: req.storyboard_dir.as_deref(),
        bundle: &mut bundle,
        sim: &mut sim,
        renderer: &mut renderer,
    };
    let mut pipeliner = HeadlessFramePipeliner::new(dispatch_ctx.renderer, width, height);
    let mut last_snapshot: Option<SimFrameSnapshot> = None;

    for (frame_idx, sample_ms) in samples.enumerate() {
        if pipeliner.is_full() {
            let (rgba, _stats) = pipeliner
                .recv_oldest(dispatch_ctx.renderer)
                .map_err(|e| format!("GPU readback failed at frame {frame_idx}: {e}"))?;
            sink.write_frame(&rgba, width, height)?;
        }
        let snap = match req.clock {
            VideoClock::Exact => {
                dispatch_ctx.sample_exact(&mut timeline, sample_ms, &mut pipeliner)?
            }
            VideoClock::Legacy => {
                let now = ((frame_idx as f64 * 1000.0) / fps as f64).round() as u64;
                let start = legacy_cursor;
                while legacy_cursor < events.len() && events[legacy_cursor].time_ms <= now {
                    legacy_cursor += 1;
                }
                dispatch_ctx.dispatch(&events[start..legacy_cursor], last_snapshot.as_ref())?;
                dispatch_ctx.evaluate(if frame_idx == 0 { 0. } else { dt_ms })
            }
        };

        pipeliner
            .submit_frame(dispatch_ctx.renderer, dispatch_ctx.bundle, &snap)
            .map_err(|e| format!("GPU render failed at frame {frame_idx}: {e}"))?;
        last_snapshot = Some(snap);
    }

    while pipeliner.in_flight() > 0 {
        let (rgba, _stats) = pipeliner
            .recv_oldest(dispatch_ctx.renderer)
            .map_err(|e| format!("GPU readback drain failed: {e}"))?;
        sink.write_frame(&rgba, width, height)?;
    }

    sink.finish()?;
    let bytes = fs::metadata(&req.out).ok().filter(|m| m.is_file()).map(|m| m.len());
    Ok(RenderVideoSummary {
        out_path: req.out.display().to_string(),
        format: format!("{format:?}"),
        frames: total_frames,
        width,
        height,
        fps,
        duration_ms,
        transparent,
        bytes,
        elapsed_ms: t_start.elapsed().as_secs_f64() * 1000.0,
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let storyboard = match &parsed.storyboard {
        Some(path) => {
            let text = fs::read_to_string(path)
                .map_err(|e| format!("failed reading storyboard '{}': {e}", path.display()))?;
            let seq: StoryboardSequence = serde_json::from_str(&text)
                .map_err(|e| format!("invalid storyboard JSON '{}': {e}", path.display()))?;
            Some(seq)
        }
        None => None,
    };
    let storyboard_dir = parsed
        .storyboard
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf);

    let bundle = load_or_compile_world(&parsed.input)?;
    let summary = render_bundle_video(
        bundle,
        RenderVideoRequest {
            out: parsed.out,
            clock: parsed.clock,
            storyboard,
            storyboard_dir,
            fps: parsed.fps,
            duration_ms: parsed.duration_ms,
            width: parsed.width,
            height: parsed.height,
            aspect: parsed.aspect,
            upscale: parsed.upscale,
            clip: parsed.clip,
            preset: parsed.preset,
            tour: parsed.tour,
            transparent: parsed.transparent,
            format: parsed.format.map(|f| match f {
                OutputFormat::Mp4 => "mp4".into(),
                OutputFormat::Webm => "webm".into(),
                OutputFormat::Mov => "mov".into(),
                OutputFormat::Gif => "gif".into(),
                OutputFormat::Webp => "webp".into(),
                OutputFormat::PngSeq => "png-seq".into(),
            }),
            initial_camera: None,
            initial_night_blend: None,
            initial_packets: Vec::new(),
        },
    )?;

    if parsed.as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "out_path": summary.out_path,
                "format": summary.format,
                "frames": summary.frames,
                "width": summary.width,
                "height": summary.height,
                "fps": summary.fps,
                "duration_ms": summary.duration_ms,
                "transparent": summary.transparent,
                "bytes": summary.bytes,
                "elapsed_ms": summary.elapsed_ms,
            }))
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Video render complete in {:.1} ms: {} frames ({}x{} @ {} fps, {} ms, {}{}) -> {}",
            summary.elapsed_ms,
            summary.frames,
            summary.width,
            summary.height,
            summary.fps,
            summary.duration_ms,
            summary.format,
            if summary.transparent { ", transparent" } else { "" },
            summary.out_path,
        );
    }
    Ok(())
}

fn parse_args(args: &[String]) -> Result<VideoRenderArgs, String> {
    let mut input: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut storyboard: Option<PathBuf> = None;
    let mut clock = VideoClock::default();
    let mut fps: Option<u32> = None;
    let mut duration_ms: Option<u64> = None;
    let mut width: u32 = 1280;
    let mut height: u32 = 720;
    let mut aspect: Option<AspectPreset> = None;
    let mut upscale: u32 = 2;
    let mut clip: Option<String> = None;
    let mut preset: Option<String> = None;
    let mut tour = false;
    let mut transparent = false;
    let mut format: Option<OutputFormat> = None;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out <output_path>")?,
                ));
            }
            "--clock" => {
                i += 1;
                clock = VideoClock::parse(args.get(i).ok_or("missing --clock <legacy|exact>")?)?;
            }
            "--storyboard" => {
                i += 1;
                storyboard = Some(PathBuf::from(
                    args.get(i).ok_or("missing --storyboard <file.json>")?,
                ));
            }
            "--fps" => {
                i += 1;
                fps = Some(
                    args.get(i)
                        .ok_or("missing --fps <u32>")?
                        .parse()
                        .map_err(|_| "invalid --fps")?,
                );
            }
            "--duration-ms" => {
                i += 1;
                duration_ms = Some(
                    args.get(i)
                        .ok_or("missing --duration-ms <u64>")?
                        .parse()
                        .map_err(|_| "invalid --duration-ms")?,
                );
            }
            "--width" => {
                i += 1;
                width = args
                    .get(i)
                    .ok_or("missing --width <u32>")?
                    .parse()
                    .map_err(|_| "invalid --width")?;
            }
            "--height" => {
                i += 1;
                height = args
                    .get(i)
                    .ok_or("missing --height <u32>")?
                    .parse()
                    .map_err(|_| "invalid --height")?;
            }
            "--aspect" => {
                i += 1;
                aspect = Some(parse_aspect(
                    args.get(i)
                        .ok_or("missing --aspect <16:9|9:16|1:1|custom>")?,
                )?);
            }
            "--upscale" => {
                i += 1;
                upscale = args
                    .get(i)
                    .ok_or("missing --upscale <u32>")?
                    .parse()
                    .map_err(|_| "invalid --upscale")?;
            }
            "--clip" => {
                i += 1;
                clip = Some(
                    args.get(i)
                        .ok_or("missing --clip <clip_id>")?
                        .to_string(),
                );
            }
            "--preset" => {
                i += 1;
                preset = Some(
                    args.get(i)
                        .ok_or("missing --preset <preset_id>")?
                        .to_string(),
                );
            }
            "--tour" => tour = true,
            "--transparent" => transparent = true,
            "--json" => as_json = true,
            "--format" => {
                i += 1;
                format = Some(parse_format(
                    args.get(i)
                        .ok_or("missing --format <mp4|webm|mov|gif|webp|png-seq>")?,
                )?);
            }
            other if !other.starts_with('-') => {
                input = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    Ok(VideoRenderArgs {
        input: input.ok_or("missing <scene.json | bundle.vxc> input path")?,
        clock,
        out: out.ok_or("--out <output_path> is required")?,
        storyboard,
        fps,
        duration_ms,
        width,
        height,
        aspect,
        upscale,
        clip,
        preset,
        tour,
        transparent,
        format,
        as_json,
    })
}

fn parse_aspect(s: &str) -> Result<AspectPreset, String> {
    match s.to_ascii_lowercase().as_str() {
        "16:9" | "landscape" | "landscape_16x9" => Ok(AspectPreset::Landscape16x9),
        "9:16" | "portrait" | "portrait_9x16" => Ok(AspectPreset::Portrait9x16),
        "1:1" | "square" | "square_1x1" => Ok(AspectPreset::Square1x1),
        "custom" => Ok(AspectPreset::Custom),
        other => Err(format!(
            "invalid --aspect '{other}' (expected 16:9|9:16|1:1|custom)"
        )),
    }
}

fn parse_format(s: &str) -> Result<OutputFormat, String> {
    match s.to_ascii_lowercase().as_str() {
        "mp4" => Ok(OutputFormat::Mp4),
        "webm" => Ok(OutputFormat::Webm),
        "mov" => Ok(OutputFormat::Mov),
        "gif" => Ok(OutputFormat::Gif),
        "webp" => Ok(OutputFormat::Webp),
        "png-seq" | "png_seq" | "pngseq" => Ok(OutputFormat::PngSeq),
        other => Err(format!(
            "invalid --format '{other}' (expected mp4|webm|mov|gif|webp|png-seq)"
        )),
    }
}

fn infer_output_format(path: &Path) -> Result<OutputFormat, String> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("mp4") => Ok(OutputFormat::Mp4),
        Some("webm") => Ok(OutputFormat::Webm),
        Some("mov") => Ok(OutputFormat::Mov),
        Some("gif") => Ok(OutputFormat::Gif),
        Some("webp") => Ok(OutputFormat::Webp),
        Some("png") | None => Ok(OutputFormat::PngSeq),
        Some(ext) => Err(format!(
            "cannot infer output format from extension '.{ext}' (pass --format mp4|webm|mov|gif|webp|png-seq)"
        )),
    }
}

fn sort_storyboard_events(events: &mut [StoryboardEvent]) {
    events.sort_by_key(|e| e.time_ms);
}

struct DispatchCtx<'a> {
    clock: VideoClock,
    storyboard_dir: Option<&'a Path>,
    bundle: &'a mut VoxletWorldBundle,
    sim: &'a mut VoxletSimulation,
    renderer: &'a mut VoxletGpuRenderer,
}

impl DispatchCtx<'_> {
    fn evaluate(&mut self, dt_ms: f32) -> SimFrameSnapshot {
        if dt_ms == 0. {
            return self.sim.evaluate_snapshot();
        }
        self.renderer.advance_cross_form_morph(
            dt_ms,
            self.sim.curve_p1,
            self.sim.curve_p2,
            self.sim.morph_arc_strength,
        );
        self.sim.step(dt_ms)
    }

    fn sample_exact(
        &mut self,
        timeline: &mut Timeline<'_, StoryboardEvent>,
        target_ms: u64,
        pipeliner: &mut HeadlessFramePipeliner,
    ) -> Result<SimFrameSnapshot, String> {
        for step in timeline.steps_to(target_ms)? {
            self.dispatch(step.events, None)?;
            let snapshot = self.evaluate(step.dt_ms as f32);
            if step.present {
                return Ok(snapshot);
            }
            // Keep the final viewport for LOD and shatter history. A burst
            // starts at its own zero-delta boundary before its age advances.
            pipeliner.advance_frame(self.renderer, self.bundle, &snapshot);
        }
        unreachable!("a timeline always yields its target sample")
    }

    fn dispatch(
        &mut self,
        events: &[StoryboardEvent],
        last_snapshot: Option<&SimFrameSnapshot>,
    ) -> Result<(), String> {
        for event in events {
            match &event.event {
                StoryboardEventKind::PlayClip { actor_id, clip_id } => {
                    self.sim.apply_packet(HostPacket::PlayActorClip {
                        actor_id: actor_id.clone(),
                        clip_id: clip_id.clone(),
                    });
                }
                StoryboardEventKind::CameraPreset { id } => {
                    self.sim
                        .apply_packet(HostPacket::SelectPreset { id: id.clone() });
                }
                StoryboardEventKind::NightBlend { value } => {
                    self.sim
                        .apply_packet(HostPacket::SetNightBlend { value: *value });
                }
                StoryboardEventKind::PixelUpscale { upscale } => {
                    let u = (*upscale).clamp(1, 8);
                    self.sim
                        .apply_packet(HostPacket::SetPixelUpscale { upscale: u });
                    self.renderer.set_pixel_upscale(u);
                }
                StoryboardEventKind::TriggerShatter => {
                    self.sim.apply_packet(HostPacket::TriggerShatter);
                }
                StoryboardEventKind::TriggerImplode => {
                    self.sim.apply_packet(HostPacket::TriggerImplode);
                }
                StoryboardEventKind::SetShatter { amount } => {
                    self.sim
                        .apply_packet(HostPacket::SetShatter { amount: *amount });
                }
                StoryboardEventKind::CrossFormMorph {
                    target_bundle_path,
                    duration_ms,
                    style,
                } => {
                    let resolved = resolve_storyboard_path(self.storyboard_dir, target_bundle_path);
                    let src_snap = match (self.clock, last_snapshot) {
                        // Include earlier edits in this same batch without
                        // consuming queued bursts or publishing cue edges.
                        (VideoClock::Exact, _) => self.sim.peek_observed().frame,
                        (VideoClock::Legacy, Some(s)) => s.clone(),
                        (VideoClock::Legacy, None) => self.sim.evaluate_snapshot(),
                    };
                    let src_points = extract_snapshot_morph_points(self.bundle, &src_snap, 24_000);
                    let new_bundle = load_or_compile_world(&resolved.display().to_string())?;
                    let saved_cam = self.sim.camera;
                    let saved_night = self.sim.night_blend;
                    let saved_time = self.sim.time_ms;
                    let saved_transparent = self.sim.transparent_bg;
                    let saved_parallax = self.sim.parallax_strength;
                    let saved_dof = self.sim.dof_strength;
                    let saved_sprite_lighting = self.sim.sprite_lighting;
                    let mut next_sim = VoxletSimulation::new(new_bundle.clone());
                    next_sim.camera = saved_cam;
                    next_sim.night_blend = saved_night;
                    next_sim.transparent_bg = saved_transparent;
                    next_sim.parallax_strength = saved_parallax;
                    next_sim.dof_strength = saved_dof;
                    next_sim.sprite_lighting = saved_sprite_lighting;
                    if saved_time > 0 {
                        next_sim.reset_and_seek(saved_time);
                    }
                    if let Some(p) = new_bundle.camera_presets.first() {
                        next_sim.apply_packet(HostPacket::SelectPreset { id: p.id.clone() });
                    }
                    let dst_snap = match self.clock {
                        VideoClock::Exact => next_sim.peek_observed().frame,
                        VideoClock::Legacy => next_sim.evaluate_snapshot(),
                    };
                    self.renderer.upload_bundle(&new_bundle);
                    self.renderer.begin_cross_form_morph(
                        &src_points,
                        &new_bundle,
                        &dst_snap,
                        *duration_ms,
                        *style,
                    );
                    *self.bundle = new_bundle;
                    *self.sim = next_sim;
                }
                StoryboardEventKind::AgentState { actor_id, state } => {
                    self.sim.apply_packet(HostPacket::SetAgentState {
                        actor_id: actor_id.clone(),
                        state: *state,
                    });
                }
                StoryboardEventKind::SpeechBubble {
                    actor_id,
                    text,
                    emoji,
                    duration_ms,
                } => {
                    self.sim.apply_packet(HostPacket::SetSpeechBubble {
                        actor_id: actor_id.clone(),
                        text: text.clone(),
                        emoji: emoji.clone(),
                        duration_ms: *duration_ms,
                    });
                }
                StoryboardEventKind::SetSocketPart {
                    actor_id,
                    socket_id,
                    part_id,
                } => {
                    self.sim.apply_packet(HostPacket::SetSocketPart {
                        actor_id: actor_id.clone(),
                        socket_id: socket_id.clone(),
                        part_id: part_id.clone(),
                    });
                }
                StoryboardEventKind::SpawnParticleBurst {
                    count,
                    origin,
                    speed,
                    spread,
                    lifetime_sec,
                    gravity,
                    size,
                    color_rgba,
                    end_color_rgba,
                    emissive,
                    drag,
                    bounce,
                } => {
                    self.sim.apply_packet(HostPacket::SpawnParticleBurst {
                        count: *count,
                        origin: *origin,
                        speed: *speed,
                        spread: *spread,
                        lifetime_sec: *lifetime_sec,
                        gravity: *gravity,
                        size: *size,
                        color_rgba: *color_rgba,
                        end_color_rgba: *end_color_rgba,
                        emissive: *emissive,
                        drag: *drag,
                        bounce: *bounce,
                    });
                }
                StoryboardEventKind::SetParticleEmitter {
                    enabled,
                    rate,
                    origin,
                    speed,
                    spread,
                    lifetime_sec,
                    gravity,
                    size,
                    color_rgba,
                    end_color_rgba,
                    emissive,
                    drag,
                    bounce,
                } => {
                    self.sim.apply_packet(HostPacket::SetParticleEmitter {
                        enabled: *enabled,
                        rate: *rate,
                        origin: *origin,
                        speed: *speed,
                        spread: *spread,
                        lifetime_sec: *lifetime_sec,
                        gravity: *gravity,
                        size: *size,
                        color_rgba: *color_rgba,
                        end_color_rgba: *end_color_rgba,
                        emissive: *emissive,
                        drag: *drag,
                        bounce: *bounce,
                    });
                }
                StoryboardEventKind::SetRenderStyle {
                    transparent_bg,
                    parallax_strength,
                    dof_strength,
                    sprite_lighting,
                } => {
                    self.sim.apply_packet(HostPacket::SetRenderStyle {
                        transparent_bg: *transparent_bg,
                        parallax_strength: *parallax_strength,
                        dof_strength: *dof_strength,
                        sprite_lighting: *sprite_lighting,
                    });
                }
                StoryboardEventKind::SetEmotion {
                    actor_id,
                    emotion,
                    intensity,
                } => {
                    self.sim.apply_packet(HostPacket::SetEmotion {
                        actor_id: actor_id.clone(),
                        emotion: emotion.clone(),
                        intensity: *intensity,
                    });
                }
            }
        }
        Ok(())
    }
}

fn resolve_storyboard_path(base_dir: Option<&Path>, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(dir) = base_dir {
        dir.join(p)
    } else {
        p.to_path_buf()
    }
}

fn ffmpeg_has_encoder(ffmpeg: &Path, encoder: &str) -> bool {
    Command::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .any(|line| line.split_whitespace().nth(1) == Some(encoder))
        })
}

fn find_ffmpeg() -> Result<PathBuf, String> {
    if let Some(custom) = env::var_os("FFMPEG_PATH") {
        let p = PathBuf::from(&custom);
        if p.exists() {
            return Ok(p);
        }
    }
    if Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(PathBuf::from("ffmpeg"));
    }
    for candidate in ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"] {
        let p = PathBuf::from(candidate);
        if p.exists() {
            return Ok(p);
        }
    }
    Err(
        "ffmpeg not found. Install it (e.g. `brew install ffmpeg`), set FFMPEG_PATH, or use `--format png-seq` / `--format gif`."
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_output_format_from_extension() {
        assert_eq!(
            infer_output_format(Path::new("out/demo.mp4")).unwrap(),
            OutputFormat::Mp4
        );
        assert_eq!(
            infer_output_format(Path::new("out/demo.WEBM")).unwrap(),
            OutputFormat::Webm
        );
        assert_eq!(
            infer_output_format(Path::new("out/demo.mov")).unwrap(),
            OutputFormat::Mov
        );
        assert_eq!(
            infer_output_format(Path::new("out/demo.gif")).unwrap(),
            OutputFormat::Gif
        );
        assert_eq!(
            infer_output_format(Path::new("out/demo.webp")).unwrap(),
            OutputFormat::Webp
        );
        assert_eq!(
            infer_output_format(Path::new("out/frames")).unwrap(),
            OutputFormat::PngSeq
        );
        assert!(infer_output_format(Path::new("out/demo.avi")).is_err());
    }

    #[test]
    fn webp_format_inference_and_flag_parsing() {
        assert_eq!(
            infer_output_format(Path::new("out/sticker.webp")).unwrap(),
            OutputFormat::Webp
        );
        assert_eq!(
            infer_output_format(Path::new("out/sticker.WEBP")).unwrap(),
            OutputFormat::Webp
        );
        assert_eq!(parse_format("webp").unwrap(), OutputFormat::Webp);
        assert_eq!(parse_format("WEBP").unwrap(), OutputFormat::Webp);

        let cli_args: Vec<String> = [
            "scene.json",
            "--out",
            "out/anim.webp",
            "--format",
            "webp",
            "--transparent",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let parsed = parse_args(&cli_args).unwrap();
        assert_eq!(parsed.format, Some(OutputFormat::Webp));
        assert!(parsed.transparent);
    }

    #[test]
    fn aspect_presets_resolve_even_dimensions() {
        let cases = [
            (AspectPreset::Landscape16x9, 1280, 720),
            (AspectPreset::Portrait9x16, 1280, 720),
            (AspectPreset::Square1x1, 1280, 720),
            (AspectPreset::Custom, 641, 361),
        ];
        for (preset, bw, bh) in cases {
            let (w, h) = preset.resolve_dimensions(bw, bh);
            assert!(w >= 16 && h >= 16, "dimensions too small: {w}x{h}");
            assert!(w.is_multiple_of(2), "width must be even: {w}");
            assert!(h.is_multiple_of(2), "height must be even: {h}");
        }
        assert_eq!(
            AspectPreset::Landscape16x9.resolve_dimensions(1280, 720),
            (1280, 720)
        );
        assert_eq!(
            AspectPreset::Square1x1.resolve_dimensions(1280, 720),
            (720, 720)
        );
    }

    #[test]
    fn video_clock_is_explicit_and_invalid_values_are_rejected() {
        let mut args = vec!["a.vxc".into(), "--out".into(), "frames".into()];
        assert_eq!(parse_args(&args).unwrap().clock, VideoClock::Legacy);
        args.push("--clock".into());
        assert!(parse_args(&args).is_err());
        args.push("exact".into());
        assert_eq!(parse_args(&args).unwrap().clock, VideoClock::Exact);
        args[4] = "unknown".into();
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn exact_video_clock_submits_intermediate_bursts_and_returns_only_the_target() {
        let Ok(mut renderer) = VoxletGpuRenderer::new_headless(1) else {
            return; // GPU adapters are optional on CPU-only test workers.
        };
        let recipe = crate::commands::schema::lookup("pixel-grid").unwrap();
        let grid = serde_json::from_value((recipe.example)()).unwrap();
        let (bytes, _) = voxlet_compiler::craft_pixel_grid_to_vxc(&grid).unwrap();
        let mut bundle = VoxletWorldBundle::decode_vxc(&bytes, &Default::default()).unwrap();
        let mut sim = VoxletSimulation::new(bundle.clone());
        renderer.try_upload_bundle(&bundle).unwrap();
        let actor_id = bundle.actors[0].id.clone();
        let source = sim.peek_observed().frame;
        let points = extract_snapshot_morph_points(&bundle, &source, 256);
        renderer.begin_cross_form_morph(&points, &bundle, &source, 120., 0);
        let mut pipeline = HeadlessFramePipeliner::new(&renderer, 128, 64);
        let burst = |time_ms, count| StoryboardEvent {
            time_ms,
            event: StoryboardEventKind::SpawnParticleBurst {
                count,
                origin: [0.; 3],
                speed: 1.,
                spread: 0.,
                lifetime_sec: 1.,
                gravity: 0.,
                size: 1.,
                color_rgba: [255; 4],
                end_color_rgba: [0; 4],
                emissive: 0.,
                drag: 0.,
                bounce: 0.,
            },
        };
        let mut events = [
            burst(100, 7),
            StoryboardEvent {
                time_ms: 0,
                event: StoryboardEventKind::NightBlend { value: 0.25 },
            },
            burst(75, 3),
            StoryboardEvent {
                time_ms: 75,
                event: StoryboardEventKind::PlayClip {
                    actor_id: actor_id.clone(),
                    clip_id: sim.actor_playback(&actor_id).unwrap().clip_id,
                },
            },
            burst(100, 11),
        ];
        sort_storyboard_events(&mut events);
        let mut timeline = Timeline::from_sorted(&events, |e| e.time_ms).unwrap();
        let mut ctx = DispatchCtx {
            clock: VideoClock::Exact,
            storyboard_dir: None,
            bundle: &mut bundle,
            sim: &mut sim,
            renderer: &mut renderer,
        };
        let first = ctx.sample_exact(&mut timeline, 0, &mut pipeline).unwrap();
        assert_eq!(first.time_ms, 0);
        assert_eq!(first.night_blend, 0.25);
        assert!(ctx.renderer.is_cross_form_morph_active());
        assert!(!ctx.renderer.persistent_particles_active());
        pipeline
            .submit_frame(ctx.renderer, ctx.bundle, &first)
            .unwrap();
        let snapshot = ctx.sample_exact(&mut timeline, 100, &mut pipeline).unwrap();
        assert_eq!(pipeline.in_flight(), 1);
        assert!(ctx.renderer.persistent_particles_active());
        assert!(ctx.renderer.is_cross_form_morph_active());
        assert_eq!(snapshot.time_ms, 100);
        assert_eq!(snapshot.dt_sec, 0.);
        let playback = ctx.sim.actor_playback(&actor_id).unwrap();
        assert_eq!(playback.sample.requested_ms, 25.);
        let counts: Vec<_> = snapshot.particle_bursts.iter().map(|b| b.count).collect();
        assert_eq!(counts, [7, 11]);
        pipeline
            .submit_frame(ctx.renderer, ctx.bundle, &snapshot)
            .unwrap();
        let later = ctx.sample_exact(&mut timeline, 120, &mut pipeline).unwrap();
        assert!(later.particle_bursts.is_empty());
        assert!(!ctx.renderer.is_cross_form_morph_active());
        assert_eq!(pipeline.in_flight(), 2);
        for _ in 0..2 {
            let (rgba, _) = pipeline.recv_oldest(ctx.renderer).unwrap();
            assert_eq!(rgba.len(), 128 * 64 * 4);
        }
    }

    #[test]
    fn storyboard_events_sort_and_fire_deterministically() {
        let mut events = vec![
            StoryboardEvent {
                time_ms: 1500,
                event: StoryboardEventKind::NightBlend { value: 0.9 },
            },
            StoryboardEvent {
                time_ms: 0,
                event: StoryboardEventKind::NightBlend { value: 0.1 },
            },
            StoryboardEvent {
                time_ms: 500,
                event: StoryboardEventKind::SetShatter { amount: 0.5 },
            },
        ];
        sort_storyboard_events(&mut events);
        let times: Vec<u64> = events.iter().map(|e| e.time_ms).collect();
        assert_eq!(times, vec![0, 500, 1500]);

        let mut cursor = 0usize;
        let collect_due = |cur: &mut usize, now: u64| -> Vec<u64> {
            let mut fired = Vec::new();
            while *cur < events.len() && events[*cur].time_ms <= now {
                fired.push(events[*cur].time_ms);
                *cur += 1;
            }
            fired
        };
        assert_eq!(collect_due(&mut cursor, 0), vec![0]);
        assert_eq!(collect_due(&mut cursor, 499), Vec::<u64>::new());
        assert_eq!(collect_due(&mut cursor, 1000), vec![500]);
        assert_eq!(collect_due(&mut cursor, 2000), vec![1500]);
        assert_eq!(collect_due(&mut cursor, 3000), Vec::<u64>::new());
    }
}
