use super::*;

fn quad(x: f32, y: f32, w: f32, h: f32) -> [f32; STRIDE] {
    let mut q = [0.0; STRIDE];
    q[0] = x;
    q[1] = y;
    q[2] = w;
    q[3] = h;
    q[6] = 1.0;
    q[7] = 1.0;
    q[8] = 1.0;
    q[9] = 1.0;
    q[10] = 1.0;
    q[11] = 1.0;
    q[15] = 1.0;
    q[18] = 0.5;
    q
}

fn flatten(quads: &[[f32; STRIDE]]) -> Vec<f32> {
    quads.iter().flat_map(|q| q.iter().copied()).collect()
}

#[test]
fn batching_merges_consecutive_same_id_and_blend_and_preserves_order() {
    let mut batches = Vec::new();
    assert_eq!(
        validate_and_batch(&[], 16, |_| true, &mut batches).unwrap(),
        0
    );
    assert!(batches.is_empty());

    let mut a0 = quad(0.0, 0.0, 1.0, 1.0);
    a0[12] = 1.0;
    a0[13] = 0.0;
    a0[16] = 0.0; // linear

    let mut a1 = a0;
    a1[16] = 1.0; // nearest still shares texture bind group and blend pipeline

    let mut b0 = a0;
    b0[12] = 2.0;

    let mut c0 = a0;
    c0[12] = 2.0;
    c0[13] = 2.0;

    let mut d0 = a0;
    d0[12] = 1.0;

    let data = flatten(&[a0, a1, b0, c0, d0]);
    assert_eq!(
        validate_and_batch(&data, 16, |id| id == 1 || id == 2, &mut batches).unwrap(),
        5
    );
    assert_eq!(
        batches,
        vec![
            DrawBatch {
                texture_id: 1,
                blend: 0,
                start: 0,
                end: 2,
            },
            DrawBatch {
                texture_id: 2,
                blend: 0,
                start: 2,
                end: 3,
            },
            DrawBatch {
                texture_id: 2,
                blend: 2,
                start: 3,
                end: 4,
            },
            DrawBatch {
                texture_id: 1,
                blend: 0,
                start: 4,
                end: 5,
            },
        ]
    );
}

