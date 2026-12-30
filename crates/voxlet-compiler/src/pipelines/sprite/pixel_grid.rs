//! Zero-image L0 declarative pixel-grid sprite compiler (`voxlet craft-pixel` / `voxlet_craft_pixel`).
//!
//! Enables AI agents to author crisp 8×8–48×48 retro sprites, Socket accessories, icons, and VFX
//! frames directly from palette-indexed ASCII grids (with optional horizontal mirroring and
//! automatic 1px outer outline) — zero external image generation API required.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use super::pack_writer::{
    build_dissected_world_bundle, write_dissected_pack_and_scene, PackWriteParams,
};
use super::types::{ActionClipRange, DissectSpriteReport};
use crate::pack::CompileError;

fn default_id() -> String {
    "pixel_sprite".into()
}

fn default_world_height() -> f32 {
    20.0
}

fn default_fps() -> f32 {
    6.0
}

fn default_padding() -> u32 {
    1
}

fn default_indexed_delta() -> Option<bool> {
    Some(true)
}

fn default_looped() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PixelGridClip {
    pub id: String,
    pub start_frame: usize,
    pub end_frame_incl: usize,
    #[serde(default = "default_fps")]
    pub fps: f32,
    /// Play once and hold the last frame when false. Existing clips repeat.
    #[serde(default = "default_looped")]
    pub looped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PixelGridRecipe {
    #[serde(default = "default_id")]
    pub id: String,
    #[serde(default = "default_world_height")]
    pub world_height_voxels: f32,
    #[serde(default = "default_fps")]
    pub fps: f32,
    /// When true, each row encodes only the left half and is mirrored horizontally.
    #[serde(default)]
    pub mirror_x: bool,
    /// When true alongside `mirror_x`, avoids duplicating the rightmost column of the half-row
    /// (producing odd-width centered sprites).
    #[serde(default)]
    pub mirror_center_overlap: bool,
    /// Optional hex color (e.g. `"#18202c"`) used to auto-wrap 4-connected opaque pixels with a 1px outline.
    #[serde(default)]
    pub auto_outline: Option<String>,
    /// Transparent safety padding (in pixels) around every frame (default `1` so frames never clip edges).
    #[serde(default = "default_padding")]
    pub padding: u32,
    /// Defaults to `Some(true)` for compact v3 256-color Indexed-Delta encoding.
    #[serde(default = "default_indexed_delta")]
    pub indexed_delta: Option<bool>,
    /// Single-character key -> `#RGB` / `#RGBA` / `#RRGGBB` / `#RRGGBBAA` hex mapping.
    /// `.` and space default to transparent unless explicitly overridden.
    pub palette: HashMap<String, String>,
    /// Sequence of animation frames, each a vector of equal-width ASCII pixel rows.
    pub frames: Vec<Vec<String>>,
    /// Optional clip definitions; defaults to one `"idle"` clip covering all frames.
    #[serde(default)]
    pub clips: Vec<PixelGridClip>,
}

/// Parses `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` (with or without leading `#`) into RGBA8.
pub fn parse_hex_rgba(raw: &str) -> Result<[u8; 4], String> {
    let hex = raw.trim().trim_start_matches('#');
    if !hex.is_ascii() {
        return Err(format!("invalid hex color '{raw}'"));
    }
    let parse_nibble = |b: u8| -> Result<u8, String> {
        let v = (b as char)
            .to_digit(16)
            .ok_or_else(|| format!("invalid hex digit '{}' in '{raw}'", b as char))?
            as u8;
        Ok(v * 17)
    };
    let parse_byte = |s: &str| -> Result<u8, String> {
        u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex byte '{s}' in '{raw}'"))
    };
    match hex.len() {
        3 => {
            let b = hex.as_bytes();
            Ok([
                parse_nibble(b[0])?,
                parse_nibble(b[1])?,
                parse_nibble(b[2])?,
                255,
            ])
        }
        4 => {
            let b = hex.as_bytes();
            Ok([
                parse_nibble(b[0])?,
                parse_nibble(b[1])?,
                parse_nibble(b[2])?,
                parse_nibble(b[3])?,
            ])
        }
        6 => Ok([
            parse_byte(&hex[0..2])?,
            parse_byte(&hex[2..4])?,
            parse_byte(&hex[4..6])?,
            255,
        ]),
        8 => Ok([
            parse_byte(&hex[0..2])?,
            parse_byte(&hex[2..4])?,
            parse_byte(&hex[4..6])?,
            parse_byte(&hex[6..8])?,
        ]),
        _ => Err(format!(
            "invalid hex color '{raw}': expected #RGB, #RGBA, #RRGGBB, or #RRGGBBAA"
        )),
    }
}

fn expand_row(row: &str, mirror_x: bool, mirror_center_overlap: bool) -> Vec<char> {
    let mut chars: Vec<char> = row.chars().collect();
    if mirror_x && !chars.is_empty() {
        let skip = usize::from(mirror_center_overlap);
        let mirrored: Vec<char> = chars.iter().rev().skip(skip).copied().collect();
        chars.extend(mirrored);
    }
    chars
}

fn apply_auto_outline(src: &RgbaImage, outline_rgba: [u8; 4]) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = src.clone();
    let outline = Rgba(outline_rgba);
    for y in 0..h {
        for x in 0..w {
            if src.get_pixel(x, y)[3] >= 128 {
                continue;
            }
            let touches_opaque = (x > 0 && src.get_pixel(x - 1, y)[3] >= 128)
                || (x + 1 < w && src.get_pixel(x + 1, y)[3] >= 128)
                || (y > 0 && src.get_pixel(x, y - 1)[3] >= 128)
                || (y + 1 < h && src.get_pixel(x, y + 1)[3] >= 128);
            if touches_opaque {
                out.put_pixel(x, y, outline);
            }
        }
    }
    out
}

