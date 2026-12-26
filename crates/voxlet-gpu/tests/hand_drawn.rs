#![cfg(not(target_arch = "wasm32"))]

mod reference;

use image::RgbaImage;
use reference::{chart, compare, compose};
use voxlet_gpu::{GpuError, HandDrawnProof};

#[test]
fn drawing_preserves_coverage_and_filters_in_linear_light() {
    let src = chart();
    let size = [src.width(), src.height()];
    let proof = match HandDrawnProof::new_headless(size, src.as_raw()) {
        Err(GpuError::NoAdapter) => {
            eprintln!("no adapter, skipping offscreen drawing comparison");
            return;
        }
        result => result.unwrap(),
    };
    eprintln!("drawing adapter: {:?}", proof.adapter_info);
    assert!(proof.render([0, 1], [0.; 2], [0; 4]).is_err());
    assert!(proof.render(size, [f32::NAN, 0.], [0; 4]).is_err());

    for bg in [[0; 4], [0, 0, 0, 255], [255; 4], [40, 102, 174, 255]] {
        for offset in [[0.; 2], [0.5, -0.5], [-1., 1.]] {
            let mut expected = compose(src.dimensions(), bg, &[(&src, offset.map(f64::from))]);
            let bytes = proof.render(size, offset, bg).unwrap();
            let mut actual = RgbaImage::from_raw(size[0], size[1], bytes).unwrap();
            let half = offset[0] == 0.5;
            // Half-texel coverage can round to zero. RGB under zero alpha
            // is immaterial, so compare premultiplied values in that case.
            if half {
                for p in actual.pixels_mut().chain(expected.pixels_mut()) {
                    let alpha = u16::from(p[3]);
                    for c in &mut p.0[..3] {
                        *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
                    }
                }
            }
            let tolerance = if !half && bg[3] == 0 {
                [0; 4]
            } else {
                [1, 1, 1, u8::from(half)]
            };
            let delta = compare(&expected, &actual, tolerance);
            if let Some(at) = delta.first {
                panic!("bg={bg:?} offset={offset:?} at {at:?}: {:?} vs {:?}, peak {:?}, count {}, map {:?}",
                    actual[at], expected[at], delta.peak, delta.count, delta.map[at]);
            }
        }
    }

    // In this region each four-column footprint contains one white line
    // and three transparent green texels. Every line must survive reduction.
    let reduced = proof.render([30, 16], [0.; 2], [0; 4]).unwrap();
    for x in 0..30 {
        let i = (8 * 30 + x) * 4;
        assert_eq!(&reduced[i..i + 4], &[255, 255, 255, 64]);
    }
}
