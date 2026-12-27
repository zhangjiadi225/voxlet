//! Native high-FPS Video/GIF -> 256-color Indexed-Delta Sprite Pack pipeline (`voxlet dissect-video`).
//!
//! Invokes external `ffmpeg` strictly via subprocess (zero GPL linking) to extract frames at the
//! target cadence (default 24 FPS), applies chroma-key or `--matting-cmd` cutout, contrast-aware
//! PixelOE downscaling, union baseline alignment, and writes a zero-deformation `StepHold` Asset
//! Pack + Scene configured for 256-color indexed-delta compression.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use image::RgbaImage;

use super::chroma::normalize_frames_with_pixelize;
use super::dissect::{
    load_and_key_image, resolve_pixelize_with_palette_ref, write_sprite_normal_maps,
};
use super::pack_writer::{write_dissected_pack_and_scene, PackWriteParams};
use super::types::{ActionClipRange, DissectSpriteReport, SpriteAlignMode};
use crate::pack::CompileError;
use crate::pipelines::pixelize::{PixelDownscaleMode, PixelizeConfig};

static VIDEO_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoActionInput {
    pub clip_id: String,
    pub video_path: PathBuf,
    pub fps: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct DissectVideoOptions {
    pub id: String,
    pub actions: Vec<VideoActionInput>,
    pub fps: f32,
    pub max_frames_per_action: Option<usize>,
    pub target_height: u32,
    pub world_height_voxels: f32,
    pub bg_tolerance: f32,
    pub align: SpriteAlignMode,
    pub pixelize: Option<PixelizeConfig>,
    /// Optional canonical anchor image or `.vxasset` to lock Oklab palette colors across clips.
    pub palette_ref: Option<PathBuf>,
    /// When true, automatically trims each action video to its lowest-seam periodic loop interval.
    pub auto_loop: bool,
    /// Minimum frame count considered by `--auto-loop` (default: ~1/3 of clip length, at least 4).
    pub min_loop_frames: Option<usize>,
    /// Maximum frame count considered by `--auto-loop` (default: full clip length).
    pub max_loop_frames: Option<usize>,
    pub matting_cmd: Option<String>,
    pub export_normal_map: bool,
    pub ffmpeg_bin: Option<PathBuf>,
}

impl Default for DissectVideoOptions {
    fn default() -> Self {
        Self {
            id: "video_sprite".into(),
            actions: Vec::new(),
            fps: 24.0,
            max_frames_per_action: Some(240),
            target_height: 160,
            world_height_voxels: 28.0,
            bg_tolerance: 38.0,
            align: SpriteAlignMode::Auto,
            pixelize: Some(PixelizeConfig {
                mode: PixelDownscaleMode::Contrast,
                outline_expand: 0.55,
                bg_tolerance: 38.0,
                ..PixelizeConfig::default()
            }),
            palette_ref: None,
            auto_loop: false,
            min_loop_frames: None,
            max_loop_frames: None,
            matting_cmd: None,
            export_normal_map: false,
            ffmpeg_bin: None,
        }
    }
}

/// Selected half-open frame range `[start, end_excl)` for a periodic seamless loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopRangeSelection {
    pub start: usize,
    pub end_excl: usize,
    pub seam_mae: f32,
}

fn thumb_rgba_diff(a: &RgbaImage, b: &RgbaImage) -> f32 {
    let mut sum = 0u64;
    let mut active = 0u64;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        if pa[3] < 16 && pb[3] < 16 {
            continue;
        }
        active += 1;
        for c in 0..4 {
            sum += (pa[c] as i32 - pb[c] as i32).unsigned_abs() as u64;
        }
    }
    if active == 0 {
        return 0.0;
    }
    (sum as f64 / (active as f64 * 4.0 * 255.0)) as f32
}