#[test]
fn validation_rejects_malformed_and_out_of_bounds_quads() {
    let mut batches = Vec::new();

    assert!(validate_and_batch(&[0.0; STRIDE - 1], 16, |_| true, &mut batches).is_err());
    assert!(validate_and_batch(
        &flatten(&[quad(0.0, 0.0, 1.0, 1.0); 2]),
        1,
        |_| true,
        &mut batches
    )
    .is_err());

    let mut bad_nan = quad(0.0, 0.0, 1.0, 1.0);
    bad_nan[0] = f32::NAN;
    assert!(validate_and_batch(&bad_nan, 16, |_| true, &mut batches).is_err());

    let mut bad_inf = quad(0.0, 0.0, 1.0, 1.0);
    bad_inf[14] = f32::INFINITY;
    assert!(validate_and_batch(&bad_inf, 16, |_| true, &mut batches).is_err());

    let mut bad_tint = quad(0.0, 0.0, 1.0, 1.0);
    bad_tint[8] = 1.1;
    assert!(validate_and_batch(&bad_tint, 16, |_| true, &mut batches).is_err());

    let mut bad_stop = quad(0.0, 0.0, 1.0, 1.0);
    bad_stop[18] = -0.01;
    assert!(validate_and_batch(&bad_stop, 16, |_| true, &mut batches).is_err());

    let mut bad_mid = quad(0.0, 0.0, 1.0, 1.0);
    bad_mid[23] = 2.0;
    assert!(validate_and_batch(&bad_mid, 16, |_| true, &mut batches).is_err());

    let mut bad_end = quad(0.0, 0.0, 1.0, 1.0);
    bad_end[24] = -0.1;
    assert!(validate_and_batch(&bad_end, 16, |_| true, &mut batches).is_err());

    let mut bad_tex_frac = quad(0.0, 0.0, 1.0, 1.0);
    bad_tex_frac[12] = 1.5;
    assert!(validate_and_batch(&bad_tex_frac, 16, |_| true, &mut batches).is_err());

    let mut missing_tex = quad(0.0, 0.0, 1.0, 1.0);
    missing_tex[12] = 7.0;
    assert!(validate_and_batch(&missing_tex, 16, |id| id == 1, &mut batches).is_err());

    let mut bad_blend = quad(0.0, 0.0, 1.0, 1.0);
    bad_blend[13] = 4.0;
    assert!(validate_and_batch(&bad_blend, 16, |_| true, &mut batches).is_err());

    let mut bad_neg_aspect = quad(0.0, 0.0, 1.0, 1.0);
    bad_neg_aspect[15] = -1.0;
    assert!(validate_and_batch(&bad_neg_aspect, 16, |_| true, &mut batches).is_err());

    let mut bad_zero_aspect_rot = quad(0.0, 0.0, 1.0, 1.0);
    bad_zero_aspect_rot[14] = 0.5;
    bad_zero_aspect_rot[15] = 0.0;
    assert!(validate_and_batch(&bad_zero_aspect_rot, 16, |_| true, &mut batches).is_err());

    let mut bad_sampling = quad(0.0, 0.0, 1.0, 1.0);
    bad_sampling[16] = 2.0;
    assert!(validate_and_batch(&bad_sampling, 16, |_| true, &mut batches).is_err());

    let mut bad_gradient = quad(0.0, 0.0, 1.0, 1.0);
    bad_gradient[17] = 4.0;
    assert!(validate_and_batch(&bad_gradient, 16, |_| true, &mut batches).is_err());

    let mut bad_mask_mode = quad(0.0, 0.0, 1.0, 1.0);
    bad_mask_mode[28] = 5.0;
    assert!(validate_and_batch(&bad_mask_mode, 16, |_| true, &mut batches).is_err());

    let mut bad_mask_dur = quad(0.0, 0.0, 1.0, 1.0);
    bad_mask_dur[30] = -0.05;
    assert!(validate_and_batch(&bad_mask_dur, 16, |_| true, &mut batches).is_err());

    // Valid edge cases: zero aspect when unrotated, time outside 0..=1, zero duration.
    let mut valid_unrotated = quad(0.0, 0.0, 1.0, 1.0);
    valid_unrotated[14] = 0.0;
    valid_unrotated[15] = 0.0;
    valid_unrotated[28] = 1.0;
    valid_unrotated[29] = -0.25;
    valid_unrotated[30] = 0.0;
    assert_eq!(
        validate_and_batch(&valid_unrotated, 16, |_| true, &mut batches).unwrap(),
        1
    );

    valid_unrotated[29] = 1.5;
    assert_eq!(
        validate_and_batch(&valid_unrotated, 16, |_| true, &mut batches).unwrap(),
        1
    );
}

#[cfg(not(target_arch = "wasm32"))]
mod gpu {
    use super::*;
    use crate::readback::readback_texture_rgba8;
    use crate::types::GpuError;

    fn device_and_queue() -> Option<(wgpu::Device, wgpu::Queue)> {
        match pollster::block_on(crate::headless::headless_device()) {
            Ok((device, queue, _)) => Some((device, queue)),
            Err(GpuError::NoAdapter) => {
                eprintln!("skipping composition GPU test: no compatible wgpu adapter available");
                None
            }
            Err(err) => panic!("headless wgpu device initialization should succeed: {err:?}"),
        }
    }

    fn create_target(
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("composition-test-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (texture, view)
    }

    fn upload_rgba(
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    fn pixel_at(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y * width + x) * 4) as usize;
        [
            rgba[offset],
            rgba[offset + 1],
            rgba[offset + 2],
            rgba[offset + 3],
        ]
    }

    fn assert_rgba_near(actual: [u8; 4], expected: [u8; 4], tol: u8) {
        for c in 0..4 {
            assert!(
                actual[c].abs_diff(expected[c]) <= tol,
                "channel {c}: actual {actual:?}, expected {expected:?}, tol {tol}"
            );
        }
    }

    #[test]
    fn empty_render_clears_target_and_texture_lifecycle_bounds_hold() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (target, view) = create_target(&device, 4, 4);

        let solid_red = [255u8, 0, 0, 255].repeat(16);
        upload_rgba(&queue, &target, 4, 4, &solid_red);

        comp.render(&device, &queue, &view, &[]).unwrap();
        let cleared = readback_texture_rgba8(&device, &queue, &target, 4, 4).unwrap();
        assert!(cleared.iter().all(|&b| b == 0));

