//! CPU reference independent of the GPU transfer functions and sampling code.

use glam::DVec4;
use image::{Rgba, RgbaImage};

/// Straight sRGB input, including non-black colors under zero alpha.
pub fn chart() -> RgbaImage {
    RgbaImage::from_fn(120, 64, |x, y| {
        Rgba(match y {
            0..32 => [(2 * x) as u8, (8 * y) as u8, (255 - 2 * x) as u8, 255],
            32..40 if x % 4 == 0 => [255, 255, 255, 255],
            32..40 => [0, 255, 0, 0],
            40..48 => [255, 128, 0, (255 * x / 119) as u8],
            _ => [255, 128, 0, [0, 1, 127, 128, 254, 255][x as usize / 20]],
        })
    })
}

fn premultiply([r, g, b, a]: [u8; 4]) -> DVec4 {
    let linear = |c: u8| {
        let v = f64::from(c) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    DVec4::new(linear(r), linear(g), linear(b), 1.0) * (f64::from(a) / 255.0)
}

fn straight(pixel: DVec4) -> Rgba<u8> {
    let alpha = (pixel.w * 255.0).round() as u8;
    if alpha == 0 {
        return Rgba([0; 4]);
    }
    let encode = |channel: f64| {
        let linear = channel / pixel.w;
        let srgb = if linear <= 0.0031308 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        (srgb * 255.0).round() as u8
    };
    Rgba([encode(pixel.x), encode(pixel.y), encode(pixel.z), alpha])
}

/// Back to front, with translations measured in pixels. Each source texel is
/// a unit square. Weight its contribution by its overlap with the output pixel.
pub fn compose(
    (width, height): (u32, u32),
    background: [u8; 4],
    layers: &[(&RgbaImage, [f64; 2])],
) -> RgbaImage {
    let base = premultiply(background);
    RgbaImage::from_fn(width, height, |x, y| {
        let mut dst = base;
        for &(image, [dx, dy]) in layers {
            let x = f64::from(x) - dx;
            let y = f64::from(y) - dy;
            let mut src = DVec4::ZERO;
            let span = |v: f64, n: u32| {
                (v.floor() as i64).max(0)..=(v.ceil() as i64).min(i64::from(n) - 1)
            };
            for row in span(y, image.height()) {
                for col in span(x, image.width()) {
                    let area = (1.0 - (x - col as f64).abs()) * (1.0 - (y - row as f64).abs());
                    src += premultiply(image[(col as u32, row as u32)].0) * area;
                }
            }
            dst = src + dst * (1.0 - src.w);
        }
        straight(dst)
    })
}

pub struct Diff {
    pub peak: [u8; 4],
    pub first: Option<(u32, u32)>,
    pub count: u64,
    pub map: RgbaImage,
}

/// Compare the supplied bytes, including alpha. The opaque error map marks
/// out-of-tolerance pixels in red (RGB), blue (alpha) or magenta (both).
pub fn compare(expected: &RgbaImage, actual: &RgbaImage, tolerance: [u8; 4]) -> Diff {
    assert_eq!(expected.dimensions(), actual.dimensions());
    let mut peak = [0; 4];
    let mut first = None;
    let mut count = 0;
    let map = RgbaImage::from_fn(expected.width(), expected.height(), |x, y| {
        let a = expected.get_pixel(x, y);
        let b = actual.get_pixel(x, y);
        let exceeded: [bool; 4] = std::array::from_fn(|i| {
            let delta = a[i].abs_diff(b[i]);
            peak[i] = peak[i].max(delta);
            delta > tolerance[i]
        });
        let rgb = exceeded[..3].contains(&true);
        let alpha = exceeded[3];
        if rgb || alpha {
            first.get_or_insert((x, y));
            count += 1;
        }
        Rgba([u8::from(rgb) * 255, 0, u8::from(alpha) * 255, 255])
    });
    Diff {
        peak,
        first,
        count,
        map,
    }
}