/// Finds the lowest-seam periodic loop slice `[start, end_excl)` inside `frames` using
/// compact 32×32 thumbnails and velocity-continuity matching (`diff(start, end)` +
/// `diff(start + 1, end + 1)`) so swinging/walking motions close in the same direction.
pub fn detect_seamless_loop_range(
    frames: &[RgbaImage],
    min_loop_frames: Option<usize>,
    max_loop_frames: Option<usize>,
) -> LoopRangeSelection {
    let n = frames.len();
    if n < 5 {
        return LoopRangeSelection {
            start: 0,
            end_excl: n,
            seam_mae: 0.0,
        };
    }

    let thumbs: Vec<RgbaImage> = frames
        .iter()
        .map(|f| image::imageops::resize(f, 32, 32, image::imageops::FilterType::Triangle))
        .collect();

    let min_len = min_loop_frames
        .unwrap_or_else(|| (n / 3).max(4))
        .clamp(3, n - 1);
    let max_len = max_loop_frames.unwrap_or(n - 1).clamp(min_len, n - 1);

    let step_diffs: Vec<f32> = (0..n - 1)
        .map(|i| thumb_rgba_diff(&thumbs[i], &thumbs[i + 1]))
        .collect();
    let global_motion: f32 =
        step_diffs.iter().copied().sum::<f32>() / step_diffs.len().max(1) as f32;
    let mut prefix_motion = vec![0.0f32; n];
    for i in 0..n - 1 {
        prefix_motion[i + 1] = prefix_motion[i] + step_diffs[i];
    }

    let mut best = LoopRangeSelection {
        start: 0,
        end_excl: n,
        seam_mae: thumb_rgba_diff(&thumbs[0], &thumbs[n - 1]),
    };
    let mut best_score = f32::INFINITY;

    for start in 0..(n - min_len) {
        let max_end = (start + max_len).min(n - 1);
        for end in (start + min_len)..=max_end {
            let len = end - start;
            let avg_motion = (prefix_motion[end] - prefix_motion[start]) / len.max(1) as f32;
            // Skip completely frozen spans when the source video actually contains motion.
            if global_motion > 0.008 && avg_motion < global_motion * 0.25 {
                continue;
            }
            let pos_diff = thumb_rgba_diff(&thumbs[start], &thumbs[end]);
            let vel_diff = if end + 1 < n && start + 1 < end {
                thumb_rgba_diff(&thumbs[start + 1], &thumbs[end + 1])
            } else {
                pos_diff
            };
            // Combine seam pose match + motion direction match; tiny preference for richer length
            // when seam scores are effectively tied.
            let score = pos_diff * 0.65 + vel_diff * 0.35 - (len as f32 / n as f32) * 0.002;
            if score < best_score {
                best_score = score;
                best = LoopRangeSelection {
                    start,
                    end_excl: end,
                    seam_mae: pos_diff,
                };
            }
        }
    }

    best
}

/// Parses `--action clip_id:path/to/video.mp4` into a [`VideoActionInput`].
pub fn parse_video_action_spec(spec: &str) -> Result<VideoActionInput, String> {
    let (clip_id, path_str) = spec
        .split_once(':')
        .ok_or_else(|| format!("invalid --action '{spec}', expected clip_id:video_path"))?;
    let clip_id = clip_id.trim();
    let path_str = path_str.trim();
    if clip_id.is_empty() {
        return Err(format!("empty clip_id in --action '{spec}'"));
    }
    if path_str.is_empty() {
        return Err(format!("empty video path in --action '{spec}'"));
    }
    Ok(VideoActionInput {
        clip_id: clip_id.to_string(),
        video_path: PathBuf::from(path_str),
        fps: None,
    })
}