/// Renders all frames in a [`PixelGridRecipe`] into uniform RGBA8 canvases.
pub fn render_pixel_grid_frames(
    recipe: &PixelGridRecipe,
) -> Result<(Vec<RgbaImage>, [u32; 2]), CompileError> {
    if recipe.frames.is_empty() {
        return Err(CompileError::Json {
            path: recipe.id.clone(),
            message: "pixel_grid recipe requires at least one frame".into(),
        });
    }
    let mut clip_ids = HashSet::new();
    for clip in &recipe.clips {
        if !clip_ids.insert(&clip.id) {
            return Err(CompileError::Json {
                path: recipe.id.clone(),
                message: format!(
                    "duplicate clip id '{}', give each clip a unique id",
                    clip.id
                ),
            });
        }
        if clip.start_frame > clip.end_frame_incl || clip.end_frame_incl >= recipe.frames.len() {
            return Err(CompileError::Json {
                path: recipe.id.clone(),
                message: format!(
                    "clip '{}' needs 0 <= start_frame <= end_frame_incl < {}, got {}..={}",
                    clip.id,
                    recipe.frames.len(),
                    clip.start_frame,
                    clip.end_frame_incl
                ),
            });
        }
    }

    let mut palette_map: HashMap<char, [u8; 4]> = HashMap::new();
    palette_map.insert('.', [0, 0, 0, 0]);
    palette_map.insert(' ', [0, 0, 0, 0]);
    for (k, v) in &recipe.palette {
        let mut chars = k.chars();
        let Some(ch) = chars.next() else {
            return Err(CompileError::Json {
                path: recipe.id.clone(),
                message: "palette key cannot be empty".into(),
            });
        };
        if chars.next().is_some() {
            return Err(CompileError::Json {
                path: recipe.id.clone(),
                message: format!("palette key '{k}' must be a single character"),
            });
        }
        let rgba = parse_hex_rgba(v).map_err(|message| CompileError::Json {
            path: recipe.id.clone(),
            message,
        })?;
        palette_map.insert(ch, rgba);
    }

    let outline_rgba = match recipe.auto_outline.as_deref() {
        Some(hex) if !hex.trim().is_empty() => {
            Some(parse_hex_rgba(hex).map_err(|message| CompileError::Json {
                path: recipe.id.clone(),
                message,
            })?)
        }
        _ => None,
    };

    let mut expanded_frames: Vec<Vec<Vec<char>>> = Vec::with_capacity(recipe.frames.len());
    let mut max_w = 0usize;
    let mut max_h = 0usize;
    for (fi, frame_rows) in recipe.frames.iter().enumerate() {
        if frame_rows.is_empty() {
            return Err(CompileError::Json {
                path: recipe.id.clone(),
                message: format!("frame {fi} has zero rows"),
            });
        }
        let mut rows_chars = Vec::with_capacity(frame_rows.len());
        for row in frame_rows {
            let expanded = expand_row(row, recipe.mirror_x, recipe.mirror_center_overlap);
            max_w = max_w.max(expanded.len());
            rows_chars.push(expanded);
        }
        max_h = max_h.max(rows_chars.len());
        expanded_frames.push(rows_chars);
    }

    if max_w == 0 || max_h == 0 || max_w > 256 || max_h > 256 {
        return Err(CompileError::Json {
            path: recipe.id.clone(),
            message: format!("pixel_grid dimensions {max_w}x{max_h} must be within 1..=256 pixels"),
        });
    }

    let outline_pad = u32::from(outline_rgba.is_some());
    let margin = recipe.padding.min(16) + outline_pad;
    let out_w = max_w as u32 + margin * 2;
    let out_h = max_h as u32 + margin * 2;

    let mut out_frames = Vec::with_capacity(expanded_frames.len());
    for (fi, rows) in expanded_frames.into_iter().enumerate() {
        let mut img = RgbaImage::from_pixel(out_w, out_h, Rgba([0, 0, 0, 0]));
        let row_h = rows.len();
        let y_offset = margin + (max_h - row_h) as u32; // bottom-aligned baseline
        for (ry, row) in rows.into_iter().enumerate() {
            let x_offset = margin + ((max_w - row.len()) / 2) as u32;
            for (rx, ch) in row.into_iter().enumerate() {
                let Some(&rgba) = palette_map.get(&ch) else {
                    return Err(CompileError::Json {
                        path: recipe.id.clone(),
                        message: format!(
                            "unknown palette char '{ch}' at frame {fi}, row {ry}, col {rx}"
                        ),
                    });
                };
                if rgba[3] > 0 {
                    img.put_pixel(x_offset + rx as u32, y_offset + ry as u32, Rgba(rgba));
                }
            }
        }
        if let Some(outline) = outline_rgba {
            img = apply_auto_outline(&img, outline);
        }
        out_frames.push(img);
    }

    Ok((out_frames, [out_w, out_h]))
}

