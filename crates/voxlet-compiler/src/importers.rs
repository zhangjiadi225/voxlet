//! Pure-Rust MagicaVoxel `.vox` binary codec (parser + encoder) & PNG 2.5D pixel-card codec.

use std::io::Cursor;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use thiserror::Error;
use voxlet_format::{
    CardFacing, MaterialKind, MaterialPalette, MaterialSlot, PixelCardAsset, VoxelBrickAsset,
    VoxelBrickFrame,
};

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("invalid MagicaVoxel .vox header")]
    InvalidVoxHeader,
    #[error("malformed .vox chunk at byte {0}")]
    MalformedVoxChunk(usize),
    #[error("image codec error: {0}")]
    Image(String),
}

/// Parses a standard MagicaVoxel `.vox` (v150/v200) binary file into a `VoxelBrickAsset`
/// and optionally extracts its embedded 256-color `RGBA` chunk into `palette`.
pub fn parse_magicavoxel_vox(
    bytes: &[u8],
    asset_id: impl Into<String>,
    pivot: [f32; 3],
    mut out_palette: Option<&mut MaterialPalette>,
) -> Result<VoxelBrickAsset, ImportError> {
    if bytes.len() < 20 || &bytes[0..4] != b"VOX " {
        return Err(ImportError::InvalidVoxHeader);
    }
    let mut cursor = 20usize;
    let mut size_xyz = [16u16, 16u16, 16u16];
    let mut frames: Vec<VoxelBrickFrame> = Vec::new();

    while cursor + 12 <= bytes.len() {
        let tag = &bytes[cursor..cursor + 4];
        let content_len =
            u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap()) as usize;
        cursor += 12;
        if cursor + content_len > bytes.len() {
            return Err(ImportError::MalformedVoxChunk(cursor));
        }
        let content = &bytes[cursor..cursor + content_len];

        if tag == b"SIZE" && content.len() >= 12 {
            let sx = u32::from_le_bytes(content[0..4].try_into().unwrap()).clamp(1, 512) as u16;
            let sy = u32::from_le_bytes(content[4..8].try_into().unwrap()).clamp(1, 512) as u16;
            let sz = u32::from_le_bytes(content[8..12].try_into().unwrap()).clamp(1, 512) as u16;
            size_xyz = [sx, sy, sz];
        } else if tag == b"XYZI" && content.len() >= 4 {
            let num_voxels = u32::from_le_bytes(content[0..4].try_into().unwrap()) as usize;
            let [w, d, h] = [
                size_xyz[0] as usize,
                size_xyz[1] as usize,
                size_xyz[2] as usize,
            ];
            let mut vol = vec![0u8; w * d * h];
            let mut v_cur = 4usize;
            for _ in 0..num_voxels {
                if v_cur + 4 > content.len() {
                    break;
                }
                let x = content[v_cur] as usize;
                let y = content[v_cur + 1] as usize;
                let z = content[v_cur + 2] as usize;
                let col_idx = content[v_cur + 3];
                v_cur += 4;
                if x < w && y < d && z < h {
                    vol[(z * d + y) * w + x] = col_idx;
                }
            }
            frames.push(VoxelBrickFrame {
                name: format!("f{}", frames.len()),
                voxels: vol,
                sparse_surface: None,
            });
        } else if tag == b"RGBA" && content.len() >= 1020 {
            if let Some(pal) = out_palette.as_deref_mut() {
                for i in 0..255usize {
                    let off = i * 4;
                    let rgba = [
                        content[off],
                        content[off + 1],
                        content[off + 2],
                        content[off + 3],
                    ];
                    if rgba[3] > 0 {
                        pal.set_slot(
                            (i + 1) as u8,
                            MaterialSlot {
                                albedo_rgba: rgba,
                                night_rgba: rgba,
                                emissive: 0,
                                roughness: 200,
                                wind_weight: 0,
                                kind: MaterialKind::Solid,
                            },
                        );
                    }
                }
            }
        }

        cursor += content_len;
    }

    if frames.is_empty() {
        let len = (size_xyz[0] as usize) * (size_xyz[1] as usize) * (size_xyz[2] as usize);
        frames.push(VoxelBrickFrame {
            name: "f0".into(),
            voxels: vec![0u8; len],
            sparse_surface: None,
        });
    }

    Ok(VoxelBrickAsset {
        id: asset_id.into(),
        dims: size_xyz,
        pivot,
        frames,
    })
}

