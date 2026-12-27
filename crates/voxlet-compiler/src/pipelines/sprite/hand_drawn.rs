//! Fixed-canvas PNGs. The artist has already chosen alignment, colors and coverage.
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use image::RgbaImage;
use voxlet_format::VoxletLimits;

use super::pack_writer::{write_sprite_pack, PackWriteParams};
use super::types::{ActionClipRange, DissectSpriteReport};
use crate::importers::{slice_rgba_spritesheet, ImportError};
use crate::media::storage::check_id;
use crate::pack::CompileError;

pub struct HandDrawnOptions<'a> {
    pub id: &'a str,
    pub grid: Option<(u32, u32)>,
    pub fps: f32,
    pub world_height_voxels: f32,
}

/// Accept untagged (assumed sRGB) or sRGB PNGs. The card has no place for an
/// ICC profile. Never discard one or reinterpret wide-gamut samples as sRGB.
fn check_color(info: &png::Info<'_>) -> Result<(), String> {
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err("hand-drawn input must be an RGBA8 PNG".into());
    }
    if info.animation_control.is_some() {
        return Err("use a static PNG or an explicit grid instead of APNG".into());
    }
    let mut srgb = png::Info::default();
    srgb.srgb = Some(png::SrgbRenderingIntent::Perceptual);
    if info.icc_profile.is_some()
        || info.gamma().is_some_and(|g| Some(g) != srgb.gamma())
        || info
            .chromaticities()
            .is_some_and(|c| Some(c) != srgb.chromaticities())
        || info.coding_independent_code_points.is_some_and(|c| {
            // Full-range RGB, BT.709 primaries and sRGB transfer.
            (
                c.color_primaries,
                c.transfer_function,
                c.matrix_coefficients,
            ) != (1, 13, 0)
                || !c.is_video_full_range_image
        })
    {
        return Err(
            "convert the artwork to sRGB and export with an sRGB tag or without a profile".into(),
        );
    }
    Ok(())
}

pub(super) fn read_png(
    file: impl Read + Seek,
    (cols, rows): (u32, u32),
    max_size: [u32; 2],
) -> Result<RgbaImage, String> {
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_ignore_text_chunk(true);
    let (w, h) = decoder
        .read_header_info()
        .map_err(|e| e.to_string())?
        .size();
    if cols == 0 || rows == 0 || !w.is_multiple_of(cols) || !h.is_multiple_of(rows) {
        return Err(format!(
            "grid {cols}x{rows} must exactly divide the {w}x{h} canvas"
        ));
    }
    // Card dimensions and rig frame indices are u16. Bound the decoded plane
    // before allocating it, including transparent margins.
    if w > max_size[0] || h > max_size[1] {
        return Err(format!("tile {w}x{h} extends beyond the source canvas"));
    }
    if w / cols > u16::MAX as u32
        || h / rows > u16::MAX as u32
        || u64::from(cols) * u64::from(rows) > u64::from(u16::MAX)
        || u64::from(w) * u64::from(h)
            >= (VoxletLimits::default().max_uncompressed_bytes / 4) as u64
    {
        return Err(format!(
            "canvas {w}x{h} with grid {cols}x{rows} exceeds card or byte limits"
        ));
    }
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    check_color(reader.info())?;
    let mut sheet = RgbaImage::new(w, h);
    reader
        .next_frame(sheet.as_mut())
        .map_err(|e| e.to_string())?;
    reader.finish().map_err(|e| e.to_string())?;
    Ok(sheet)
}

/// Import a hand-drawn still or an exact grid, retaining every RGBA byte.
/// No implicit manifest, matting, crop, alignment, resize or palette lookup.
pub fn import_hand_drawn_to_pack(
    image_path: &Path,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &HandDrawnOptions<'_>,
) -> Result<DissectSpriteReport, CompileError> {
    let invalid = |reason| CompileError::Import {
        path: image_path.display().to_string(),
        source: ImportError::Image(reason),
    };
    check_id(opts.id).map_err(|e| invalid(e.to_string()))?;
    if !opts.fps.is_finite()
        || opts.fps <= 0.0
        || !opts.world_height_voxels.is_finite()
        || opts.world_height_voxels <= 0.0
    {
        return Err(invalid(
            "fps and world height must be finite and positive".into(),
        ));
    }
    let file = File::open(image_path).map_err(|e| CompileError::Io {
        path: image_path.display().to_string(),
        message: e.to_string(),
    })?;
    let (cols, rows) = opts.grid.unwrap_or((1, 1));
    let sheet = read_png(file, (cols, rows), [u32::MAX; 2]).map_err(invalid)?;
    let frames = if (cols, rows) == (1, 1) {
        vec![sheet]
    } else {
        slice_rgba_spritesheet(&sheet, cols, rows)
    };
    write_sprite_pack(
        &PackWriteParams {
            id: opts.id,
            norm_frames: &frames,
            frame_size: [frames[0].width(), frames[0].height()],
            clip_ranges: &[ActionClipRange {
                id: "idle".into(),
                start_frame: 0,
                end_frame_incl: frames.len() - 1,
                fps: opts.fps,
                looped: true,
            }],
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: None,
            // Explicit opt-out survives pack.json and subsequent .vxpack/.vxc
            // compilation, including the automatic switch at four frames.
            indexed_delta: Some(false),
        },
        out_pack_dir,
        out_scene_dir,
        "NOASSERTION",
    )
}
