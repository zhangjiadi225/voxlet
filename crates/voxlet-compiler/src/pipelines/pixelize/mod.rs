//! Contrast-aware pixelization, Oklab palette quantization, and pure in-memory `.vxc` converters.
//!
//! Submodules:
//! - [`contrast`] — PixelOE-inspired outline expansion & multi-mode downscaling.
//! - [`quantize`] — Björn Ottosson Oklab conversion, median-cut + k-means quantizer & Bayer 4×4 dithering.
//! - [`convert`]  — WASM-safe in-memory PNG/WebP/JPEG & GLB -> `.vxc` bundle converters.

mod contrast;
mod convert;
mod quantize;

pub use contrast::{
    expand_outlines_contrast_aware, pixelize_rgba_image, PixelDownscaleMode, PixelizeConfig,
};
pub use convert::{
    convert_glb_bytes_to_surfel_vxc, convert_glb_bytes_to_surfel_vxc_with_options,
    convert_glb_bytes_to_vxc, convert_glb_bytes_to_vxc_with_representation,
    convert_image_bytes_to_vxc, ImageConvertOptions, ImageConvertReport, MeshConvertReport,
};
pub use quantize::{
    extract_oklab_palette, oklab_to_srgb, quantize_rgba_oklab, quantize_rgba_to_palette,
    srgb_to_oklab,
};

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io::Cursor;

    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
    use voxlet_format::{VoxletLimits, VoxletWorldBundle};

    use super::*;

    #[test]
    fn oklab_roundtrip_preserves_srgb_colors() {
        let samples = [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [128, 128, 128],
            [236, 188, 152],
            [24, 38, 72],
            [64, 212, 224],
        ];
        for rgb in samples {
            let back = oklab_to_srgb(srgb_to_oklab(rgb));
            for c in 0..3 {
                assert!(
                    (rgb[c] as i32 - back[c] as i32).abs() <= 1,
                    "Oklab roundtrip mismatch for {rgb:?}: got {back:?}"
                );
            }
        }
    }

    #[test]
    fn contrast_outline_expansion_preserves_thin_dark_edge() {
        let mut img = RgbaImage::from_pixel(24, 24, Rgba([0, 0, 0, 0]));
        for y in 4..20 {
            for x in 4..20 {
                img.put_pixel(x, y, Rgba([230, 230, 230, 255]));
            }
            img.put_pixel(12, y, Rgba([20, 20, 20, 255]));
        }

        let expanded = expand_outlines_contrast_aware(&img, 0.8);
        assert_eq!(expanded.get_pixel(0, 0)[3], 0);
        assert_eq!(expanded.get_pixel(3, 10)[3], 0);
        assert!(expanded.get_pixel(12, 10)[0] <= 25);
        assert!(
            expanded.get_pixel(11, 10)[0] < 160 && expanded.get_pixel(13, 10)[0] < 160,
            "adjacent pixels should darken to preserve thin dark outline (got {:?}, {:?})",
            expanded.get_pixel(11, 10),
            expanded.get_pixel(13, 10)
        );

        let down = pixelize_rgba_image(
            &img,
            &PixelizeConfig {
                target_height: Some(12),
                mode: PixelDownscaleMode::Contrast,
                outline_expand: 0.8,
                palette_colors: None,
                dither_strength: 0.0,
                bg_tolerance: 0.0,
                ..PixelizeConfig::default()
            },
        );
        assert_eq!(down.dimensions(), (12, 12));
        let has_dark_edge = (0..12).any(|x| down.get_pixel(x, 5)[3] == 255 && down.get_pixel(x, 5)[0] < 120);
        assert!(has_dark_edge, "thin dark edge must survive 2x contrast downscale");
    }

    #[test]
    fn quantize_rgba_oklab_reduces_palette_and_keeps_alpha() {
        let mut img = RgbaImage::from_pixel(16, 16, Rgba([0, 0, 0, 0]));
        for y in 2..14 {
            for x in 2..14 {
                let r = ((x - 2) * 20) as u8;
                let g = ((y - 2) * 20) as u8;
                let b = (((x + y) - 4) * 10) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }

        quantize_rgba_oklab(&mut img, 6, 0.25);

        let mut unique = HashSet::new();
        for (x, y, p) in img.enumerate_pixels() {
            if (2..14).contains(&x) && (2..14).contains(&y) {
                assert_eq!(p[3], 255, "opaque alpha must be preserved");
                unique.insert([p[0], p[1], p[2]]);
            } else {
                assert_eq!(p[3], 0, "transparent border must stay transparent");
            }
        }
        assert!(
            (2..=6).contains(&unique.len()),
            "expected 2..=6 unique colors after quantization, got {}",
            unique.len()
        );
    }

    #[test]
    fn convert_image_bytes_to_vxc_roundtrips_cleanly() {
        let mut img = RgbaImage::from_pixel(32, 32, Rgba([0, 255, 0, 255]));
        for y in 6..26 {
            for x in 8..24 {
                let color = if y < 14 {
                    Rgba([220, 70, 60, 255])
                } else {
                    Rgba([50, 100, 220, 255])
                };
                img.put_pixel(x, y, color);
            }
        }

        let mut png_bytes = Cursor::new(Vec::new());
        PngEncoder::new(&mut png_bytes)
            .write_image(img.as_raw(), 32, 32, ExtendedColorType::Rgba8)
            .unwrap();

        let opts = ImageConvertOptions {
            id: "unit_card".into(),
            world_height_voxels: 20.0,
            pixelize: PixelizeConfig {
                target_height: Some(16),
                mode: PixelDownscaleMode::Contrast,
                outline_expand: 0.65,
                palette_colors: Some(4),
                dither_strength: 0.1,
                bg_tolerance: 40.0,
                ..PixelizeConfig::default()
            },
        };
        let (vxc_bytes, report) = convert_image_bytes_to_vxc(png_bytes.get_ref(), &opts).unwrap();
        assert_eq!(report.height, 16);
        assert!(report.opaque_pixels > 0);
        assert_eq!(report.vxc_bytes, vxc_bytes.len());

        let decoded = VoxletWorldBundle::decode_vxc(&vxc_bytes, &VoxletLimits::default()).unwrap();
        assert_eq!(decoded.cards.len(), 1);
        assert!(decoded.cards[0].is_true_color());
        assert_eq!(decoded.cards[0].height, 16);
        assert_eq!(decoded.rigs.len(), 1);
        assert_eq!(decoded.rigs[0].clips[0].id, "idle");
        assert_eq!(decoded.actors.len(), 1);
        assert_eq!(decoded.actors[0].id, "hero_sprite");
    }

    #[test]
    fn fixed_palette_locks_second_image_to_reference_colors() {
        let mut anchor = RgbaImage::from_pixel(12, 12, Rgba([0, 0, 0, 0]));
        for y in 2..10 {
            for x in 2..6 {
                anchor.put_pixel(x, y, Rgba([230, 95, 65, 255]));
            }
            for x in 6..10 {
                anchor.put_pixel(x, y, Rgba([40, 80, 92, 255]));
            }
        }
        let palette = extract_oklab_palette(&anchor, 4);
        assert_eq!(palette.len(), 2);

        // Drifted action frame with slightly shifted orange & teal hues.
        let mut drifted = RgbaImage::from_pixel(12, 12, Rgba([0, 0, 0, 0]));
        for y in 2..10 {
            for x in 2..6 {
                drifted.put_pixel(x, y, Rgba([244, 108, 72, 255]));
            }
            for x in 6..10 {
                drifted.put_pixel(x, y, Rgba([52, 94, 106, 255]));
            }
        }

        let locked = pixelize_rgba_image(
            &drifted,
            &PixelizeConfig {
                fixed_palette: Some(palette.clone()),
                dither_strength: 0.0,
                ..PixelizeConfig::default()
            },
        );
        let allowed: HashSet<[u8; 3]> = palette.into_iter().collect();
        for p in locked.pixels().filter(|p| p[3] >= 128) {
            assert!(
                allowed.contains(&[p[0], p[1], p[2]]),
                "quantized pixel {:?} drifted outside reference palette {:?}",
                p,
                allowed
            );
        }
    }
}
