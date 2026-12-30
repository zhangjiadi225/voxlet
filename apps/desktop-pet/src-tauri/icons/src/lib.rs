//! Build the platform-specific icon containers from the same native RGBA cards.
//! Every size has its own hand-authored samples. Do not rescale the largest card.
use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
use std::{collections::BTreeMap, error::Error, fs, path::Path};
use voxlet_format::{VoxletAssetPack, VoxletLimits};

type Images = BTreeMap<u16, IconImage>;

fn save(name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../gen/icons");
    fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    if fs::read(&path).as_deref().ok() != Some(bytes) {
        fs::write(path, bytes)?;
    }
    Ok(())
}

fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend(tag);
    out.extend(((data.len() + 8) as u32).to_be_bytes());
    out.extend(data);
}

// Classic 16/32 point Mac icons use three planar PackBits-style channels
// (literal runs of up to 128 samples) and a separate 8-bit alpha mask.
fn legacy(out: &mut Vec<u8>, image: &IconImage, color: &[u8; 4], mask: &[u8; 4]) {
    let rgba = image.rgba_data();
    let mut channels = Vec::new();
    for channel in 0..3 {
        for run in rgba.chunks(128 * 4) {
            channels.push((run.len() / 4 - 1) as u8);
            channels.extend(run.chunks_exact(4).map(|px| px[channel]));
        }
    }
    chunk(out, color, &channels);
    let alpha: Vec<_> = rgba.chunks_exact(4).map(|px| px[3]).collect();
    chunk(out, mask, &alpha);
}

pub enum Target {
    Browser,
    Desktop,
}

pub fn generate(target: Target) -> Result<(), Box<dyn Error>> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("app.vxpack");
    let pack = VoxletAssetPack::decode_vxpack(&fs::read(source)?, &VoxletLimits::default())?;
    let mut icons = Images::new();
    for card in pack.cards {
        let n = card.width;
        if n != card.height || card.frame_count() != 1 || icons.contains_key(&n) {
            return Err(format!("invalid icon card {}", card.id).into());
        }
        let pixels = card
            .decode_true_color_frame_rgba(0)
            .ok_or("missing icon pixels")?;
        icons.insert(n, IconImage::from_rgba_data(n.into(), n.into(), pixels));
    }
    let mut ico = IconDir::new(ResourceType::Icon);
    for n in [16, 24, 32, 48, 64, 256] {
        ico.add_entry(IconDirEntry::encode_as_png(&icons[&n])?);
    }
    let mut favicon = Vec::new();
    ico.write(&mut favicon)?;
    save("icon.ico", &favicon)?;
    if matches!(target, Target::Browser) {
        return Ok(());
    }

    let mut body = Vec::new();
    legacy(&mut body, &icons[&16], b"is32", b"s8mk");
    legacy(&mut body, &icons[&32], b"il32", b"l8mk");
    for (n, tag, retina) in [
        (32, b"ic11", None),
        (64, b"ic12", None),
        (128, b"ic07", None),
        (256, b"ic08", Some(b"ic13")),
        (512, b"ic09", Some(b"ic14")),
        (1024, b"ic10", None),
    ] {
        let mut png = Vec::new();
        icons[&n].write_png(&mut png)?;
        chunk(&mut body, tag, &png);
        if let Some(tag) = retina {
            chunk(&mut body, tag, &png);
        }
        match n {
            32 => save("32x32.png", &png)?,
            128 => save("128x128.png", &png)?,
            256 => save("128x128@2x.png", &png)?,
            _ => {}
        }
    }
    let mut mac = Vec::new();
    chunk(&mut mac, b"icns", &body);
    save("icon.icns", &mac)?;
    Ok(())
}
