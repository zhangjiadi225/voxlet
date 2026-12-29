use super::*;
use image::{GrayImage, Luma, Rgb, RgbImage};
use std::path::PathBuf;
use voxlet_format::media::*;
use voxlet_sim::media::{ParticleFieldPlan, VisibleLayerPlan};

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "voxlet-media-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap().replace(':', "-")
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn layer(
        &self,
        id: &str,
        [w, h]: [u32; 2],
        pixel: impl Fn(u32, u32) -> [u8; 4],
    ) -> VisibleLayerPlan {
        let blob = |suffix| BlobRef {
            width: w,
            height: h,
            sha256: None,
            rel_path: format!("{id}-{suffix}.png"),
        };
        let color = blob("rgb");
        let alpha = blob("a");
        RgbImage::from_fn(w, h, |x, y| {
            let [r, g, b, _] = pixel(x, y);
            Rgb([r, g, b])
        })
        .save(self.0.join(&color.rel_path))
        .unwrap();
        GrayImage::from_fn(w, h, |x, y| Luma([pixel(x, y)[3]]))
            .save(self.0.join(&alpha.rel_path))
            .unwrap();
        VisibleLayerPlan {
            layer_id: id.into(),
            entity_id: id.into(),
            kind: LayerKind::Subject,
            blend: BlendMode::Over,
            z_order: 0,
            transform_2d: [1., 0., 0., 1., 0., 0.],
            opacity: 1.,
            visible: true,
            sample: LayerSample {
                rect: PixelRect {
                    x: 0,
                    y: 0,
                    width: w,
                    height: h,
                },
                color: Some(color),
                alpha: Some(alpha),
                visibility: Visibility::Visible,
                ..LayerSample::occluded(0)
            },
        }
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn renderer(budget: usize) -> Option<MediaRenderer> {
    match MediaRenderer::new_headless(budget) {
        Ok(r) => Some(r),
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping media test: no GPU adapter");
            None
        }
        Err(e) => panic!("{e}"),
    }
}
fn plan(canvas: [u32; 2], layers: Vec<VisibleLayerPlan>) -> MediaFramePlan {
    MediaFramePlan {
        frame_id: 0,
        pts: 0,
        canvas,
        layers,
        fields: vec![],
        color_space: ColorSpaceTag::Srgb,
        reconstruction_mode: ReconstructionMode::LayersLinear,
    }
}

#[test]
fn native_detail_alpha_and_subpixel_translation() {
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let dir = TestDir::new();
    let pixel = |x: u32, y: u32| {
        [
            if x.is_multiple_of(2) { 255 } else { 0 },
            61,
            201,
            [20, 128, 255][y as usize],
        ]
    };
    let mut plan = plan([13, 3], vec![dir.layer("fine", [13, 3], pixel)]);
    for space in [ColorSpaceTag::Srgb, ColorSpaceTag::Bt709] {
        plan.color_space = space;
        let (data, stats) = gpu
            .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
            .unwrap();
        assert_eq!(stats.layers_drawn, 1);
        assert_eq!(stats.composite_layers, 1);
        for (i, v) in data.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(*v, pixel(i as u32 % 13, i as u32 / 13));
        }
    }
    plan.layers[0].transform_2d[4] = 0.5;
    let (data, _) = gpu
        .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
        .unwrap();
    assert!(data[4].abs_diff(180) <= 1); // half intensity in linear BT.709
    assert_eq!(data[3], 10); // half coverage at the left crop edge
    plan.reconstruction_mode = ReconstructionMode::SourceReference;
    let source = dir.0.join("fine-rgb.png");
    let (rgba, stats) = gpu
        .render_plan_to_rgba8(&dir.0, &plan, Some(&source), MediaBackdrop::Transparent)
        .unwrap();
    assert_eq!(stats.source_ref_layers, 1);
    assert_eq!(stats.composite_layers, 0);
    assert_eq!(rgba, image::open(source).unwrap().into_rgba8().into_raw());
}

