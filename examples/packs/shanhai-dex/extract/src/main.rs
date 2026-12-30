//! Export card drawings through Voxlet's reader, without compositing a camera,
//! lights or an animated rig into the image. File names use numeric indices.

use std::{env, error::Error, fs, path::PathBuf};

use voxlet_format::{VoxletAssetPack, VoxletLimits};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let usage = "usage: shanhai-cards PACK.vxpack OUTPUT_DIR [CARD_INDEX [FRAME_INDEX]]";
    let input = args.next().ok_or(usage)?;
    let dir = PathBuf::from(args.next().ok_or(usage)?);
    let mut index = || {
        args.next()
            .map(|s| s.to_string_lossy().parse::<usize>())
            .transpose()
    };
    let card_index = index()?;
    let frame_index = index()?;
    if args.next().is_some() {
        return Err(usage.into());
    }

    let pack = VoxletAssetPack::decode_vxpack(&fs::read(input)?, &VoxletLimits::default())?;
    fs::create_dir_all(&dir)?;
    let mut wrote = false;
    for (i, card) in pack.cards.iter().enumerate() {
        if card_index.is_some_and(|v| v != i) {
            continue;
        }
        for j in 0..card.frame_count() {
            if frame_index.is_some_and(|v| v != j) {
                continue;
            }
            let rgba = if card.is_true_color() {
                card.decode_true_color_frame_rgba(j)
                    .ok_or("missing RGBA drawing")?
            } else {
                // Recreate flat palette swatches. The pack recipe applies the
                // emissive and nighttime materials again on the next build.
                let palette = pack.palette.as_ref().ok_or("missing card palette")?;
                card.frames[j]
                    .iter()
                    .flat_map(|&p| palette.slot(p).albedo_rgba)
                    .collect()
            };
            let file = fs::File::create(dir.join(format!("{i}-{j}.png")))?;
            let mut encoder = png::Encoder::new(file, card.width.into(), card.height.into());
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&rgba)?;
            writer.finish()?;
            wrote = true;
        }
    }
    if !wrote {
        return Err("no matching card drawing".into());
    }
    Ok(())
}
