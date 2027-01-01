use super::{warp, Image, LayerSampling, Rect, Request};
use crate::shape_math::warp::{solve, Handle};
use serde_json::json;

type Quad = [[f32; 2]; 4];
const RED: [u8; 4] = [255, 0, 0, 255];

fn row(x: u16, y: u16, pixels: &[[u8; 4]]) -> Image {
    Image {
        bounds: Rect {
            origin: [x, y],
            size: [pixels.len() as u32, 1],
        },
        bytes: pixels.iter().flatten().copied().collect(),
    }
}

fn strip(left: f32, right: f32) -> Quad {
    [[left, 12.], [right, 12.], [right, 13.], [left, 13.]]
}

fn draw(original: &Image, from: Quad, to: Quad) -> Image {
    let handles: Vec<_> = to
        .into_iter()
        .enumerate()
        .map(|(vertex, target)| Handle { vertex, target })
        .collect();
    let canvas = [32, 32];
    let input: Request = serde_json::from_value(json!({
        "positions":from, "triangles":[[0,1,2],[0,2,3]],
        "handles":handles, "registered_canvas":canvas
    }))
    .unwrap();
    let result = solve(&input).unwrap();
    warp(&input, &result, original, LayerSampling::Linear, canvas).unwrap()
}

#[test]
fn translating_half_a_pixel_averages_light_before_encoding() {
    let original = row(1, 12, &[[0, 0, 0, 255], [255; 4]]);
    let image = draw(&original, strip(1., 3.), strip(1.5, 3.5));
    // Linear intensity 1/2 encodes as 255 * (1.055 * 0.5^(1/2.4) - 0.055).
    assert_eq!(image.texel(2, 12), [188, 188, 188, 255]);
    assert_eq!(image.texel(1, 12), [0, 0, 0, 128]);
    assert_eq!(image.texel(3, 12), [255, 255, 255, 128]);
}

#[test]
fn an_eighth_width_white_line_survives_minification() {
    let mut pixels = [[0; 4]; 8];
    pixels[0] = [255; 4];
    let image = draw(&row(2, 12, &pixels), strip(2., 10.), strip(2., 3.));
    // Neither central source texel is lit. The one lit column covers 1/8.
    assert_eq!(image.texel(2, 12), [255, 255, 255, 32]);
    for x in 3..10 {
        assert_eq!(image.texel(x, 12), [0; 4]);
    }
}

#[test]
fn a_fixed_diagonal_keeps_the_unselected_side_of_the_seam() {
    let green = [0, 255, 0, 255];
    let original = row(10, 12, &[green, RED]);
    let panel = |x| [[10., 10.], [x, 10.], [x, 16.], [12., 16.]];
    let image = draw(&original, panel(16.), panel(17.));
    // Only 1/6 of (10,12) lies to the right of this diagonal in both poses.
    assert_eq!(image.texel(10, 12), green);
    assert_eq!(image.texel(11, 12), RED);
    assert!(image.texel(12, 12)[3] > 0);
}

#[test]
fn only_new_area_at_a_fractional_border_can_light_an_unowned_pixel() {
    let original = row(10, 12, &[[0; 4], RED]);
    let edge = |x| draw(&original, strip(10.6, 14.), strip(x, 14.)).texel(10, 12);
    // A 0.001 px advance rounds to zero, not 0.401 * 255.
    assert_eq!(edge(10.601), [0; 4]);
    assert_eq!(edge(10.599), [0; 4]);
    assert_eq!(edge(10.475), [255, 0, 0, 32]);
}

#[test]
fn a_minified_border_without_an_owned_center_uses_supported_neighbors() {
    let original = row(11, 12, &[RED; 4]);
    let image = draw(&original, strip(10.6, 14.6), strip(20.85, 22.45));
    // The first 0.15 px maps to x in [10.6, 10.975]. Column 10 is outside
    // the selection, but the fragment centroid can still sample column 11.
    assert_eq!(image.texel(20, 12), [255, 0, 0, 38]);
}

#[test]
fn minified_new_area_excludes_the_old_area_before_averaging_colors() {
    let edge = |color| {
        let mut pixels = [[0, 0, 255, 255]; 8];
        pixels[..2].fill(color);
        draw(
            &row(11, 12, &pixels),
            strip(10.6, 18.6),
            strip(10.35, 11.35),
        )
    };
    // Only x in [10.35,10.6] is new in column 10. It maps to [10.6,12.6]
    // in the original. The blue columns (13..=18) must not affect its mean.
    assert_eq!(edge(RED).texel(10, 12), [255, 0, 0, 64]);
    assert_eq!(edge([0; 4]).texel(10, 12), [0; 4]);
}