#[test]
fn linear_blend_modes_sorted_and_emission() {
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let dir = TestDir::new();
    let below = dir.layer("below", [1, 1], |_, _| [128, 128, 128, 255]);
    let mut above = dir.layer("above", [1, 1], |_, _| [128, 128, 128, 128]);
    above.z_order = 1;
    let mut plan = plan([1, 1], vec![above, below]);
    let c = ((128.0_f32 / 255. + 0.055) / 1.055).powf(2.4);
    let s = c * 128. / 255.;
    for (mode, expected) in [
        (BlendMode::Over, c),
        (BlendMode::Add, c + s),
        (BlendMode::Screen, c + s - c * s),
    ] {
        plan.layers[0].blend = mode;
        let (data, _) = gpu
            .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
            .unwrap();
        let expected = ((1.055 * expected.powf(1. / 2.4) - 0.055) * 255.).round() as u8;
        assert_eq!(data, [expected, expected, expected, 255]);
    }
    plan.layers[0].blend = BlendMode::Add;
    plan.layers[0].sample.emission = plan.layers[0].sample.color.clone();
    let (data, _) = gpu
        .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
        .unwrap();
    assert!(data[0] > 180);
}

#[test]
fn gaussian_burst_is_deterministic_and_returns_exactly() {
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let dir = TestDir::new();
    let mut plan = plan(
        [32, 32],
        vec![dir.layer("dots", [32, 32], |x, y| {
            [
                255,
                150,
                50,
                if (10..22).contains(&x) && (10..22).contains(&y) {
                    255
                } else {
                    0
                },
            ]
        })],
    );
    plan.fields.push(ParticleFieldPlan {
        state: ParticleFieldState {
            layer_id: "dots".into(),
            amount: 0.,
            origin_px: [16., 16.],
            displacement_px: 16.,
            radius_px: 2.5,
            start_pts: 0,
            seed: 47,
            effect: FieldEffect::Burst,
        },
        spec: None,
        mix_factor: 0.,
    });
    let mut render = |p: &MediaFramePlan| {
        gpu.render_plan_to_rgba8(&dir.0, p, None, MediaBackdrop::Transparent)
            .unwrap()
    };
    let (initial, stats) = render(&plan);
    assert_eq!(stats.particles_drawn, 0);
    plan.fields[0].state.amount = 0.6;
    plan.fields[0].mix_factor = 0.648;
    let (burst, stats) = render(&plan);
    assert_eq!(stats.particles_drawn, 1024);
    assert_eq!(stats.gaussian_splat_layers, 1);
    assert_eq!(burst, render(&plan).0);
    assert!(burst
        .as_chunks::<4>()
        .0
        .iter()
        .zip(initial.as_chunks::<4>().0.iter())
        .any(|(a, b)| b[3] == 0 && (1..255).contains(&a[3])));
    let mask = BlobRef {
        rel_path: "mask.png".into(),
        sha256: None,
        width: 32,
        height: 32,
    };
    GrayImage::new(32, 32)
        .save(dir.0.join(&mask.rel_path))
        .unwrap();
    plan.fields[0].mix_factor = 1.;
    plan.fields[0].spec = Some(ParticleFieldSpec {
        sampling: ParticleSampling::Stride(3),
        mask: Some(mask),
        radius_px: 2.5,
        seed: 3,
        opacity: 1.,
    });
    let (masked, stats) = render(&plan);
    assert_eq!(stats.particles_drawn, 121);
    assert!(masked.iter().all(|c| *c == 0));
    plan.fields[0].spec.as_mut().unwrap().mask = None;
    for effect in [
        FieldEffect::Disturb,
        FieldEffect::Vortex,
        FieldEffect::Reform,
    ] {
        plan.fields[0].state.effect = effect;
        plan.pts = 100;
        let active = render(&plan).0;
        assert_ne!(active, masked);
        plan.pts = 400;
        assert_ne!(active, render(&plan).0);
    }
    plan.fields[0].state.amount = 0.;
    plan.fields[0].mix_factor = 0.;
    assert_eq!(render(&plan).0, initial);
    plan.fields.clear();
    assert_eq!(render(&plan).0, initial);
}

