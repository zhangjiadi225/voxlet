//! Attach only images produced by the dispatched query. A path supplied by
//! an MCP client cannot select an arbitrary file on disk.

use super::super::{tool_png_ok, tool_text_ok};
use crate::commands::render_qa::draw_compact_label;
use image::{
    codecs::png::PngEncoder, imageops, ExtendedColorType, ImageEncoder, ImageFormat, Rgba,
    RgbaImage,
};
use serde_json::{json, Value};
use std::{io::Read, path::Path};
use voxlet_authoring::repository::ImageProof;
use voxlet_compiler::media::storage;
use voxlet_format::{fnv1a_64, VoxletLimits};

pub(super) struct Selection<'a> {
    index: Option<usize>,
    revision: Option<&'a str>,
    artifact: Option<&'a str>,
    image_id: Option<&'a str>,
}

impl<'a> Selection<'a> {
    pub(super) fn parse(args: &'a Value, op: &str, edit: bool) -> Result<Option<Self>, String> {
        let string = |key: &str| {
            args.get(key)
                .map(|v| {
                    v.as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| format!("expected a nonempty {key}"))
                })
                .transpose()
        };
        let index = args
            .get("image_index")
            .map(|v| {
                v.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or("image_index must be a nonnegative integer")
            })
            .transpose()?;
        let selection = Self {
            index,
            revision: string("expected_revision")?,
            artifact: string("expected_artifact")?,
            image_id: string("expected_image_id")?,
        };
        if edit
            || !matches!(
                op,
                "render" | "scene_render" | "regions" | "probe_region" | "preview_cpu"
            )
        {
            if selection.original_requested() || selection.revision.is_some() {
                return Err("image selection requires a render or map query".into());
            }
            return Ok(None);
        }
        if selection.revision.is_some() && op != "render" {
            return Err("expected_revision applies to entity render".into());
        }
        Ok(Some(selection))
    }

    fn original_requested(&self) -> bool {
        self.index.is_some() || self.artifact.is_some() || self.image_id.is_some()
    }

    pub(super) fn attach(
        &self,
        path: &Path,
        op: &str,
        mut payload: Value,
    ) -> Result<Value, String> {
        let root = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(Path::new("."))
        };
        if self.revision.is_some_and(|r| payload["revision"] != r) {
            return Err("stale image evidence: entity revision changed".into());
        }
        let index = self.index.unwrap_or(0);
        let (proof, count) = if op == "render" {
            let frames = payload["frames"]
                .as_array()
                .ok_or("missing render frames")?;
            if frames.len() > 1 && !self.original_requested() {
                let (png, metadata) = contact_sheet(root, frames)?;
                payload["attachment"] = metadata;
                return Ok(tool_png_ok(payload, &png));
            }
            if frames.len() > 1 && self.index.is_none() {
                return Err("provide image_index when checking a specific frame's identity".into());
            }
            (frames.get(index).map(|f| &f["image"]), frames.len())
        } else {
            if matches!(op, "regions" | "probe_region")
                && payload.get("image").is_none()
                && !self.original_requested()
            {
                return Ok(tool_text_ok(payload));
            }
            let proof = match index {
                0 => payload.get("image"),
                1 if op == "scene_render" => payload.get("reference"),
                _ => None,
            };
            (
                proof,
                1 + usize::from(op == "scene_render" && payload.get("reference").is_some()),
            )
        };
        let proof =
            proof.ok_or_else(|| format!("image_index {index} unavailable for {count} images"))?;
        if self.artifact.is_some_and(|a| proof["artifact"] != a)
            || self.image_id.is_some_and(|id| proof["image_id"] != id)
        {
            return Err(format!(
                "stale image evidence at image_index {index}: artifact or image ID changed"
            ));
        }
        let png = read_proof(root, proof)
            .map_err(|e| format!("missing image at image_index {index}: {e}"))?;
        payload["attachment"] = json!({
            "kind":"original","index":index,"count":count,"omitted":count-1,
            "artifact":proof["artifact"],"image_id":proof["image_id"]
        });
        Ok(tool_png_ok(payload, &png))
    }
}