fn resolve_pixel_grid_clip_ranges(
    recipe: &PixelGridRecipe,
    frame_count: usize,
) -> Vec<ActionClipRange> {
    let default_fps = if recipe.fps.is_finite() && recipe.fps > 0.0 {
        recipe.fps
    } else {
        6.0
    };
    if recipe.clips.is_empty() {
        vec![ActionClipRange {
            id: "idle".into(),
            start_frame: 0,
            end_frame_incl: frame_count.saturating_sub(1),
            fps: default_fps,
            looped: true,
        }]
    } else {
        recipe
            .clips
            .iter()
            .map(|c| ActionClipRange {
                id: c.id.clone(),
                start_frame: c.start_frame,
                end_frame_incl: c.end_frame_incl,
                looped: c.looped,
                fps: if c.fps.is_finite() && c.fps > 0.0 {
                    c.fps
                } else {
                    default_fps
                },
            })
            .collect()
    }
}

/// Compiles a [`PixelGridRecipe`] directly into a Voxlet Asset Pack + optional showcase `scene.json`.
pub fn craft_pixel_grid_to_pack(
    recipe: &PixelGridRecipe,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
) -> Result<DissectSpriteReport, CompileError> {
    let (frames, frame_size) = render_pixel_grid_frames(recipe)?;
    let clip_ranges = resolve_pixel_grid_clip_ranges(recipe, frames.len());

    write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &recipe.id,
            norm_frames: &frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: recipe.world_height_voxels,
            detected_bg_rgb: None,
            indexed_delta: recipe.indexed_delta,
        },
        out_pack_dir,
        out_scene_dir,
    )
}