#[test]
fn lru_evicts_cold_frames_before_upload() {
    let Some(mut gpu) = renderer(32) else { return };
    let dir = TestDir::new();
    let mut plan = plan(
        [2, 2],
        vec![dir.layer("tile", [2, 2], |_, _| [10, 20, 30, 255])],
    );
    for i in [0, 1, 0, 2, 0, 3, 0, 4] {
        plan.frame_id = i;
        plan.layers[0].sample.frame_id = i;
        let (rgba, stats) = gpu
            .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
            .unwrap();
        assert_eq!(rgba[0], 10);
        assert!(stats.pool_allocated_bytes <= 32 && stats.pool_peak_bytes <= 32);
    }
    assert_eq!(gpu.pool.peak_bytes(), 32);
    assert!(gpu.pool.contains_frame(0) && gpu.pool.contains_frame(4));
}

#[test]
fn dense_particle_field_reconstructs_full_canvas_faithfully() {
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let dir = TestDir::new();
    let pixel = |x: u32, y: u32| {
        [
            ((x * 19 + 12) % 256) as u8,
            ((y * 23 + 40) % 256) as u8,
            (((x + y) * 11 + 80) % 256) as u8,
            255,
        ]
    };
    let mut plan = plan([16, 12], vec![dir.layer("scene", [16, 12], pixel)]);
    plan.reconstruction_mode = ReconstructionMode::DenseParticleField;
    let (rgba, stats) = gpu
        .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Solid([0, 0, 0, 255]))
        .unwrap();
    assert_eq!(stats.particles_drawn, 16 * 12);
    assert_eq!(stats.aligned_dense_layers, 1);
    assert_eq!(stats.gaussian_splat_layers, 0);
    assert!(gpu.targets.as_ref().unwrap().scratch.is_none());
    assert_eq!(stats.layers_drawn, 1);
    let max_err = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .flat_map(|(i, got)| {
            let want = pixel(i as u32 % 16, i as u32 / 16);
            (0..4).map(move |c| got[c].abs_diff(want[c]))
        })
        .max()
        .unwrap_or(0);
    assert!(
        max_err <= 2,
        "dense Gaussian particle reconstruction drifted by {max_err}"
    );
}

#[test]
fn media_shader_validates_without_adapter() {
    use wgpu::naga::{front::wgsl, valid::*};
    let module = wgsl::parse_str(SHADER).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));

    // Automatic pipeline layouts only include resources used by each entry point.
    for (index, entry) in module.entry_points.iter().enumerate() {
        let bindings: Vec<_> = module
            .global_variables
            .iter()
            .filter(|(handle, _)| !info.get_entry_point(index)[*handle].is_empty())
            .map(|(_, var)| var.binding.as_ref().unwrap().binding)
            .collect();
        let expected: &[u32] = match entry.name.as_str() {
            "full" | "splat_fragment" | "splat_dense_fragment" => &[],
            "background" => &[0],
            "particles" | "resolve" | "output_rgba" => &[0, 1, 2],
            "layer" => &[0, 1, 2, 3, 4],
            "splat_vertex" => &[0, 1, 3, 4, 5],
            "splat_dense_vertex" => &[0, 1, 3],
            "splat_dense_aligned_fragment" => &[0, 1, 2, 3],
            name => panic!("unexpected entry {name}"),
        };
        assert_eq!(bindings, expected, "{}", entry.name);
    }
    #[cfg(target_os = "macos")]
    {
        use wgpu::naga::back::msl;
        let options = msl::Options {
            lang_version: (2, 0),
            ..Default::default()
        };
        let (_, translation) =
            msl::write_string(&module, &info, &options, &Default::default()).unwrap();
        for name in translation.entry_point_names {
            name.unwrap();
        }
    }
}

