#![cfg(not(target_arch = "wasm32"))]

mod reference;

use image::{Rgba, RgbaImage};
use reference::{chart, compare, compose};
use std::path::PathBuf;

#[test]
fn chart_round_trips_every_visible_color_and_alpha() {
    let src = chart();
    let result = compose(src.dimensions(), [0; 4], &[(&src, [0.0; 2])]);
    for (source, pixel) in src.pixels().zip(result.pixels()) {
        let expected = if source[3] == 0 { [0; 4] } else { source.0 };
        assert_eq!(pixel.0, expected);
    }
    let diff = compare(&result, &result, [0; 4]);
    assert_eq!((diff.count, diff.first, diff.peak), (0, None, [0; 4]));
}

#[test]
fn interpolation_ignores_hidden_colors_and_clips_at_canvas_edges() {
    let line = RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 255, 0, 0])
        }
    });
    let shifted = compose((3, 1), [0; 4], &[(&line, [0.5, 0.0])]);
    assert_eq!(shifted[(0, 0)].0, [255, 0, 0, 128]);
    assert_eq!(shifted[(1, 0)], shifted[(0, 0)]);
    assert_eq!(shifted[(2, 0)].0, [0; 4]);
    let clipped = compose((1, 1), [0; 4], &[(&line, [-0.5, -0.5])]);
    assert_eq!(clipped[(0, 0)].0, [255, 0, 0, 64]);
}

#[test]
fn source_over_blends_in_linear_light_before_encoding() {
    let blue = RgbaImage::from_pixel(1, 1, Rgba([0, 0, 255, 255]));
    let red = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 128]));
    let layers = [(&blue, [0.0; 2]), (&red, [0.0; 2])];
    let result = compose((1, 1), [0; 4], &layers);
    assert_eq!(result[(0, 0)].0, [188, 0, 187, 255]);
    let white = compose((1, 1), [255; 4], &layers[1..]);
    assert_eq!(white[(0, 0)].0, [255, 187, 187, 255]);
}

#[test]
fn comparison_tolerates_one_rgb_step_but_no_alpha_error() {
    let expected = RgbaImage::from_pixel(2, 1, Rgba([127; 4]));
    let mut actual = expected.clone();
    actual[(0, 0)] = Rgba([128, 126, 128, 127]);
    actual[(1, 0)][3] = 126;
    let diff = compare(&expected, &actual, [1, 1, 1, 0]);
    assert_eq!(
        (diff.count, diff.first, diff.peak),
        (1, Some((1, 0)), [1; 4])
    );
    assert_eq!(diff.map[(0, 0)].0, [0, 0, 0, 255]);
    assert_eq!(diff.map[(1, 0)].0, [0, 0, 255, 255]);
}

#[test]
fn locates_lost_coverage_one_pixel_drift_and_double_premultiplication() {
    let src = chart();
    let reference = compose(src.dimensions(), [0; 4], &[(&src, [0.0; 2])]);
    let mut dropped = reference.clone();
    for p in dropped.pixels_mut().filter(|p| p[3] == 127) {
        p[3] = 0;
    }
    let shifted = compose(src.dimensions(), [0; 4], &[(&src, [1.0, 0.0])]);
    let mut dark = reference.clone();
    for p in dark.pixels_mut() {
        let alpha = u16::from(p[3]);
        for channel in &mut p.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }

    let out = std::env::var_os("VOXLET_IMAGE_REFERENCE_OUT").map(PathBuf::from);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).unwrap();
        src.save(dir.join("chart.png")).unwrap();
        reference.save(dir.join("reference.png")).unwrap();
    }
    for (id, image, first, peak) in [
        ("alpha-127", dropped, (40, 48), [0, 0, 0, 127]),
        ("shift-one", shifted, (0, 0), [255; 4]),
        ("double-premul", dark, (1, 40), [254, 127, 0, 0]),
    ] {
        let diff = compare(&reference, &image, [1, 1, 1, 0]);
        assert_eq!(diff.first, Some(first), "{id}");
        assert_ne!(diff.map[first].0, [0, 0, 0, 255]);
        assert_eq!(diff.peak, peak, "{id}");
        if let Some(dir) = &out {
            image.save(dir.join(format!("{id}.png"))).unwrap();
            diff.map.save(dir.join(format!("{id}-diff.png"))).unwrap();
            println!(
                "{id}: first {first:?}, RGBA peak {:?}, {} pixels",
                diff.peak, diff.count
            );
        }
    }
}