/// Compiles a [`PixelGridRecipe`] directly into a compressed `.vxc` binary bundle purely in memory
/// (zero disk I/O, zero `std::env::temp_dir()`, safe in Android/iOS sandboxes and `wasm32`).
pub fn craft_pixel_grid_to_vxc(
    recipe: &PixelGridRecipe,
) -> Result<(Vec<u8>, DissectSpriteReport), CompileError> {
    let (frames, frame_size) = render_pixel_grid_frames(recipe)?;
    let clip_ranges = resolve_pixel_grid_clip_ranges(recipe, frames.len());
    let (bundle, rep) = build_dissected_world_bundle(&PackWriteParams {
        id: &recipe.id,
        norm_frames: &frames,
        frame_size,
        clip_ranges: &clip_ranges,
        world_height_voxels: recipe.world_height_voxels,
        detected_bg_rgb: None,
        indexed_delta: recipe.indexed_delta,
    });
    let bytes = bundle.encode_vxc().map_err(|e| CompileError::Io {
        path: recipe.id.clone(),
        message: e.to_string(),
    })?;
    Ok((bytes, rep))
}

/// Loads a [`PixelGridRecipe`] JSON file from disk.
pub fn load_pixel_grid_recipe(path: &Path) -> Result<PixelGridRecipe, CompileError> {
    let raw = fs::read_to_string(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    serde_json::from_str(&raw).map_err(|e| CompileError::Json {
        path: path.display().to_string(),
        message: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{VoxletLimits, VoxletWorldBundle};

    #[test]
    fn explicit_one_shot_holds_its_own_end_frame_and_defaults_still_loop() {
        use voxlet_format::LoopMode;
        let mut recipe: PixelGridRecipe = serde_json::from_value(serde_json::json!({
            "palette":{"L":"#fed"}, "frames":[["."],["L"],["."],["L"],["."]],
            "clips":[
                {"id":"start","start_frame":1,"end_frame_incl":3,"fps":10,"looped":false},
                {"id":"repeat","start_frame":1,"end_frame_incl":3}
            ]
        }))
        .unwrap();
        let (bytes, _) = craft_pixel_grid_to_vxc(&recipe).unwrap();
        let world = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
        let clips = &world.rigs[0].clips;
        assert_eq!(clips[0].mode, LoopMode::Once);
        assert_eq!(clips[0].duration_ms, 300);
        assert_eq!(clips[1].mode, LoopMode::Loop);
        for (clip, expected) in clips.iter().zip([[1, 2, 3, 3], [1, 2, 3, 1]]) {
            let indices: Vec<_> = clip.tracks[0]
                .keyframes
                .iter()
                .map(|k| k.frame_index)
                .collect();
            assert_eq!(indices, expected);
        }
        for end in [0, 5] {
            recipe.clips[0].end_frame_incl = end;
            assert!(craft_pixel_grid_to_vxc(&recipe)
                .unwrap_err()
                .to_string()
                .contains("clip 'start'"));
        }
    }

    #[test]
    fn duplicate_clip_ids_cannot_shadow_another_action() {
        let recipe: PixelGridRecipe = serde_json::from_value(serde_json::json!({
            "palette":{"x":"#fff"}, "frames":[["x"],["."]],
            "clips":[
                {"id":"flash","start_frame":0,"end_frame_incl":0},
                {"id":"flash","start_frame":1,"end_frame_incl":1,"looped":false}
            ]
        }))
        .unwrap();
        assert!(craft_pixel_grid_to_vxc(&recipe)
            .unwrap_err()
            .to_string()
            .contains("duplicate clip id 'flash'"));
    }

    #[test]
    fn invalid_multibyte_color_is_a_recoverable_recipe_error() {
        assert!(parse_hex_rgba("a你bc").is_err());
    }

    #[test]
    fn craft_pixel_grid_mirror_outline_and_vxc_roundtrip() {
        let recipe: PixelGridRecipe = serde_json::from_value(serde_json::json!({
            "id": "mint_slime",
            "world_height_voxels": 18.0,
            "fps": 6.0,
            "mirror_x": true,
            "auto_outline": "#18202c",
            "padding": 1,
            "palette": {
                "B": "#5eead4",
                "D": "#2dd4bf",
                "E": "#134e4a"
            },
            "frames": [
                [
                    "..BB",
                    ".BBB",
                    "BBEB",
                    "BBBB",
                    "DDDD"
                ],
                [
                    "....",
                    ".BBB",
                    "BBEB",
                    "BBBB",
                    "DDDD"
                ]
            ]
        }))
        .unwrap();

        let (vxc_bytes, rep) = craft_pixel_grid_to_vxc(&recipe).unwrap();
        assert_eq!(rep.frame_count, 2);
        // 4-col half mirrored = 8px wide + 2*(1 pad + 1 outline) = 12px wide; 5px + 4 = 9px tall
        assert_eq!(rep.frame_size, [12, 9]);
        assert_eq!(rep.clip_ids, vec!["idle"]);

        let decoded = VoxletWorldBundle::decode_vxc(&vxc_bytes, &VoxletLimits::default()).unwrap();
        assert_eq!(decoded.actors[0].id, "hero_sprite");
        assert_eq!(decoded.camera_presets[0].id, "sprite_overview");
        assert_eq!(decoded.cards.len(), 1);
        assert_eq!(decoded.cards[0].frame_count(), 2);
        assert!(!decoded.cards[0].indexed_delta_frames.is_empty());

        let f0 = decoded.cards[0].decode_true_color_frame_rgba(0).unwrap();
        let img = RgbaImage::from_raw(12, 9, f0).unwrap();
        // Border padding stays strictly transparent (zero clipping!)
        for x in 0..12 {
            assert_eq!(img.get_pixel(x, 0)[3], 0);
            assert_eq!(img.get_pixel(x, 8)[3], 0);
        }
        // Auto-outline pixel right above the body at (4, 1) must be #18202c
        assert_eq!(img.get_pixel(4, 1).0, [0x18, 0x20, 0x2c, 255]);
        // Mirrored right eye matches left eye symmetrically
        assert_eq!(img.get_pixel(4, 4).0, [0x13, 0x4e, 0x4a, 255]);
        assert_eq!(img.get_pixel(7, 4).0, [0x13, 0x4e, 0x4a, 255]);
    }

    #[test]
    fn pixel_grid_keeps_alpha_in_exact_index_slots() {
        let recipe: PixelGridRecipe = serde_json::from_value(serde_json::json!({
            "padding":0, "palette": {"a":"#f3204501","b":"#f320457f","c":"#f32045fe"},
            "frames":[[".abc"],["c.ba"]]
        }))
        .unwrap();
        let (bytes, _) = craft_pixel_grid_to_vxc(&recipe).unwrap();
        let decoded = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
        let card = &decoded.cards[0];
        assert!(card.is_indexed_palette());
        let (source, _) = render_pixel_grid_frames(&recipe).unwrap();
        for (frame, expected) in source.iter().enumerate() {
            assert_eq!(
                &card.decode_true_color_frame_rgba(frame).unwrap(),
                expected.as_raw()
            );
        }
    }

    #[test]
    fn pixel_grid_rejects_unknown_palette_char() {
        let recipe: PixelGridRecipe = serde_json::from_value(serde_json::json!({
            "id": "bad_grid",
            "palette": { "A": "#ff0000" },
            "frames": [["A?"]]
        }))
        .unwrap();
        let err = render_pixel_grid_frames(&recipe).unwrap_err();
        assert!(err.to_string().contains("unknown palette char '?'"));
    }
}