fn read_proof(root: &Path, value: &Value) -> Result<Vec<u8>, String> {
    let proof: ImageProof = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    if proof.path
        != ImageProof::file_path(&proof.artifact, &proof.image_id, proof.capture.as_ref())?
    {
        return Err("capture path mismatch".into());
    }
    let file = storage::local_path(root, &proof.path).map_err(|e| e.to_string())?;
    // A proof can be replaced on disk between rendering and attachment.
    // Bound reads before trusting either its file size or its PNG header.
    let limit = VoxletLimits::default().max_uncompressed_bytes;
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || proof.image_id != format!("{:016x}", fnv1a_64(&bytes))
    {
        return Err("PNG differs from its recorded image ID".into());
    }
    Ok(bytes)
}

fn contact_sheet(root: &Path, frames: &[Value]) -> Result<(Vec<u8>, Value), String> {
    // Same sampling and size budget as video QA. Keep just one source
    // image in memory at a time. Labels sit outside the artwork.
    let n = frames.len().min(8);
    let columns = n.min(4) as u32;
    let (w, h) = (320u32, 200u32);
    let mut sheet = RgbaImage::from_pixel(
        columns * w,
        (n as u32).div_ceil(columns) * h,
        Rgba([17, 22, 32, 255]),
    );
    let mut tiles = Vec::with_capacity(n);
    let mut missing = 0;
    for i in 0..n {
        let index = i * (frames.len() - 1) / (n - 1);
        let frame = &frames[index];
        let proof = &frame["image"];
        let x = i as u32 % columns * w;
        let y = i as u32 / columns * h;
        let mut tile = json!({"index":index,"rep":frame["rep"],"time_ms":frame["time_ms"],
            "view_rad":[frame["yaw"],frame["pitch"]],"actual_clip":frame["actual_clip"],
            "artifact":proof["artifact"],"image_id":proof["image_id"]});
        let thumbnail = read_proof(root, proof).and_then(|png| {
            image::load_from_memory_with_format(&png, ImageFormat::Png)
                .map(|image| image.thumbnail(w, h - 20).into_rgba8())
                .map_err(|e| e.to_string())
        });
        let label = match thumbnail {
            Ok(image) => {
                imageops::replace(
                    &mut sheet,
                    &image,
                    (x + (w - image.width()) / 2).into(),
                    (y + (h - 20 - image.height()) / 2).into(),
                );
                tile["status"] = json!("attached");
                let degrees = |field: &str| frame[field].as_f64().unwrap_or_default().to_degrees();
                format!(
                    "{index}  {}MS  Y{:.1} P{:.1}",
                    frame["time_ms"],
                    degrees("yaw"),
                    degrees("pitch")
                )
            }
            Err(error) => {
                missing += 1;
                tile["status"] = json!("missing");
                tile["error"] = json!(error);
                format!("{index}  MISSING")
            }
        };
        draw_compact_label(
            &mut sheet,
            (x, y, x + w, y + h),
            x as i32 + 4,
            (y + h) as i32 - 16,
            &label,
            [244, 240, 224],
        );
        tiles.push(tile);
    }
    if missing == n {
        return Err("all selected render images are missing or changed".into());
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            sheet.as_raw(),
            sheet.width(),
            sheet.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    let metadata = json!({"kind":"contact_sheet","columns":columns,"count":frames.len(),
        "selection":"Evenly spaced in frames order. Set image_index to fetch any original PNG.",
        "omitted":frames.len()-n,"missing":missing,"tiles":tiles,"image_id":format!("{:016x}",fnv1a_64(&png))});
    Ok((png, metadata))
}

#[cfg(test)]
mod tests;