        assert!(comp.texture(&device, 0, 4, 4).is_err());
        assert!(comp.texture(&device, MAX_TEXTURE_ID + 1, 4, 4).is_err());
        assert!(comp.texture(&device, 1, 0, 4).is_err());
        assert!(comp.texture(&device, 1, 4, 0).is_err());
        let max_dim = device.limits().max_texture_dimension_2d;
        assert!(comp.texture(&device, 1, max_dim + 1, 4).is_err());

        assert_eq!(comp.texture(&device, 1, 4, 4).unwrap().width(), 4);
        assert_eq!(comp.texture_bytes, 64);
        assert_eq!(comp.texture(&device, 1, 4, 4).unwrap().height(), 4);
        assert_eq!(comp.texture_bytes, 64);
        assert_eq!(comp.texture(&device, 1, 8, 4).unwrap().width(), 8);
        assert_eq!(comp.texture_bytes, 128);

        comp.remove(1);
        assert_eq!(comp.texture_bytes, 0);

        let mut red = quad(0.0, 0.0, 1.0, 1.0);
        red[8] = 1.0;
        red[9] = 0.0;
        red[10] = 0.0;
        red[11] = 1.0;
        comp.render(&device, &queue, &view, &red).unwrap();

        let mut missing = red;
        missing[12] = 1.0;
        assert!(comp.render(&device, &queue, &view, &missing).is_err());
        let preserved = readback_texture_rgba8(&device, &queue, &target, 4, 4).unwrap();
        assert_eq!(pixel_at(&preserved, 4, 1, 1), [255, 0, 0, 255]);

        comp.max_textures = 2;
        assert!(comp.texture(&device, 1, 2, 2).is_ok());
        assert!(comp.texture(&device, 2, 2, 2).is_ok());
        assert!(comp.texture(&device, 3, 2, 2).is_err());
        assert!(comp.texture(&device, 2, 4, 2).is_ok());

