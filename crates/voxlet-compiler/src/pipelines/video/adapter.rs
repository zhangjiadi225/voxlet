//! voxlet.video.adapter/1: a trusted host registers programs. Manifests supply data only.
//! Read f_%05d.png from frames_dir. Return one frame per requested stamp, with PNG
//! paths relative to output_dir. An alpha replaces coverage, a mask multiplies it.
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use image::{ColorType, GrayImage, ImageDecoder, Luma, RgbaImage};
use serde::{Deserialize, Serialize};
use voxlet_format::media::*;

use crate::media::storage::*;

pub const ADAPTER_PROTOCOL: &str = "voxlet.video.adapter/1";

#[derive(Debug, Serialize)]
pub struct AdapterRequest<'a> {
    pub protocol: &'static str,
    pub frames_dir: &'a Path,
    pub output_dir: &'a Path,
    pub canvas: [u32; 2],
    pub time_base: MediaTimeBase,
    pub frames: &'a [FrameStamp],
    pub shot: &'a ShotSpec,
    pub target: &'a AnnotationTarget,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AdapterResult {
    pub protocol: String,
    pub adapter_version: String,
    pub frames: Vec<AdapterFrame>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AdapterFrame {
    pub frame_id: u32,
    pub mask: Option<String>,
    pub alpha: Option<String>,
    pub foreground: Option<String>,
    pub emission: Option<String>,
    pub background: Option<String>,
    pub visibility: Visibility,
    pub confidence: f32,
}

