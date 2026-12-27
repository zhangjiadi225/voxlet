//! A fixed-canvas proof reads one decoded image, independent of scene playback.
use super::super::{is_asset_pack_target, load_or_compile_world};
use std::path::Path;
use voxlet_format::VoxletLimits;
use voxlet_gpu::HandDrawnProof;

pub(super) fn run(source: &str, out: &Path, height: Option<u32>) -> Result<(), String> {
    let path = Path::new(source);
    let cards = if is_asset_pack_target(path)? {
        voxlet_compiler::load_asset_pack(path, &VoxletLimits::default())
            .map_err(|e| e.to_string())?
            .cards
    } else {
        load_or_compile_world(source)?.cards
    };
    let [card] = cards.as_slice() else {
        return Err("--hand-drawn requires exactly one card".into());
    };
    let [raw] = card.rgba_frames.as_slice() else {
        return Err("--hand-drawn requires a single RGBA8 frame".into());
    };
    if card.is_indexed_palette() || card.width == 0 || card.height == 0 {
        return Err("--hand-drawn requires a non-empty, unquantized drawing".into());
    }
    let [w, h] = [u32::from(card.width), u32::from(card.height)];
    let oh = height.unwrap_or(h);
    let ow = u32::try_from((u64::from(w) * u64::from(oh) + u64::from(h) / 2) / u64::from(h))
        .map_err(|_| "drawing size overflow")?
        .max(1);
    let proof = HandDrawnProof::new_headless([w, h], raw).map_err(|e| e.to_string())?;
    for (name, bg) in [
        ("transparent", [0; 4]),
        ("black", [0, 0, 0, 255]),
        ("white", [255; 4]),
        ("color", [40, 102, 174, 255]),
    ] {
        let pixels = proof
            .render([ow, oh], [0.; 2], bg)
            .map_err(|e| e.to_string())?;
        image::save_buffer(
            out.join(format!("{name}.png")),
            &pixels,
            ow,
            oh,
            image::ColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    }
    // Always refresh the full-resolution control, including for thumbnail
    // jobs that reuse an earlier proof directory.
    image::save_buffer(out.join("decoded.png"), raw, w, h, image::ColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    println!(
        "{}",
        serde_json::json!({
            "mode": "hand-drawn", "source": [w,h], "output": [ow,oh],
            "adapter": proof.adapter_info.name, "backend": format!("{:?}", proof.adapter_info.backend)
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn hand_drawn_proof_rejects_ambiguous_inputs_and_scene_overrides() {
        for (args, message) in [
            ("a.vxc b.vxc --hand-drawn", "single input"),
            ("a.vxc --hand-drawn --height 0", "positive --height"),
            ("a.vxc --clip idle --hand-drawn", "--clip"),
            ("a.vxc --hand-drawn --sprite-qa", "--sprite-qa"),
        ] {
            let args: Vec<_> = args.split_whitespace().map(str::to_owned).collect();
            let error = super::super::run(&args).unwrap_err();
            assert!(
                error.contains("--hand-drawn") && error.contains(message),
                "{error}"
            );
        }
    }
}
