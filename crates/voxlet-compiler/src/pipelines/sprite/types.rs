use std::path::PathBuf;

use crate::pipelines::pixelize::PixelizeConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpriteAlignMode {
    /// Picks `Union` when frames came from a manifest and share identical dimensions, else `PerFrame`.
    #[default]
    Auto,
    /// Head-band horizontal COM + shared bottom baseline per frame (ideal for unaligned sheets / `--auto-slice`).
    PerFrame,
    /// Single union bbox across all frames (preserves vertical jumping/floating/bouncing motion).
    Union,
}

#[derive(Debug, Clone)]
pub struct DissectClipSpec {
    pub id: String,
    pub start_frame: usize,
    pub end_frame_incl: usize,
}

#[derive(Debug, Clone)]
pub struct DissectSpriteOptions {
    pub id: String,
    pub grid: Option<(u32, u32)>,
    pub auto_slice: bool,
    pub target_height: u32,
    pub clips: Vec<DissectClipSpec>,
    pub fps: f32,
    pub output_fps: Option<f32>,
    pub bg_tolerance: f32,
    pub world_height_voxels: f32,
    pub max_frames_per_action: Option<usize>,
    pub stride: usize,
    pub align: SpriteAlignMode,
    pub manifest_path: Option<PathBuf>,
    pub pixelize: Option<PixelizeConfig>,
    /// Optional canonical anchor image (or `.vxasset`) from which to extract a locked Oklab palette.
    pub palette_ref: Option<PathBuf>,
    /// Optional explicit toggle for v3 256-color Indexed-Delta encoding.
    pub indexed_delta: Option<bool>,
    pub matting_cmd: Option<String>,
    pub export_normal_map: bool,
}

impl Default for DissectSpriteOptions {
    fn default() -> Self {
        Self {
            id: "sprite".into(),
            grid: None,
            auto_slice: false,
            target_height: 128,
            clips: Vec::new(),
            fps: 6.0,
            output_fps: None,
            bg_tolerance: 38.0,
            world_height_voxels: 24.0,
            max_frames_per_action: None,
            stride: 1,
            align: SpriteAlignMode::Auto,
            manifest_path: None,
            pixelize: None,
            palette_ref: None,
            indexed_delta: None,
            matting_cmd: None,
            export_normal_map: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpriteActionInput {
    pub clip_id: String,
    /// Single spritesheet path OR N individual frame image paths.
    pub sources: Vec<PathBuf>,
    /// Optional explicit JSON manifest. When `None` and `sources.len() == 1`, auto-checks sibling `<stem>.json`.
    pub manifest_path: Option<PathBuf>,
    pub grid: Option<(u32, u32)>,
    pub fps: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct DissectActionsOptions {
    pub id: String,
    pub actions: Vec<SpriteActionInput>,
    pub target_height: u32,
    pub world_height_voxels: f32,
    pub default_fps: f32,
    pub output_fps: Option<f32>,
    pub max_frames_per_action: Option<usize>,
    pub stride: usize,
    pub bg_tolerance: f32,
    pub align: SpriteAlignMode,
    pub pixelize: Option<PixelizeConfig>,
    /// Optional canonical anchor image (or `.vxasset`) from which to extract a locked Oklab palette.
    pub palette_ref: Option<PathBuf>,
    /// Optional explicit toggle for v3 256-color Indexed-Delta encoding.
    pub indexed_delta: Option<bool>,
    pub matting_cmd: Option<String>,
}

impl Default for DissectActionsOptions {
    fn default() -> Self {
        Self {
            id: "sprite".into(),
            actions: Vec::new(),
            target_height: 128,
            world_height_voxels: 24.0,
            default_fps: 6.0,
            output_fps: None,
            max_frames_per_action: None,
            stride: 1,
            bg_tolerance: 38.0,
            align: SpriteAlignMode::Auto,
            pixelize: None,
            palette_ref: None,
            indexed_delta: None,
            matting_cmd: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DissectSpriteReport {
    pub frame_count: usize,
    pub frame_size: [u32; 2],
    pub detected_bg_rgb: Option<[u8; 3]>,
    pub clip_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LayerSpec {
    pub name: String,
    pub image_path: String,
    pub y_depth: f32,
    pub z_base: f32,
    pub height_voxels: f32,
    pub roll_sway_rad: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpriteManifestLayout {
    Grid {
        columns: u32,
        rows: u32,
        frame_count: usize,
        frame_width: Option<u32>,
        frame_height: Option<u32>,
    },
    Rects(Vec<FrameRect>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSpriteManifest {
    pub layout: SpriteManifestLayout,
    pub fps: Option<f32>,
}

#[derive(Debug, Clone)]
pub(crate) struct ActionClipRange {
    pub(crate) id: String,
    pub(crate) looped: bool,
    pub(crate) start_frame: usize,
    pub(crate) end_frame_incl: usize,
    pub(crate) fps: f32,
}