fn find_ffmpeg(custom: Option<&Path>) -> Result<PathBuf, CompileError> {
    if let Some(p) = custom {
        let ok = Command::new(p)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            return Ok(p.to_path_buf());
        }
        return Err(CompileError::Io {
            path: p.display().to_string(),
            message: format!(
                "ffmpeg binary '{}' is not executable or failed `-version`",
                p.display()
            ),
        });
    }
    if let Some(env_bin) = env::var_os("FFMPEG_PATH") {
        let p = PathBuf::from(env_bin);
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
    Err(CompileError::Io {
        path: "ffmpeg".into(),
        message: "ffmpeg not found in PATH (install ffmpeg via `brew install ffmpeg` or set FFMPEG_PATH)".into(),
    })
}

/// Extracts video frames from `video_path` into `out_dir/f_%05d.png` at `fps` using `ffmpeg`,
/// returning the lexicographically sorted PNG frame paths.
pub fn extract_video_frames_with_ffmpeg(
    video_path: &Path,
    fps: f32,
    out_dir: &Path,
    ffmpeg_bin: Option<&Path>,
) -> Result<Vec<PathBuf>, CompileError> {
    if !video_path.is_file() {
        return Err(CompileError::Io {
            path: video_path.display().to_string(),
            message: "input video file does not exist".into(),
        });
    }
    if !fps.is_finite() || fps <= 0.0 {
        return Err(CompileError::Json {
            path: video_path.display().to_string(),
            message: format!("invalid video extraction fps {fps} (must be > 0)"),
        });
    }

    let ffmpeg = find_ffmpeg(ffmpeg_bin)?;
    fs::create_dir_all(out_dir).map_err(|e| CompileError::Io {
        path: out_dir.display().to_string(),
        message: e.to_string(),
    })?;

    let vf = format!("fps={fps}");
    let out_pattern = out_dir.join("f_%05d.png");
    let output = Command::new(&ffmpeg)
        .arg("-y")
        .arg("-i")
        .arg(video_path)
        .arg("-vf")
        .arg(&vf)
        .arg(&out_pattern)
        .output()
        .map_err(|e| CompileError::Io {
            path: video_path.display().to_string(),
            message: format!("failed to launch ffmpeg ({}): {e}", ffmpeg.display()),
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr
            .lines()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(CompileError::Io {
            path: video_path.display().to_string(),
            message: if tail.is_empty() {
                format!("ffmpeg exited with status {}", output.status)
            } else {
                format!("ffmpeg exited with status {}: {tail}", output.status)
            },
        });
    }

    let mut frames: Vec<PathBuf> = fs::read_dir(out_dir)
        .map_err(|e| CompileError::Io {
            path: out_dir.display().to_string(),
            message: e.to_string(),
        })?
        .filter_map(|e| e.ok().map(|ent| ent.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .collect();
    frames.sort();

    if frames.is_empty() {
        return Err(CompileError::Io {
            path: video_path.display().to_string(),
            message: "ffmpeg extracted 0 PNG frames from video".into(),
        });
    }
    Ok(frames)
}

fn subsample_paths(
    paths: Vec<PathBuf>,
    source_fps: f32,
    max_frames: Option<usize>,
) -> (Vec<PathBuf>, f32) {
    let mut fps = if source_fps.is_finite() && source_fps > 0.0 {
        source_fps
    } else {
        24.0
    };
    if let Some(cap) = max_frames {
        if cap > 0 && paths.len() > cap {
            let len = paths.len();
            let mut sampled = Vec::with_capacity(cap);
            for i in 0..cap {
                let idx = ((i * len) / cap).min(len - 1);
                sampled.push(paths[idx].clone());
            }
            fps = (fps * cap as f32 / len as f32).max(1.0);
            return (sampled, fps);
        }
    }
    (paths, fps)
}

/// Dissects one or more video clips (`.mp4`, `.webm`, `.gif`, etc.) via `ffmpeg` into a unified
/// `StepHold` Asset Pack + optional Scene configured with 256-color indexed-delta compression.
pub fn dissect_video_to_pack(
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectVideoOptions,
) -> Result<DissectSpriteReport, CompileError> {
    if opts.actions.is_empty() {
        return Err(CompileError::Json {
            path: opts.id.clone(),
            message: "at least one video input is required".into(),
        });
    }

    let seq = VIDEO_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_root = std::env::temp_dir().join(format!(
        "voxlet-dissect-video-{}-{seq}",
        std::process::id()
    ));
    let _temp_guard = TempDirGuard(temp_root.clone());

    let mut all_raw_frames: Vec<RgbaImage> = Vec::new();
    let mut clip_ranges: Vec<ActionClipRange> = Vec::with_capacity(opts.actions.len());
    let mut detected_bg: Option<[u8; 3]> = None;

    for (ai, action) in opts.actions.iter().enumerate() {
        let base_fps = action.fps.unwrap_or(opts.fps);
        let action_tmp = temp_root.join(format!("action_{ai:02}"));
        let extracted = extract_video_frames_with_ffmpeg(
            &action.video_path,
            base_fps,
            &action_tmp,
            opts.ffmpeg_bin.as_deref(),
        )?;
        let (selected_paths, eff_fps) =
            subsample_paths(extracted, base_fps, opts.max_frames_per_action);

        let mut action_frames: Vec<RgbaImage> = Vec::with_capacity(selected_paths.len());
        for p in &selected_paths {
            let (im, bg) =
                load_and_key_image(p, opts.matting_cmd.as_deref(), opts.bg_tolerance)?;
            if detected_bg.is_none() {
                detected_bg = bg;
            }
            action_frames.push(im);
        }
        if opts.auto_loop && action_frames.len() >= 5 {
            let loop_sel = detect_seamless_loop_range(
                &action_frames,
                opts.min_loop_frames,
                opts.max_loop_frames,
            );
            if loop_sel.end_excl > loop_sel.start {
                action_frames = action_frames[loop_sel.start..loop_sel.end_excl].to_vec();
            }
        }
        let start_frame = all_raw_frames.len();
        all_raw_frames.extend(action_frames);
        let end_frame_incl = all_raw_frames.len().saturating_sub(1);
        clip_ranges.push(ActionClipRange {
            looped: true,
            id: action.clip_id.clone(),
            start_frame,
            end_frame_incl,
            fps: eff_fps,
        });
    }

    let effective_pixelize = resolve_pixelize_with_palette_ref(
        opts.pixelize.as_ref(),
        opts.palette_ref.as_deref(),
        opts.matting_cmd.as_deref(),
        opts.bg_tolerance,
    )?;

    // Video frames come from a fixed frame canvas, so `Auto` selects `Union` alignment
    // (preserving vertical jumps & camera framing) whenever all clips share dimensions.
    let (norm_frames, frame_size) = normalize_frames_with_pixelize(
        &all_raw_frames,
        opts.target_height,
        opts.align,
        true,
        effective_pixelize.as_ref(),
    );

    let rep = write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &opts.id,
            norm_frames: &norm_frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: detected_bg,
            indexed_delta: Some(true),
        },
        out_pack_dir,
        out_scene_dir,
    )?;

    if opts.export_normal_map {
        write_sprite_normal_maps(&opts.id, &norm_frames, out_pack_dir)?;
    }

    Ok(rep)
}

/// Convenience wrapper dissecting a single video file into an `"idle"` clip pack + optional scene.
pub fn dissect_single_video_to_pack(
    video_path: &Path,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectVideoOptions,
) -> Result<DissectSpriteReport, CompileError> {
    let mut single_opts = opts.clone();
    single_opts.actions = vec![VideoActionInput {
        clip_id: "idle".into(),
        video_path: video_path.to_path_buf(),
        fps: None,
    }];
    dissect_video_to_pack(out_pack_dir, out_scene_dir, &single_opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::load_asset_pack;
    use crate::recipe::compile_scene_file;
    use crate::validator::{validate_asset_pack, validate_world_bundle};
    use voxlet_format::{EasingKind, VoxletLimits, VoxletWorldBundle};

    #[test]
    fn parses_video_action_specs_and_defaults() {
        let act = parse_video_action_spec("walk:clips/walk_24fps.mp4").unwrap();
        assert_eq!(act.clip_id, "walk");
        assert_eq!(act.video_path, PathBuf::from("clips/walk_24fps.mp4"));
        assert_eq!(act.fps, None);

        assert!(parse_video_action_spec("missing_colon.mp4").is_err());
        assert!(parse_video_action_spec(":no_clip.mp4").is_err());
        assert!(parse_video_action_spec("idle:").is_err());

        let defaults = DissectVideoOptions::default();
        assert!((defaults.fps - 24.0).abs() < 1e-4);
        assert_eq!(defaults.max_frames_per_action, Some(240));
        assert_eq!(defaults.target_height, 160);
        assert!((defaults.world_height_voxels - 28.0).abs() < 1e-4);
        let pix = defaults.pixelize.as_ref().unwrap();
        assert_eq!(pix.mode, PixelDownscaleMode::Contrast);
        assert!((pix.outline_expand - 0.55).abs() < 1e-4);
    }

    #[test]
    fn missing_ffmpeg_and_missing_video_return_explicit_errors() {
        let tmp = std::env::temp_dir().join("voxlet-video-err-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let dummy_video = tmp.join("dummy.mp4");
        fs::write(&dummy_video, b"not a real video").unwrap();

        // Missing ffmpeg binary
        let err_missing_bin = extract_video_frames_with_ffmpeg(
            &dummy_video,
            24.0,
            &tmp.join("frames"),
            Some(Path::new("/nonexistent/voxlet_fake_ffmpeg_99999")),
        )
        .unwrap_err();
        assert!(
            err_missing_bin.to_string().contains("ffmpeg"),
            "expected explicit ffmpeg error, got: {err_missing_bin}"
        );

        // Missing input video
        let err_missing_vid = extract_video_frames_with_ffmpeg(
            &tmp.join("does_not_exist.mp4"),
            24.0,
            &tmp.join("frames"),
            None,
        )
        .unwrap_err();
        assert!(
            err_missing_vid.to_string().contains("does not exist"),
            "expected explicit missing file error, got: {err_missing_vid}"
        );

        // Empty actions rejected
        let err_empty = dissect_video_to_pack(&tmp.join("pack"), None, &DissectVideoOptions::default())
            .unwrap_err();
        assert!(err_empty.to_string().contains("at least one video"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dissect_video_end_to_end_with_ffmpeg_indexed_delta_and_stephold() {
        let Ok(ffmpeg) = find_ffmpeg(None) else {
            // Host has no ffmpeg installed; error handling is already covered above.
            return;
        };

        let tmp = std::env::temp_dir().join(format!(
            "voxlet-dissect-video-e2e-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Synthesize a tiny 0.5-second 24 FPS green-screen MP4 with a foreground blue rectangle.
        let mp4_path = tmp.join("synth_24fps.mp4");
        let synth = Command::new(&ffmpeg)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=green:s=64x64:d=0.5:r=24",
                "-vf",
                "drawbox=x=16:y=12:w=32:h=40:color=0x3366cc:t=fill",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&mp4_path)
            .output()
            .expect("spawn ffmpeg for synthetic video");
        assert!(
            synth.status.success(),
            "ffmpeg synthetic video failed: {}",
            String::from_utf8_lossy(&synth.stderr)
        );

        let out_pack = tmp.join("pack");
        let out_scene = tmp.join("scene");
        let opts = DissectVideoOptions {
            id: "synth_vid".into(),
            fps: 24.0,
            max_frames_per_action: Some(240),
            target_height: 48,
            world_height_voxels: 24.0,
            ..DissectVideoOptions::default()
        };

        let rep = dissect_single_video_to_pack(&mp4_path, &out_pack, Some(&out_scene), &opts)
            .expect("dissect_single_video_to_pack");
        assert!(
            rep.frame_count >= 10 && rep.frame_count <= 14,
            "expected ~12 frames at 24fps for 0.5s, got {}",
            rep.frame_count
        );
        assert_eq!(rep.clip_ids, vec!["idle"]);
        assert!(out_pack.join("pack.json").is_file());
        assert!(out_scene.join("scene.json").is_file());

        // Compile pack & scene and verify 256-color indexed-delta encoding + StepHold zero-deformation!
        let limits = VoxletLimits::default();
        let pack = load_asset_pack(&out_pack.join("pack.json"), &limits).unwrap();
        let pack_val = validate_asset_pack(&pack, &limits);
        assert!(pack_val.is_valid(), "pack errors: {:?}", pack_val.errors);
        assert_eq!(pack.cards.len(), 1);
        let card = &pack.cards[0];
        assert!(card.is_indexed_palette(), "expected indexed-delta codec");
        assert!(card.is_true_color());
        assert_eq!(card.codec_name(), "indexed-delta-256");
        assert_eq!(card.frame_count(), rep.frame_count);
        assert!(card.card_palette.len() <= 256);

        let bundle = compile_scene_file(&out_scene.join("scene.json"), &limits).unwrap();
        let bundle_val = validate_world_bundle(&bundle, &limits);
        assert!(
            bundle_val.is_valid(),
            "bundle errors: {:?}",
            bundle_val.errors
        );
        let clip = &bundle.rigs[0].clips[0];
        assert_eq!(clip.id, "idle");
        for kf in &clip.tracks[0].keyframes {
            assert_eq!(kf.easing, EasingKind::StepHold);
            assert_eq!(kf.scale, [1.0, 1.0, 1.0]);
            assert_eq!(kf.bend, 0.0);
        }

        // Verify .vxc binary roundtrip preserves indexed-delta card.
        let vxc = bundle.encode_vxc().unwrap();
        let decoded = VoxletWorldBundle::decode_vxc(&vxc, &limits).unwrap();
        assert!(decoded.cards[0].is_indexed_palette());
        assert_eq!(decoded.cards[0].frame_count(), rep.frame_count);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detect_seamless_loop_recovers_full_period_with_velocity_continuity() {
        use image::Rgba;

        // Build 20 frames: 2 ramp-in frames + two 8-frame sinusoidal pendulum cycles (period = 8)
        // + 2 tail frames. Half-period (4 frames) matches position at zero crossing with opposite
        // velocity, so velocity continuity must pick the true period of 8 frames.
        let make_frame = |cx: i32| -> RgbaImage {
            let mut img = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
            for y in 8..24 {
                for x in (cx - 4).max(0)..(cx + 4).min(32) {
                    img.put_pixel(x as u32, y, Rgba([230, 95, 65, 255]));
                }
            }
            img
        };

        let mut frames = Vec::new();
        frames.push(make_frame(4)); // ramp-in noise
        frames.push(make_frame(5)); // ramp-in noise
        for i in 0..16 {
            let angle = (i as f32 / 8.0) * std::f32::consts::TAU;
            let cx = (16.0 + angle.sin() * 8.0).round() as i32;
            frames.push(make_frame(cx));
        }
        frames.push(make_frame(28)); // tail drift
        frames.push(make_frame(29));

        let sel = detect_seamless_loop_range(&frames, Some(4), Some(12));
        let len = sel.end_excl - sel.start;
        assert_eq!(
            len, 8,
            "expected true 8-frame full cycle (not half-period 4), got {:?} (len={len})",
            sel
        );
        assert!(
            sel.seam_mae < 0.02,
            "expected near-zero loop seam MAE, got {}",
            sel.seam_mae
        );

        // Short sequence safely returns full range without panicking.
        let short = detect_seamless_loop_range(&frames[..3], None, None);
        assert_eq!((short.start, short.end_excl), (0, 3));
    }
}