/// Encodes a `VoxelBrickAsset` (with optional 256-slot `MaterialPalette`) into standard MagicaVoxel `.vox` v150 binary format.
pub fn encode_magicavoxel_vox(
    brick: &VoxelBrickAsset,
    palette: Option<&MaterialPalette>,
) -> Vec<u8> {
    let [w, d, h] = [
        brick.dims[0] as usize,
        brick.dims[1] as usize,
        brick.dims[2] as usize,
    ];
    let mut children = Vec::new();

    if brick.frames.len() > 1 {
        children.extend_from_slice(b"PACK");
        children.extend_from_slice(&4u32.to_le_bytes());
        children.extend_from_slice(&0u32.to_le_bytes());
        children.extend_from_slice(&(brick.frames.len() as u32).to_le_bytes());
    }

    for frame in &brick.frames {
        children.extend_from_slice(b"SIZE");
        children.extend_from_slice(&12u32.to_le_bytes());
        children.extend_from_slice(&0u32.to_le_bytes());
        children.extend_from_slice(&(w as u32).to_le_bytes());
        children.extend_from_slice(&(d as u32).to_le_bytes());
        children.extend_from_slice(&(h as u32).to_le_bytes());

        let mut xyzi = Vec::new();
        for z in 0..h.min(256) {
            for y in 0..d.min(256) {
                for x in 0..w.min(256) {
                    let idx = (z * d + y) * w + x;
                    let mat = frame.voxels.get(idx).copied().unwrap_or(0);
                    if mat != 0 {
                        xyzi.push([x as u8, y as u8, z as u8, mat]);
                    }
                }
            }
        }

        let content_len = 4 + (xyzi.len() as u32) * 4;
        children.extend_from_slice(b"XYZI");
        children.extend_from_slice(&content_len.to_le_bytes());
        children.extend_from_slice(&0u32.to_le_bytes());
        children.extend_from_slice(&(xyzi.len() as u32).to_le_bytes());
        for entry in xyzi {
            children.extend_from_slice(&entry);
        }
    }

    if let Some(pal) = palette {
        children.extend_from_slice(b"RGBA");
        children.extend_from_slice(&1024u32.to_le_bytes());
        children.extend_from_slice(&0u32.to_le_bytes());
        for slot_idx in 1..=255u8 {
            children.extend_from_slice(&pal.slot(slot_idx).albedo_rgba);
        }
        children.extend_from_slice(&[0u8; 4]);
    }

    let mut out = Vec::with_capacity(20 + children.len());
    out.extend_from_slice(b"VOX ");
    out.extend_from_slice(&150u32.to_le_bytes());
    out.extend_from_slice(b"MAIN");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(children.len() as u32).to_le_bytes());
    out.extend_from_slice(&children);
    out
}

