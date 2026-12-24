//! Pure-Rust MagicaVoxel `.vox` binary parser & PNG sprite-strip / pixel-card importer.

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
    #[error("image decode error: {0}")]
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
    // Skip `VOX ` (4B) + version (4B) + `MAIN` (4B) + main_content_bytes (4B) + main_children_bytes (4B)
    let mut cursor = 20usize;
    let mut size_xyz = [16u16, 16u16, 16u16];
    let mut frames: Vec<VoxelBrickFrame> = Vec::new();

    while cursor + 12 <= bytes.len() {
        let tag = &bytes[cursor..cursor + 4];
        let content_len =
            u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap()) as usize;
        let children_len =
            u32::from_le_bytes(bytes[cursor + 8..cursor + 12].try_into().unwrap()) as usize;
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
            });
        } else if tag == b"RGBA" && content.len() >= 1020 {
            if let Some(pal) = out_palette.as_deref_mut() {
                // MagicaVoxel stores palette indices 1..=255 at entries 0..255 of RGBA chunk
                for i in 0..255usize {
                    let off = i * 4;
                    let rgba = [
                        content[off],
                        content[off + 1],
                        content[off + 2],
                        content[off + 3],
                    ];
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

        cursor += content_len;
        // Traverse child chunks inline if `PACK` or scene graph chunks wrap `SIZE`/`XYZI`, otherwise advance
        let _ = children_len;
    }

    if frames.is_empty() {
        let len = (size_xyz[0] as usize) * (size_xyz[1] as usize) * (size_xyz[2] as usize);
        frames.push(VoxelBrickFrame {
            name: "f0".into(),
            voxels: vec![0u8; len],
        });
    }

    Ok(VoxelBrickAsset {
        id: asset_id.into(),
        dims: size_xyz,
        pivot,
        frames,
    })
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
    })
}