        comp.remove(1);
        comp.remove(2);
        comp.max_textures = 10;
        comp.max_texture_bytes = 64;
        assert!(comp.texture(&device, 1, 4, 4).is_ok());
        assert!(comp.texture(&device, 2, 2, 2).is_err());
        assert!(comp.texture(&device, 1, 4, 4).is_ok());
        assert!(comp.texture(&device, 1, 8, 4).is_err());
        assert_eq!(comp.textures[&1].width, 4);
        assert_eq!(comp.texture_bytes, 64);
    }

    #[test]
    fn all_four_premultiplied_blend_modes_match_porter_duff() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        assert!(comp.pipelines.iter().all(Option::is_none));

        let (target, view) = create_target(&device, 4, 4);
        let mut dst = quad(0.0, 0.0, 1.0, 1.0);
        dst[8] = 0.0;
        dst[9] = 0.0;
        dst[10] = 1.0;
        dst[11] = 0.5;

        let mut src = quad(0.0, 0.0, 1.0, 1.0);
        src[8] = 1.0;
        src[9] = 0.0;
        src[10] = 0.0;
        src[11] = 0.25;

        let cases: [(f32, [u8; 4]); 4] = [
            (0.0, [64, 0, 96, 159]),  // over
            (1.0, [32, 0, 128, 159]), // destination-over
            (2.0, [0, 0, 32, 32]),    // destination-in
            (3.0, [0, 0, 96, 96]),    // destination-out
        ];

        for (i, (mode, expected)) in cases.into_iter().enumerate() {
            src[13] = mode;
            let data = flatten(&[dst, src]);
            comp.render(&device, &queue, &view, &data).unwrap();
            let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 4).unwrap();
            assert_rgba_near(pixel_at(&pixels, 4, 1, 1), expected, 2);
            if i == 0 {
                assert!(comp.pipelines[0].is_some());
                assert!(comp.pipelines[1..].iter().all(Option::is_none));
            }
        }
        assert!(comp.pipelines.iter().all(Option::is_some));
    }

    #[test]
    fn textured_sampling_subrect_and_linear_vs_nearest() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (target, view) = create_target(&device, 4, 4);

        let tex = comp.texture(&device, 1, 2, 2).unwrap();
        let tex_pixels: [u8; 16] = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        upload_rgba(&queue, tex, 2, 2, &tex_pixels);

        let mut nearest = quad(0.0, 0.0, 1.0, 1.0);
        nearest[12] = 1.0;
        nearest[16] = 1.0;
        comp.render(&device, &queue, &view, &nearest).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 4).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 1, 0), [255, 0, 0, 255], 1);
        assert_rgba_near(pixel_at(&pixels, 4, 2, 0), [0, 255, 0, 255], 1);

        let mut linear = nearest;
        linear[16] = 0.0;
        comp.render(&device, &queue, &view, &linear).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 4).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 1, 0), [191, 64, 0, 255], 3);

        let mut subrect = nearest;
        subrect[4] = 0.5;
        subrect[5] = 0.0;
        subrect[6] = 0.5;
        subrect[7] = 0.5;
        subrect[11] = 0.5;
        comp.render(&device, &queue, &view, &subrect).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 4).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 1, 1), [0, 128, 0, 128], 2);
    }

    #[test]
    fn rotation_around_dest_top_left_respects_aspect_ratio() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (target, view) = create_target(&device, 32, 16);

        let mut q = quad(0.5, 0.25, 0.25, 0.25);
        q[14] = std::f32::consts::FRAC_PI_2;
        q[15] = 2.0; // 32 / 16
        comp.render(&device, &queue, &view, &q).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 32, 16).unwrap();

        assert_rgba_near(pixel_at(&pixels, 32, 14, 10), [255, 255, 255, 255], 1);
        assert_rgba_near(pixel_at(&pixels, 32, 20, 6), [0, 0, 0, 0], 1);
        assert_rgba_near(pixel_at(&pixels, 32, 10, 8), [0, 0, 0, 0], 1);
    }

    #[test]
    fn gradients_v_radial_u_and_edge_stops() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (target, view) = create_target(&device, 16, 16);

        let mut q = quad(0.0, 0.0, 1.0, 1.0);
        q[8] = 1.0;
        q[9] = 0.0;
        q[10] = 0.0;
        q[11] = 1.0;
        q[18] = 0.5;
        q[20] = 0.0;
        q[21] = 1.0;
        q[22] = 0.0;
        q[23] = 1.0;
        q[24] = 0.0;
        q[25] = 0.0;
        q[26] = 1.0;
        q[27] = 1.0;

        // Vertical (along v)
        q[17] = 1.0;
        comp.render(&device, &queue, &view, &q).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 16, 16).unwrap();
        assert!(pixel_at(&pixels, 16, 8, 0)[0] > 200);
        assert!(pixel_at(&pixels, 16, 8, 8)[1] > 200);
        assert!(pixel_at(&pixels, 16, 8, 15)[2] > 200);

        // Radial (center to edge)
        q[17] = 2.0;
        comp.render(&device, &queue, &view, &q).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 16, 16).unwrap();
        assert!(pixel_at(&pixels, 16, 8, 8)[0] > 180);
        assert_rgba_near(pixel_at(&pixels, 16, 0, 0), [0, 0, 255, 255], 2);

        // Horizontal (along u)
        q[17] = 3.0;
        comp.render(&device, &queue, &view, &q).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 16, 16).unwrap();
        assert!(pixel_at(&pixels, 16, 0, 8)[0] > 200);
        assert!(pixel_at(&pixels, 16, 8, 8)[1] > 200);
        assert!(pixel_at(&pixels, 16, 15, 8)[2] > 200);

        // Edge stop = 0.0 (mid -> end)
        q[17] = 1.0;
        q[18] = 0.0;
        comp.render(&device, &queue, &view, &q).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 16, 16).unwrap();
        assert!(pixel_at(&pixels, 16, 8, 0)[1] > 220);
        assert!(pixel_at(&pixels, 16, 8, 15)[2] > 220);
        assert_eq!(pixel_at(&pixels, 16, 8, 0)[3], 255);

        // Edge stop = 1.0 (start -> mid)
        q[18] = 1.0;
        comp.render(&device, &queue, &view, &q).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 16, 16).unwrap();
        assert!(pixel_at(&pixels, 16, 8, 0)[0] > 220);
        assert!(pixel_at(&pixels, 16, 8, 15)[1] > 220);
        assert_eq!(pixel_at(&pixels, 16, 8, 15)[3], 255);
    }

    #[test]
    fn time_mask_normal_invert_zero_duration_and_destination_in_out() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (target, view) = create_target(&device, 4, 1);

        let tex = comp.texture(&device, 1, 4, 1).unwrap();
        let mask_data: [u8; 16] = [0, 0, 0, 255, 85, 0, 0, 255, 170, 0, 0, 255, 255, 0, 0, 255];
        upload_rgba(&queue, tex, 4, 1, &mask_data);

        let base = quad(0.0, 0.0, 1.0, 1.0);
        let mut mask = quad(0.0, 0.0, 1.0, 1.0);
        mask[12] = 1.0;
        mask[13] = 2.0; // destination-in
        mask[16] = 1.0; // nearest
        mask[28] = 1.0; // normal mask
        mask[29] = 0.5; // time
        mask[30] = 0.4; // duration

        let data = flatten(&[base, mask]);
        comp.render(&device, &queue, &view, &data).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 1).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 0, 0), [255, 255, 255, 255], 2);
        assert_rgba_near(pixel_at(&pixels, 4, 1, 0), [96, 96, 96, 96], 4);
        assert_rgba_near(pixel_at(&pixels, 4, 2, 0), [0, 0, 0, 0], 2);
        assert_rgba_near(pixel_at(&pixels, 4, 3, 0), [0, 0, 0, 0], 2);

        // Inverted mask with destination-in
        mask[28] = 2.0;
        let data = flatten(&[base, mask]);
        comp.render(&device, &queue, &view, &data).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 1).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 0, 0), [0, 0, 0, 0], 2);
        assert_rgba_near(pixel_at(&pixels, 4, 1, 0), [159, 159, 159, 159], 4);
        assert_rgba_near(pixel_at(&pixels, 4, 2, 0), [255, 255, 255, 255], 2);
        assert_rgba_near(pixel_at(&pixels, 4, 3, 0), [255, 255, 255, 255], 2);

        // Normal mask with destination-out matches inverted destination-in
        mask[28] = 1.0;
        mask[13] = 3.0;
        let data = flatten(&[base, mask]);
        comp.render(&device, &queue, &view, &data).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 1).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 0, 0), [0, 0, 0, 0], 2);
        assert_rgba_near(pixel_at(&pixels, 4, 1, 0), [159, 159, 159, 159], 4);
        assert_rgba_near(pixel_at(&pixels, 4, 2, 0), [255, 255, 255, 255], 2);
        assert_rgba_near(pixel_at(&pixels, 4, 3, 0), [255, 255, 255, 255], 2);

        // Zero duration uses sharp step fallback without smoothstep UB
        mask[13] = 2.0;
        mask[30] = 0.0;
        let data = flatten(&[base, mask]);
        comp.render(&device, &queue, &view, &data).unwrap();
        let pixels = readback_texture_rgba8(&device, &queue, &target, 4, 1).unwrap();
        assert_rgba_near(pixel_at(&pixels, 4, 0, 0), [255, 255, 255, 255], 1);
        assert_rgba_near(pixel_at(&pixels, 4, 1, 0), [255, 255, 255, 255], 1);
        assert_rgba_near(pixel_at(&pixels, 4, 2, 0), [0, 0, 0, 0], 1);
        assert_rgba_near(pixel_at(&pixels, 4, 3, 0), [0, 0, 0, 0], 1);
    }

    #[test]
    fn instance_buffer_reuses_and_grows_on_larger_batches() {
        let Some((device, queue)) = device_and_queue() else {
            return;
        };
        let mut comp = Compositor::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        let (_target, view) = create_target(&device, 4, 4);

        let one = quad(0.0, 0.0, 1.0, 1.0);
        comp.render(&device, &queue, &view, &one).unwrap();
        let first = comp.instance_buf.as_ref().unwrap().clone();
        assert_eq!(first.size(), MIN_INSTANCE_BUFFER_BYTES);

        let two = flatten(&[one; 2]);
        comp.render(&device, &queue, &view, &two).unwrap();
        let second = comp.instance_buf.as_ref().unwrap().clone();
        assert_eq!(second, first);

        let large = flatten(&[one; 40]); // 40 * 128 = 5120 > 4096
        comp.render(&device, &queue, &view, &large).unwrap();
        let grown = comp.instance_buf.as_ref().unwrap().clone();
        assert!(grown.size() >= 5120);
        assert_eq!(grown.size(), 8192);
    }
}

#[test]
fn composition_shader_validates_before_device_creation() {
    let shader = wgpu::naga::front::wgsl::parse_str(include_str!("compose.wgsl")).unwrap();
    use wgpu::naga::valid::*;
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&shader)
        .unwrap();
}