/// Quantizes an RGBA PNG image onto the nearest active slots in `palette` to build a 2.5D `PixelCardAsset`.
pub fn import_png_as_pixel_card(
    png_bytes: &[u8],
    card_id: impl Into<String>,
    pivot_uv: [f32; 2],
    facing: CardFacing,
    palette: &MaterialPalette,
) -> Result<PixelCardAsset, ImportError> {
    let img = image::load_from_memory(png_bytes)
        .map_err(|e| ImportError::Image(e.to_string()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let mut indexed = vec![0u8; (w * h) as usize];

    for (idx, px) in img.pixels().enumerate() {
        if px[3] < 128 {
            indexed[idx] = 0;
            continue;
        }
        let mut best_slot = 1u8;
        let mut best_dist = i32::MAX;
        for (si, slot) in palette.slots.iter().enumerate().skip(1) {
            if slot.albedo_rgba[3] == 0 {
                continue;
            }
            let dr = px[0] as i32 - slot.albedo_rgba[0] as i32;
            let dg = px[1] as i32 - slot.albedo_rgba[1] as i32;
            let db = px[2] as i32 - slot.albedo_rgba[2] as i32;
            let dist = dr * dr + dg * dg + db * db;
            if dist < best_dist {
                best_dist = dist;
                best_slot = si as u8;
                if dist == 0 {
                    break;
                }
            }
        }
        indexed[idx] = best_slot;
    }

    Ok(PixelCardAsset {
        id: card_id.into(),
        width: w as u16,
        height: h as u16,
        pivot_uv,
        facing,
        frames: vec![indexed],
        rgba_frames: Vec::new(),
        card_palette: Vec::new(),
        indexed_delta_frames: Vec::new(),
    })
}

/// Imports one or more PNG/JPEG/WebP image frames losslessly into a true-color RGBA8 `PixelCardAsset`.
pub fn import_png_as_rgba_card(
    frames_bytes: &[&[u8]],
    card_id: impl Into<String>,
    pivot_uv: [f32; 2],
    facing: CardFacing,
) -> Result<PixelCardAsset, ImportError> {
    if frames_bytes.is_empty() {
        return Err(ImportError::Image("no image frames provided".into()));
    }
    let first = image::load_from_memory(frames_bytes[0])
        .map_err(|e| ImportError::Image(e.to_string()))?
        .to_rgba8();
    let (w, h) = first.dimensions();
    let mut rgba_frames = Vec::with_capacity(frames_bytes.len());
    rgba_frames.push(first.into_raw());

    for raw in &frames_bytes[1..] {
        let img = image::load_from_memory(raw)
            .map_err(|e| ImportError::Image(e.to_string()))?
            .to_rgba8();
        let resized = if img.dimensions() != (w, h) {
            image::imageops::resize(&img, w, h, image::imageops::FilterType::Nearest)
        } else {
            img
        };
        rgba_frames.push(resized.into_raw());
    }

    Ok(PixelCardAsset {
        id: card_id.into(),
        width: w as u16,
        height: h as u16,
        pivot_uv,
        facing,
        frames: Vec::new(),
        rgba_frames,
        card_palette: Vec::new(),
        indexed_delta_frames: Vec::new(),
    })
}

/// Slices a uniform `cols x rows` spritesheet into lossless RGBA8 raw frame buffers.
pub fn slice_rgba_spritesheet(
    sheet: &RgbaImage,
    cols: u32,
    rows: u32,
) -> Vec<RgbaImage> {
    let c = cols.max(1);
    let r = rows.max(1);
    let cw = (sheet.width() / c).max(1);
    let ch = (sheet.height() / r).max(1);
    let mut out = Vec::with_capacity((c * r) as usize);
    for ry in 0..r {
        for cx in 0..c {
            let view = image::imageops::crop_imm(sheet, cx * cw, ry * ch, cw, ch);
            out.push(view.to_image());
        }
    }
    out
}

/// Encodes frame 0 of a 2.5D `PixelCardAsset` as an RGBA8 `.png` sprite using `palette`.
pub fn encode_pixel_card_png(
    card: &PixelCardAsset,
    palette: &MaterialPalette,
) -> Result<Vec<u8>, ImportError> {
    let w = card.width as u32;
    let h = card.height as u32;
    let mut img = RgbaImage::new(w, h);
    if let Some(frame) = card.frames.first() {
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                let slot = frame.get(idx).copied().unwrap_or(0);
                let rgba = if slot == 0 {
                    [0, 0, 0, 0]
                } else {
                    palette.slot(slot).albedo_rgba
                };
                img.put_pixel(x, y, Rgba(rgba));
            }
        }
    }
    let mut buf = Cursor::new(Vec::new());
    PngEncoder::new(&mut buf)
        .write_image(img.as_raw(), w, h, ExtendedColorType::Rgba8)
        .map_err(|e| ImportError::Image(e.to_string()))?;
    Ok(buf.into_inner())
}