pub trait VideoAdapter {
    fn id(&self) -> &str;
    fn run(&self, request: &AdapterRequest<'_>) -> io::Result<AdapterResult>;
}

/// Construct only from the host's trusted adapter configuration. Deliberately not
/// deserializable from project, annotation or pipeline job JSON.
#[derive(Clone, Debug)]
pub struct VideoAdapterSpec {
    pub id: String,
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl VideoAdapter for VideoAdapterSpec {
    fn id(&self) -> &str {
        &self.id
    }

    fn run(&self, request: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        let req = request.output_dir.join("req.json");
        let res = request.output_dir.join("res.json");
        write_json(&req, request)?;
        let output = Command::new(&self.program)
            .args(&self.args)
            .arg("--request")
            .arg(req)
            .arg("--result")
            .arg(res)
            .output()?;
        if !output.status.success() {
            return Err(invalid(format!(
                "adapter {} failed: {}",
                self.id,
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        read_json(&local_path(request.output_dir, "res.json")?)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BuiltinLumaMatteAdapter;

#[derive(Clone, Copy, Debug, Default)]
pub struct BuiltinBoxGrabAdapter;

fn builtin(req: &AdapterRequest<'_>, box_grab: bool) -> io::Result<AdapterResult> {
    let [w, h] = req.canvas;
    let mut frames = Vec::new();
    for stamp in req.frames {
        let id = stamp.frame_id;
        let mask =
            if box_grab {
                let [x, y, width, height] = req
                    .target
                    .prompts
                    .iter()
                    .filter(|p| p.bbox_xywh.is_some())
                    .min_by_key(|p| p.frame.abs_diff(id))
                    .and_then(|p| p.bbox_xywh)
                    .ok_or_else(|| invalid("box grab needs a prompt box in this shot"))?;
                let mut mask = GrayImage::new(w, h);
                for row in y..y + height {
                    for col in x..x + width {
                        mask.put_pixel(col, row, Luma([255]));
                    }
                }
                mask
            } else {
                let img = load_rgba8(&req.frames_dir.join(format!("f_{id:05}.png")))?;
                GrayImage::from_fn(w, h, |x, y| {
                    let p = img.get_pixel(x, y);
                    Luma([
                        ((54 * p[0] as u32 + 183 * p[1] as u32 + 19 * p[2] as u32 + 128) >> 8)
                            as u8,
                    ])
                })
            };
        let path = format!("mask_{id:05}.png");
        save_alpha8(&req.output_dir.join(&path), &mask)?;
        frames.push(AdapterFrame {
            frame_id: id,
            mask: Some(path),
            alpha: None,
            foreground: None,
            emission: None,
            background: None,
            visibility: Visibility::Visible,
            confidence: 1.0,
        });
    }
    Ok(AdapterResult {
        protocol: ADAPTER_PROTOCOL.into(),
        adapter_version: "1".into(),
        frames,
    })
}

impl VideoAdapter for BuiltinLumaMatteAdapter {
    fn id(&self) -> &str {
        "builtin_luma"
    }
    fn run(&self, req: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        builtin(req, false)
    }
}
impl VideoAdapter for BuiltinBoxGrabAdapter {
    fn id(&self) -> &str {
        "builtin_box"
    }
    fn run(&self, req: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        builtin(req, true)
    }
}

pub(crate) fn run_checked(
    adapter: &dyn VideoAdapter,
    req: &AdapterRequest<'_>,
) -> io::Result<AdapterResult> {
    check_id(adapter.id())?;
    for stamp in req.frames {
        check_image(
            &local_path(req.frames_dir, &format!("f_{:05}.png", stamp.frame_id))?,
            req.canvas,
        )?;
    }
    let mut result = adapter.run(req)?;
    if result.protocol != ADAPTER_PROTOCOL
        || result.adapter_version.trim().is_empty()
        || result.frames.len() != req.frames.len()
    {
        return Err(invalid("invalid adapter protocol, version or frame count"));
    }
    result.frames.sort_by_key(|f| f.frame_id);
    for (f, stamp) in result.frames.iter().zip(req.frames) {
        if f.frame_id != stamp.frame_id || !(0.0..=1.0).contains(&f.confidence) {
            return Err(invalid("invalid adapter frame id or confidence"));
        }
        if f.visibility != Visibility::Occluded
            && f.alpha.is_none()
            && f.mask.is_none()
            && f.foreground.is_none()
            && !(req.target.kind == LayerKind::Background && f.background.is_some())
        {
            return Err(invalid(format!(
                "missing matte or foreground for frame {}",
                f.frame_id
            )));
        }
        for (channel, matte) in [
            (&f.alpha, true),
            (&f.mask, true),
            (&f.foreground, false),
            (&f.emission, false),
            (&f.background, false),
        ] {
            let Some(rel) = channel else {
                continue;
            };
            let path = local_path(req.output_dir, rel)?;
            let reader = image::ImageReader::open(&path)?.with_guessed_format()?;
            if reader.format() != Some(image::ImageFormat::Png) {
                return Err(invalid(format!("expected lossless PNG output: {rel}")));
            }
            let decoder = reader.into_decoder().map_err(io::Error::other)?;
            let format_ok = if matte {
                decoder.color_type() == ColorType::L8
            } else {
                matches!(decoder.color_type(), ColorType::Rgb8 | ColorType::Rgba8)
            };
            if decoder.dimensions() != req.canvas.into() || !format_ok {
                return Err(invalid(format!(
                    "invalid adapter dimensions or channel format: {rel}"
                )));
            }
        }
    }
    Ok(result)
}

pub(crate) fn rgba_output(root: &Path, rel: Option<&String>) -> io::Result<Option<RgbaImage>> {
    rel.map(|p| load_rgba8(&local_path(root, p)?)).transpose()
}

pub(crate) fn apply_matte(
    req: &AdapterRequest<'_>,
    frame: &AdapterFrame,
    mut source: RgbaImage,
) -> io::Result<Option<RgbaImage>> {
    if frame.visibility == Visibility::Occluded {
        return Ok(None);
    }
    let color = if req.target.kind == LayerKind::Background {
        frame.background.as_ref().or(frame.foreground.as_ref())
    } else {
        frame.foreground.as_ref()
    };
    if let Some(img) = rgba_output(req.output_dir, color)? {
        source = img;
    }
    for (channel, replace) in [(&frame.alpha, true), (&frame.mask, false)] {
        if let Some(rel) = channel {
            let matte = load_alpha8(&local_path(req.output_dir, rel)?)?;
            for (p, a) in source.pixels_mut().zip(matte.pixels()) {
                p[3] = if replace {
                    a[0]
                } else {
                    ((u16::from(p[3]) * u16::from(a[0]) + 127) / 255) as u8
                };
            }
        }
    }
    Ok(Some(source))
}