#[test]
fn aligned_dense_matches_gaussian_bytes_with_emission_and_clipping() {
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let dir = TestDir::new();
    let mut layer = dir.layer("front", [10, 7], |x, y| {
        [
            (x * 25) as u8,
            (y * 37) as u8,
            83,
            [0, 64, 180, 255][x as usize % 4],
        ]
    });
    layer.sample.rect.x = 2;
    layer.sample.rect.y = -1;
    layer.transform_2d[4] = -3.;
    layer.transform_2d[5] = 3.;
    layer.opacity = 0.625;
    let mut glow = layer.sample.color.clone().unwrap();
    glow.rel_path = "glow.png".into();
    image::RgbaImage::from_pixel(10, 7, image::Rgba([105, 35, 11, 127]))
        .save(dir.0.join(&glow.rel_path))
        .unwrap();
    layer.sample.emission = Some(glow);
    let mut plan = plan([13, 8], vec![layer]);
    plan.reconstruction_mode = ReconstructionMode::DenseParticleField;
    let backdrop = MediaBackdrop::Solid([31, 97, 159, 193]);
    for space in [ColorSpaceTag::Srgb, ColorSpaceTag::Bt709] {
        plan.color_space = space;
        for blend in [BlendMode::Over, BlendMode::Add, BlendMode::Screen] {
            plan.layers[0].blend = blend;
            let (aligned, stats) = gpu
                .render_plan_to_rgba8(&dir.0, &plan, None, backdrop)
                .unwrap();
            assert_eq!((stats.aligned_dense_layers, stats.particles_drawn), (1, 70));

            // Override just the selected draw, leaving the exact same transform,
            // planes, radius and sampling grid for the two-pass reference.
            let mut reference = decode_plan_planes(&dir.0, &plan, None).unwrap();
            reference.layers[0].draw = LayerDraw::Dense {
                stride: 1,
                radius_px: 0.95,
            };
            gpu.enqueue_plan(reference, backdrop).unwrap();
            let (_, splat, stats) = gpu.recv_completed_frame().unwrap();
            assert_eq!(
                (stats.gaussian_splat_layers, stats.particles_drawn),
                (1, 70)
            );
            for (index, (got, want)) in aligned
                .as_chunks::<4>()
                .0
                .iter()
                .zip(splat.as_chunks::<4>().0)
                .enumerate()
            {
                for ch in 0..4 {
                    assert!(
                        got[ch].abs_diff(want[ch]) <= 1,
                        "{space:?} {blend:?} pixel {index}: got {got:?}, want {want:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn dense_selection_checks_transform_radius_stride_and_displacement() {
    let dir = TestDir::new();
    let mut plan = plan(
        [9, 7],
        vec![dir.layer("dot", [9, 7], |_, _| [120, 40, 50, 255])],
    );
    plan.reconstruction_mode = ReconstructionMode::DenseParticleField;
    let draw = |plan: &MediaFramePlan| LayerDraw::for_layer(plan, &plan.layers[0]).unwrap();
    let mut gpu = renderer(DEFAULT_BUDGET_BYTES);
    let mut check = |plan: &MediaFramePlan, expected: LayerDraw, samples: usize| {
        assert_eq!(draw(plan), expected);
        if let Some(gpu) = &mut gpu {
            let (_, stats) = gpu
                .render_plan_to_rgba8(&dir.0, plan, None, MediaBackdrop::Transparent)
                .unwrap();
            assert_eq!(stats.particles_drawn, samples);
            assert_eq!(stats.gaussian_splat_layers, 1);
            assert_eq!(stats.aligned_dense_layers, 0);
            assert!(gpu.targets.as_ref().unwrap().scratch.is_some());
        }
    };
    plan.layers[0].transform_2d = [1., 0.000001, 0., 1., -2.00001, 3.];
    assert_eq!(draw(&plan), LayerDraw::AlignedDense);
    for transform in [
        [1., 0., 0., 1., 0.5, 0.],
        [1., 0., 0., 1., 0., -0.25],
        [1.25, 0., 0., 1., 0., 0.],
        [0., 1., -1., 0., 7., 0.],
    ] {
        plan.layers[0].transform_2d = transform;
        check(
            &plan,
            LayerDraw::Dense {
                stride: 1,
                radius_px: 0.95,
            },
            63,
        );
    }
    plan.layers[0].transform_2d = [1., 0., 0., 1., 0., 0.];
    plan.fields.push(ParticleFieldPlan {
        state: ParticleFieldState {
            layer_id: "dot".into(),
            amount: 1.,
            origin_px: [0.; 2],
            displacement_px: 0.,
            radius_px: 1.,
            start_pts: 0,
            seed: 1,
            effect: FieldEffect::Burst,
        },
        spec: None,
        mix_factor: 1.,
    });
    for radius_px in [1., 1.5] {
        plan.fields[0].state.radius_px = radius_px;
        check(
            &plan,
            LayerDraw::Dense {
                stride: 1,
                radius_px,
            },
            63,
        );
    }
    plan.fields[0].state.radius_px = 0.95;
    assert_eq!(draw(&plan), LayerDraw::AlignedDense);
    plan.fields[0].spec = Some(ParticleFieldSpec {
        sampling: ParticleSampling::Stride(2),
        radius_px: 0.95,
        opacity: 1.,
        mask: None,
        seed: 0,
    });
    check(
        &plan,
        LayerDraw::Dense {
            stride: 2,
            radius_px: 0.95,
        },
        20,
    );
    plan.fields[0].spec = None;
    plan.fields[0].state.displacement_px = 1.;
    check(&plan, LayerDraw::Field(0), 63);
}

#[test]
fn ring_reuses_slots_preserves_submission_order_and_survives_resize() {
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let dir = TestDir::new();
    let mut plan = plan([65, 3], vec![]);
    for _ in 0..2 {
        gpu.render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
            .unwrap();
    }
    let sync = gpu.readback.buffers();
    assert_eq!(sync.len(), 1);
    let ids = [10u32, 3, 42, 1, 19, 21];
    let mut slots = Vec::new();
    let mut times = Vec::new();
    for (i, id) in ids.into_iter().enumerate() {
        plan.frame_id = id;
        let decoded = decode_plan_planes(&dir.0, &plan, None).unwrap();
        times.push(decoded.decode_ms);
        gpu.enqueue_plan(decoded, MediaBackdrop::Solid([id as u8, 128, 205, 255]))
            .unwrap();
        if i == 2 {
            assert_eq!(gpu.in_flight_frames(), 3);
            slots = gpu.readback.buffers();
            assert!(slots.contains(&sync[0]));
            assert!(gpu
                .enqueue_plan(
                    decode_plan_planes(&dir.0, &plan, None).unwrap(),
                    MediaBackdrop::Transparent
                )
                .is_err());
            assert!(gpu
                .render_plan_to_rgba8(&dir.0, &plan, None, MediaBackdrop::Transparent)
                .is_err());
        }
        if i >= 2 {
            let (actual, pixels, stats) = gpu.recv_completed_frame().unwrap();
            assert_eq!(actual, ids[i - 2]);
            assert_eq!(stats.decode_ms, times[i - 2]);
            assert!(stats.upload_ms >= 0. && stats.gpu_submit_ms > 0. && stats.readback_ms > 0.);
            assert_eq!(pixels, [actual as u8, 128, 205, 255].repeat(65 * 3));
        }
    }
    assert_eq!(slots.len(), 3);
    assert!(gpu.readback.buffers().iter().all(|b| slots.contains(b)));
    plan.canvas = [7, 2];
    plan.frame_id = 77;
    gpu.enqueue_plan(
        decode_plan_planes(&dir.0, &plan, None).unwrap(),
        MediaBackdrop::Transparent,
    )
    .unwrap();
    assert!(gpu.readback.buffers().iter().any(|b| !slots.contains(b)));
    for (id, size) in [(19, [65, 3]), (21, [65, 3]), (77, [7, 2])] {
        let (actual, pixels, stats) = gpu.recv_completed_frame().unwrap();
        assert_eq!(actual, id);
        assert_eq!([stats.width, stats.height], size);
        assert_eq!(pixels.len(), (size[0] * size[1] * 4) as usize);
    }
    assert_eq!(gpu.in_flight_frames(), 0);
    assert!(gpu.recv_completed_frame().is_err());
    // Abort an outstanding map without receiving it.
    gpu.enqueue_plan(
        decode_plan_planes(&dir.0, &plan, None).unwrap(),
        MediaBackdrop::Transparent,
    )
    .unwrap();
    let device = gpu.device.clone();
    drop(gpu);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

#[test]
fn decode_checks_relative_paths_and_only_reads_visible_planes() {
    let dir = TestDir::new();
    let mut p = plan(
        [2, 1],
        vec![dir.layer("tile", [2, 1], |_, _| [12, 34, 56, 127])],
    );
    let valid = p.layers[0].sample.clone();
    for path in [
        "../tile-a.png",
        "/tile-a.png",
        "a\\tile-a.png",
        "c:tile-a.png",
    ] {
        p.layers[0].sample.alpha.as_mut().unwrap().rel_path = path.into();
        assert!(
            matches!(decode_plan_planes(&dir.0, &p, None), Err(GpuError::Media(e)) if e.contains("relative"))
        );
    }
    p.layers[0].visible = false;
    assert!(decode_plan_planes(&dir.0, &p, None)
        .unwrap()
        .layers
        .is_empty());
    p.layers[0].visible = true;
    p.layers[0].sample = valid;
    p.layers[0].sample.alpha = p.layers[0].sample.color.clone();
    assert!(
        matches!(decode_plan_planes(&dir.0, &p, None), Err(GpuError::Media(e)) if e.contains("Alpha8"))
    );
}

#[cfg(unix)]
#[test]
fn decode_rejects_symlinks_in_planes_and_source_frames() {
    use std::os::unix::fs::symlink;
    let dir = TestDir::new();
    let mut p = plan(
        [2, 1],
        vec![dir.layer("tile", [2, 1], |_, _| [12, 34, 56, 127])],
    );
    symlink(&dir.0, dir.0.join("linked")).unwrap();
    symlink("tile-a.png", dir.0.join("alias.png")).unwrap();
    p.layers[0].sample.alpha.as_mut().unwrap().rel_path = "alias.png".into();
    assert!(
        matches!(decode_plan_planes(&dir.0, &p, None), Err(GpuError::Media(e)) if e.contains("link"))
    );
    p.layers[0].sample.alpha = None;
    p.layers[0].sample.color.as_mut().unwrap().rel_path = "linked/tile-rgb.png".into();
    assert!(
        matches!(decode_plan_planes(&dir.0, &p, None), Err(GpuError::Media(e)) if e.contains("link"))
    );
    p.reconstruction_mode = ReconstructionMode::SourceReference;
    let path = dir.0.join("linked/tile-rgb.png");
    assert!(
        matches!(decode_plan_planes(&dir.0, &p, Some(&path)), Err(GpuError::Media(e)) if e.contains("link"))
    );
}

#[test]
fn predecoded_inputs_share_file_cache_and_survive_removal() {
    let dir = TestDir::new();
    let p = plan(
        [2, 1],
        vec![dir.layer("tile", [2, 1], |_, _| [12, 34, 56, 127])],
    );
    let same = decode_plan_planes(&dir.0, &p, None).unwrap();
    let original_plane = &same.layers[0].color;
    assert_eq!(original_plane.rgba.as_raw(), &[12, 34, 56, 127].repeat(2));
    let repeated = decode_plan_planes(&dir.0, &p, None).unwrap();
    assert_eq!(original_plane.identity, repeated.layers[0].color.identity);

    // A different matte at the same revision must invalidate the cached color.
    let mut new_plan = p.clone();
    new_plan.layers[0].sample.alpha = dir
        .layer("opaque", [2, 1], |_, _| [0, 0, 0, 255])
        .sample
        .alpha;
    let changed = decode_plan_planes(&dir.0, &new_plan, None).unwrap();
    assert_ne!(original_plane.identity, changed.layers[0].color.identity);
    let Some(mut gpu) = renderer(DEFAULT_BUDGET_BYTES) else {
        return;
    };
    let key = MediaTextureKey {
        asset_revision: 0,
        layer_id: "tile".into(),
        frame_id: 0,
        plane: TexturePlane::Color,
    };
    let (expected, _) = gpu
        .render_plan_to_rgba8(&dir.0, &p, None, MediaBackdrop::Transparent)
        .unwrap();
    let original = gpu.pool.cached_view(&key);
    gpu.enqueue_plan(same, MediaBackdrop::Transparent).unwrap();
    assert_eq!(gpu.recv_completed_frame().unwrap().1, expected);
    assert_eq!(gpu.pool.cached_view(&key), original);

    // Including a cache miss: upload must neither stat nor reopen either file.
    std::fs::remove_file(dir.0.join("tile-rgb.png")).unwrap();
    std::fs::remove_file(dir.0.join("opaque-a.png")).unwrap();
    gpu.enqueue_plan(changed, MediaBackdrop::Transparent)
        .unwrap();
    assert_eq!(
        gpu.recv_completed_frame().unwrap().1,
        [12, 34, 56, 255].repeat(2)
    );
    assert_ne!(gpu.pool.cached_view(&key), original);
    assert_eq!(gpu.pool.allocated_bytes(), 8);
}
