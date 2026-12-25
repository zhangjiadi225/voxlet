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
    let (rgba, _) = gpu
        .render_plan_to_rgba8(&dir.0, &plan, Some(&source), MediaBackdrop::Transparent)
        .unwrap();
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
            name => panic!("unexpected entry {name}"),
        };
        assert_eq!(bindings, expected, "{}", entry.name);
    }
    #[cfg(target_os = "macos")]
    {
        use wgpu::naga::back::msl;
        let (_, translation) =
            msl::write_string(&module, &info, &Default::default(), &Default::default()).unwrap();
        for name in translation.entry_point_names {
            name.unwrap();
        }
    }
}
