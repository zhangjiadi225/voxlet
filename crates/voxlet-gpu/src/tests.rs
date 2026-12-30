use super::*;
use voxlet_format::{
    ActorBehavior, BoneVisual, BundleMetadata, CameraPreset, CardFacing, EnvironmentSpec, LoopMode,
    MaterialPalette, MotionClip3D, RigBoneSpec, RigTemplate, SceneActorSpec, SurfaceMode,
};
use voxlet_sim::packet::HostPacket;
use voxlet_sim::VoxletSimulation;

#[cfg(not(target_arch = "wasm32"))]
mod picking_3d;
mod staging;
mod surface_drivers;

pub(super) fn make_card_test_bundle() -> VoxletWorldBundle {
    let mut rgba = vec![0u8; 16 * 16 * 4];
    for y in 2..14 {
        for x in 3..13 {
            let idx = (y * 16 + x) * 4;
            // Distinct dark eye band around y=4..6 (uv.y ~ 0.25..0.38)
            let col = if (4..=5).contains(&y) && (x == 6 || x == 9) {
                [20, 20, 30, 255]
            } else {
                [235, 195, 165, 255]
            };
            rgba[idx..idx + 4].copy_from_slice(&col);
        }
    }
    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "gpu_ffd_overlay_test".into(),
            title: "GPU FFD & Overlay Test".into(),
            author: "test".into(),
            description: String::new(),
        },
        palette: MaterialPalette {
            name: "default".into(),
            slots: Vec::new(),
        },
        environment: EnvironmentSpec::default(),
        chunks: Vec::new(),
        bricks: Vec::new(),
        cards: vec![PixelCardAsset {
            id: "hero_card".into(),
            width: 16,
            height: 16,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: Vec::new(),
            rgba_frames: vec![rgba],
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        }],
        placed_cards: Vec::new(),
        rigs: vec![RigTemplate {
            id: "hero_rig".into(),
            bones: vec![RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id: "hero_card".into(),
                    size_voxels: [16.0, 16.0],
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: Vec::new(),
            }],
            walk_reference_speed: 12.0,
            sockets: Vec::new(),
            extensions: None,
        }],
        splines: Vec::new(),
        actors: vec![SceneActorSpec {
            id: "pet_0".into(),
            role_tag: "agent".into(),
            rig_id: "hero_rig".into(),
            initial_position: [0.0, 0.0, 0.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 1,
            palette_remap: Vec::new(),
            visual_overrides: Vec::new(),
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset {
            id: "hero".into(),
            name: "Hero".into(),
            target: [0.0, 0.0, 10.0],
            yaw_rad: 0.0,
            pitch_rad: 0.2,
            ortho_height_voxels: 42.0,
        }],
        scroll_tour: Vec::new(),
        surfels: Vec::new(),
        surfel_bindings: Vec::new(),
    }
}

pub(super) fn new_headless_or_skip(pixel_upscale: u32) -> Option<VoxletGpuRenderer> {
    match VoxletGpuRenderer::new_headless(pixel_upscale) {
        Ok(renderer) => Some(renderer),
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping headless GPU test: no compatible wgpu adapter available");
            None
        }
        Err(err) => {
            panic!("headless wgpu renderer and WGSL shader compilation should succeed: {err:?}")
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn intermediate_steps_keep_output_resolution_without_consuming_readbacks() {
    let Some(mut renderer) = new_headless_or_skip(2) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.transparent_bg = true;
    renderer.try_upload_bundle(&sim.bundle).unwrap();
    let mut video = HeadlessFramePipeliner::new(&renderer, 128, 96);
    let visible = sim.evaluate_snapshot();
    while !video.is_full() {
        video
            .submit_frame(&mut renderer, &sim.bundle, &visible)
            .unwrap();
    }
    let pending = video.in_flight();
    let mut empty = sim.step(25.);
    empty.card_instances.clear();
    let stats = video.advance_frame(&mut renderer, &sim.bundle, &empty);
    assert_eq!((stats.virtual_width, stats.virtual_height), (64, 48));
    assert_eq!(video.in_flight(), pending);
    for _ in 0..pending {
        let (pixels, _) = video.recv_oldest(&renderer).unwrap();
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    }
    video
        .submit_frame(&mut renderer, &sim.bundle, &empty)
        .unwrap();
    let (pixels, _) = video.recv_oldest(&renderer).unwrap();
    assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
}

#[test]
fn surfel_shaders_validate_without_adapter() {
    use wgpu::naga::{front::wgsl, valid::*};

    // Validate the exact modules used by the pipeline layouts, including the
    // combined brick, card, chunk and composite shader.
    for source in [
        pipelines::unified_wgsl().as_ref(),
        pipelines::HAND_DRAWN_WGSL_SOURCE,
        pipelines::surfel_wgsl().as_ref(),
        pipelines::PARTICLE_EMITTER_WGSL_SOURCE,
        pipelines::VIEW_EFFECTS_WGSL_SOURCE,
        pipelines::ACTOR_PREPARE_WGSL_SOURCE,
        pipelines::ACTOR_PARTICLES_WGSL_SOURCE,
        pipelines::SURFEL_PRETRANSFORMED_WGSL_SOURCE,
        pipelines::surfel_morph_wgsl().as_ref(),
        pipelines::SURFEL_EWA_RESOLVE_WGSL_SOURCE,
    ] {
        let module =
            wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        #[cfg(target_os = "macos")]
        {
            use wgpu::naga::back::msl;
            // Naga's default MSL 1.0 cannot express the vertex instance index.
            let options = msl::Options {
                lang_version: (2, 0),
                ..Default::default()
            };
            let (_, translated) =
                msl::write_string(&module, &info, &options, &Default::default()).unwrap();
            for entry in translated.entry_point_names {
                entry.unwrap();
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = info;
    }
}

#[test]
fn voxel_pool_streams_indexed_frames_and_checks_both_padded_limits() {
    let mut bundle = make_card_test_bundle();
    let card = &mut bundle.cards[0];
    card.width = 3;
    card.height = 1;
    card.rgba_frames.clear();
    card.card_palette = vec![[0; 4], [42, 22, 11, 128]];
    card.indexed_delta_frames = vec![vec![0, 1, 0], vec![1, 0, 1]];
    let mut limits = wgpu::Limits {
        max_buffer_size: 1032,
        max_storage_buffer_binding_size: 1032,
        ..Default::default()
    };
    let mut upload =
        VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits, INDEXED_CARD_RESIDENT_THRESHOLD)
            .unwrap();
    assert_eq!(upload.pool_bytes.len(), 1032);
    assert_eq!(&upload.pool_bytes[4..8], &[42, 22, 11, 128]);
    assert_eq!(&upload.pool_bytes[1024..], &[0, 1, 0, 1, 1, 1, 0, 0]);
    let meta = &mut upload.card_frame_offsets[0];
    assert_eq!(meta.frame_offsets, [1024, 1027]);
    let card = &bundle.cards[0];
    let mut frames = meta.accessor.as_mut().unwrap().frames(card);
    let [a, b] = resolve_card_frame_rgba8(&bundle, card, Some(&mut frames), [1, 0]).unwrap();
    let expected = card.decode_all_true_color_frames_rgba();
    assert_eq!(a.as_ref(), expected[1]);
    assert_eq!(b.as_ref(), expected[0]);

    for (storage, buffer) in [(1031, 1032), (1032, 1031)] {
        limits.max_storage_buffer_binding_size = storage;
        limits.max_buffer_size = buffer;
        assert!(matches!(
            VoxletGpuRenderer::prepare_voxel_pool(
                &bundle,
                &limits,
                INDEXED_CARD_RESIDENT_THRESHOLD
            ),
            Err(GpuError::PoolTooLarge {
                bytes: 1032,
                limit: 1031
            })
        ));
    }
    bundle.cards[0].width = u16::MAX;
    bundle.cards[0].height = u16::MAX;
    assert!(matches!(
        VoxletGpuRenderer::prepare_voxel_pool(
            &bundle,
            &wgpu::Limits::default(),
            INDEXED_CARD_RESIDENT_THRESHOLD
        ),
        Err(GpuError::PoolTooLarge { .. })
    ));
    bundle.cards.clear();
    let empty =
        VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits, INDEXED_CARD_RESIDENT_THRESHOLD)
            .unwrap();
    assert_eq!(empty.pool_bytes, [0; 16]);
}

fn indexed_animation() -> VoxletWorldBundle {
    let mut bundle = make_card_test_bundle();
    let card = &mut bundle.cards[0];
    card.width = 3;
    card.height = 1;
    card.rgba_frames.clear();
    card.card_palette = (0..=12)
        .map(|i| [i * 20, 60, 255 - i * 20, if i == 0 { 0 } else { 255 }])
        .collect();
    card.indexed_delta_frames = (1..=12)
        .map(|i| vec![(i - 1) ^ i, 0, (i - 1) ^ i])
        .collect();
    bundle
}

#[test]
fn indexed_pages_align_pin_seek_and_respect_padded_limits() {
    let mut bundle = indexed_animation();
    let limits = wgpu::Limits::default();
    let resident = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits, 36).unwrap();
    assert!(resident.card_frame_offsets[0].pages.is_none());
    let mut upload = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits, 35).unwrap();
    assert_eq!(upload.pool_bytes.len(), 1024 + 8 * 4);
    let meta = &mut upload.card_frame_offsets[0];
    let card = &bundle.cards[0];
    for i in 0..8 {
        let mut writes = 0;
        let offsets = meta
            .resolve_pair([i, i], |offset, frame| {
                assert_eq!(offset, 1024 + i as u32 * 4);
                assert_eq!(frame, i);
                writes += 1;
            })
            .unwrap();
        meta.with_page(card, i, |plane| {
            assert_eq!(plane, [i as u8 + 1, 0, i as u8 + 1, 0])
        });
        assert_eq!(offsets[0], offsets[1]);
        assert_eq!(writes, 1);
    }
    // Frame 0 is oldest but pinned. 8 must evict frame 1 instead.
    let pair = meta
        .resolve_pair([8, 0], |offset, frame| {
            assert_eq!(offset, 1028);
            assert_eq!(frame, 8);
        })
        .unwrap();
    assert_eq!(pair, [1028, 1024]);
    assert_eq!(
        meta.resolve_pair([0, 8], |_, _| panic!("cache hit")),
        Some([1024, 1028])
    );
    assert_eq!(
        meta.resolve_pair([2, 1], |offset, frame| {
            assert_eq!(offset, 1036);
            assert_eq!(frame, 1);
        }),
        Some([1032, 1036])
    );
    meta.with_page(card, 1, |plane| assert_eq!(plane, [2, 0, 2, 0]));
    let small = wgpu::Limits {
        max_buffer_size: 1055,
        ..limits
    };
    assert!(matches!(
        VoxletGpuRenderer::prepare_voxel_pool(&bundle, &small, 0),
        Err(GpuError::PoolTooLarge {
            bytes: 1056,
            limit: 1055
        })
    ));
    bundle.cards[0].indexed_delta_frames.truncate(8);
    let short = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &small, 0).unwrap();
    assert!(short.card_frame_offsets[0].pages.is_none());
    assert_eq!(short.pool_bytes.len(), 1024 + 8 * 3);
}

#[test]
fn shatter_indices_match_shader_alpha_and_material_rules() {
    let mut bundle = indexed_animation();
    let mut upload =
        VoxletGpuRenderer::prepare_voxel_pool(&bundle, &wgpu::Limits::default(), 0).unwrap();
    let meta = &mut upload.card_frame_offsets[0];
    let card = &mut bundle.cards[0];
    assert_eq!(opaque_pixel_indices(card, meta, 11).unwrap(), [0, 2]);
    card.indexed_delta_frames.clear();
    card.rgba_frames = vec![vec![0, 0, 0, 127, 0, 0, 0, 128, 0, 0, 0, 255]];
    assert_eq!(opaque_pixel_indices(card, meta, 0).unwrap(), [1, 2]);
    card.rgba_frames.clear();
    card.frames = vec![vec![1, 0, 5]];
    assert_eq!(opaque_pixel_indices(card, meta, 0).unwrap(), [0, 2]);
}

#[test]
fn headless_gpu_shared_indexed_animation_pages_match_resident_blends_and_shatter() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let bundle = indexed_animation();
    let mut snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    let ci = snap.card_instances[0];
    snap.card_instances = (0..6)
        .map(|i| {
            let mut instance = ci;
            instance.anchor_world.x = -25.0 + 10.0 * i as f32;
            instance.size_voxels = glam::Vec2::new(9.0, 5.0);
            instance.prev_frame_index = i * 2;
            instance.frame_index = i * 2 + 1;
            instance.frame_blend = 0.43;
            instance
        })
        .collect();
    let render = |renderer: &mut VoxletGpuRenderer, snap: &SimFrameSnapshot| {
        let (pixels, stats) = renderer
            .render_rgba8_frame(&bundle, snap, 256, 128)
            .unwrap();
        assert_eq!(stats.card_instances, 6);
        assert_eq!(stats.voxel_pool_bytes, renderer.voxel_pool_sbuf.size());
        pixels
    };
    renderer.try_upload_bundle(&bundle).unwrap();
    let baseline = render(&mut renderer, &snap);
    let mut burst = snap.clone();
    burst.shatter_amount = 0.45;
    let shattered = render(&mut renderer, &burst);
    assert_ne!(baseline, shattered);
    renderer.indexed_card_resident_threshold = 0;
    renderer.try_upload_bundle(&bundle).unwrap();
    assert_eq!(renderer.voxel_pool_sbuf.size(), 1056);
    assert_eq!(render(&mut renderer, &snap), baseline);
    assert_eq!(render(&mut renderer, &burst), shattered);
    let cached = renderer.shatter_cache.entries[&(0, 1)].buffer.clone();
    assert_eq!(cached.size(), 2 * 4);
    burst.shatter_mode = 1;
    assert_ne!(render(&mut renderer, &burst), shattered);
    assert_eq!(renderer.shatter_cache.entries[&(0, 1)].buffer, cached);
    assert_eq!(render(&mut renderer, &snap), baseline);
}

#[test]
fn projected_plane_keeps_its_uvs_through_clip_changes_shatter_and_implode() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = indexed_animation();
    bundle.cards[0].facing = CardFacing::FixedPlane;
    gpu.try_upload_bundle(&bundle).unwrap();
    let mut snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    snap.transparent_bg = true;
    let draw = |gpu: &mut VoxletGpuRenderer, frame: &SimFrameSnapshot| {
        gpu.render_rgba8_frame(&bundle, frame, 96, 96).unwrap().0
    };
    // The first texel changes colour across clips. The centre stays transparent.
    gpu.set_card_uv_projection("hero_card", &[0.; 8]).unwrap();
    let source = draw(&mut gpu, &snap);
    snap.card_instances[0].frame_index = 11;
    snap.card_instances[0].frame_blend = 0.4;
    let blend = draw(&mut gpu, &snap);
    assert_ne!(blend, source);
    snap.card_instances[0].is_cross_clip_morph = true;
    assert_eq!(draw(&mut gpu, &snap), blend);
    snap.card_instances[0].frame_blend = 0.;
    assert_eq!(draw(&mut gpu, &snap), source);
    snap.card_instances[0].frame_blend = 0.4;
    snap.shatter_amount = 0.45;
    for mode in [0, 1] {
        snap.shatter_mode = mode;
        assert_eq!(draw(&mut gpu, &snap), blend);
    }
    assert!(gpu.shatter_cache.entries.is_empty() && gpu.morph_cache.entries.is_empty());
    let centre = [0., 0., 0.5, 0., 0., 0.5, 0., 0.];
    gpu.set_card_uv_projection("hero_card", &centre).unwrap();
    for amount in [0.45, 0.] {
        snap.shatter_amount = amount;
        assert!(draw(&mut gpu, &snap)
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[3] == 0));
    }
    let live = gpu
        .render_observation(&bundle, &snap, [96, 96], 1, true)
        .unwrap()
        .0;
    assert!(live.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    let reference = gpu
        .render_observation(&bundle, &snap, [96, 96], 1, false)
        .unwrap()
        .0;
    assert!(reference.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    gpu.set_card_uv_projection("hero_card", &[]).unwrap();
    assert_eq!(draw(&mut gpu, &snap), reference);
    assert!(gpu.morph_cache.entries.contains_key(&(0, 0, 11)));
}

#[test]
fn projected_shared_material_cards_blend_color_and_preserve_air() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = make_card_test_bundle();
    for (index, rgba) in [(1, [240, 22, 28, 255]), (2, [22, 28, 240, 255])] {
        bundle.palette.set_slot(
            index,
            voxlet_format::MaterialSlot {
                albedo_rgba: rgba,
                night_rgba: rgba,
                ..Default::default()
            },
        );
    }
    let card = &mut bundle.cards[0];
    card.facing = CardFacing::FixedPlane;
    card.rgba_frames.clear();
    card.frames = vec![vec![1; 256], vec![2; 256], vec![0; 256]];
    gpu.try_upload_bundle(&bundle).unwrap();
    let mut snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    snap.transparent_bg = true;
    let mut draw = |gpu: &mut VoxletGpuRenderer, from, to, blend, morph| {
        let card = &mut snap.card_instances[0];
        card.prev_frame_index = from;
        card.frame_index = to;
        card.frame_blend = blend;
        card.is_cross_clip_morph = morph;
        gpu.render_rgba8_frame(&bundle, &snap, 96, 96).unwrap().0
    };
    gpu.set_card_uv_projection("hero_card", &[0.; 8]).unwrap();
    let source = draw(&mut gpu, 0, 1, 0., true);
    let target = draw(&mut gpu, 0, 1, 1., true);
    let mixed = draw(&mut gpu, 0, 1, 0.25, true);
    assert!(source != target && mixed != source && mixed != target);
    assert!(draw(&mut gpu, 0, 2, 0.25, true) == source);
    assert!(draw(&mut gpu, 2, 1, 0.75, true) == target);
    for (from, to, blend) in [(0, 2, 0.75), (2, 1, 0.25)] {
        let air = draw(&mut gpu, from, to, blend, true);
        assert!(air.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    }

    // The non-projected shared-palette path keeps its discrete frame selection.
    gpu.set_card_uv_projection("hero_card", &[]).unwrap();
    assert!(draw(&mut gpu, 0, 1, 0.25, false) == target);
}

#[test]
fn projected_planes_and_shattering_cards_share_a_paged_draw_in_scene_order() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = indexed_animation();
    bundle.cards[0].facing = CardFacing::FixedPlane;
    let mut other = bundle.cards[0].clone();
    other.id = "ordinary".into();
    bundle.cards.push(other);
    let mut snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    let mut plane = snap.card_instances[0];
    snap.card_instances.clear();
    snap.shatter_amount = 0.35;
    // Both assets exceed the eight-page window. Only the plane needs both frames.
    for i in 0..10 {
        plane.anchor_world.x = -31.5 + 7. * i as f32;
        plane.size_voxels = glam::Vec2::new(6., 4.);
        plane.prev_frame_index = i;
        plane.frame_index = i + 1;
        plane.frame_blend = 0.4;
        plane.is_cross_clip_morph = true;
        let mut other = plane;
        other.card_index = 1;
        other.anchor_world.z += 12.;
        snap.card_instances.extend([plane, other]);
    }
    let render = |gpu: &mut VoxletGpuRenderer| {
        gpu.try_upload_bundle(&bundle).unwrap();
        gpu.set_card_uv_projection("hero_card", &[0.; 8]).unwrap();
        let (pixels, stats) = gpu.render_rgba8_frame(&bundle, &snap, 256, 128).unwrap();
        assert_eq!(stats.card_instances, 20);
        assert_eq!(gpu.shatter_cache.entries.len(), 10);
        assert!(gpu.shatter_cache.entries.keys().all(|&(card, _)| card == 1));
        pixels
    };
    let resident = render(&mut gpu);
    for card in [0, 1] {
        let mut single = snap.clone();
        single.card_instances.retain(|ci| ci.card_index == card);
        let (pixels, _) = gpu.render_rgba8_frame(&bundle, &single, 256, 128).unwrap();
        assert_ne!(pixels, resident);
    }
    gpu.indexed_card_resident_threshold = 0;
    assert_eq!(render(&mut gpu), resident);
    assert!(gpu.card_frame_offsets.iter().all(|m| m.pages.is_some()));
}

#[test]
fn headless_gpu_multi_card_morph_shares_local_pairs_and_evicts_by_bytes() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = make_card_test_bundle();
    let frames = &mut bundle.cards[0].rgba_frames;
    for color in [15, 45, 90] {
        let mut frame = frames[0].clone();
        for px in frame.as_chunks_mut::<4>().0 {
            px[0] = color;
        }
        frames.push(frame);
    }
    renderer.try_upload_bundle(&bundle).unwrap();
    let mut snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    let mut left = snap.card_instances[0];
    left.anchor_world.x = -11.0;
    left.frame_index = 1;
    left.frame_blend = 0.3;
    left.is_cross_clip_morph = true;
    let mut right = left;
    right.anchor_world.x = 11.0;
    right.frame_blend = 0.8;
    right.roll = 0.2;
    snap.card_instances = vec![left, right];
    let render = |renderer: &mut VoxletGpuRenderer, snap: &SimFrameSnapshot| {
        let (pixels, stats) = renderer
            .render_rgba8_frame(&bundle, snap, 256, 160)
            .unwrap();
        assert_eq!(stats.card_instances, snap.card_instances.len());
        pixels
    };
    let both = render(&mut renderer, &snap);
    let a = (0, 0, 1);
    let first = renderer.morph_cache.entries[&a].clone();
    assert_eq!(renderer.morph_cache.entries.len(), 1);
    assert_eq!(renderer.card_effect_slots.len(), 2);
    assert_eq!(first.byte_len, first.pair_count as u64 * 32);
    renderer.morph_cache.budget = first.byte_len * 2;
    snap.card_instances.truncate(1);
    assert_ne!(render(&mut renderer, &snap), both);
    for frame in [2, 1, 3] {
        snap.card_instances[0].frame_index = frame;
        render(&mut renderer, &snap);
    }
    assert_eq!(renderer.morph_cache.entries[&a].buffer, first.buffer);
    assert_eq!(renderer.morph_cache.bytes, first.byte_len * 2);
    assert!(!renderer.morph_cache.entries.contains_key(&(0, 0, 2)));
    assert!(renderer.morph_cache.entries.contains_key(&(0, 0, 3)));
    renderer.try_upload_bundle(&bundle).unwrap();
    assert_eq!(renderer.morph_cache.bytes, 0);
}

#[test]
fn headless_gpu_shaders_ffd_card_and_overlay_render_cleanly() {
    let Some(mut renderer) = new_headless_or_skip(2) else {
        return;
    };
    let bundle = make_card_test_bundle();
    renderer.try_upload_bundle(&bundle).unwrap();

    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.apply_packet(HostPacket::SetLookAt {
        actor_id: "pet_0".into(),
        x: 0.75,
        y: 0.0,
    });
    sim.apply_packet(HostPacket::SetAudioLevel {
        actor_id: "pet_0".into(),
        level: 0.6,
    });
    let base_snap = sim.step(100.0);
    let (base_rgba, stats) = renderer
        .render_rgba8_frame(&bundle, &base_snap, 320, 240)
        .expect("baseline FFD card render should succeed");
    assert_eq!(stats.card_instances, 1);
    assert_eq!(stats.virtual_width, 160);
    assert_eq!(stats.virtual_height, 120);
    assert!(renderer.overlay_dirty_rect.is_none());

    // Activate speech bubble + emotion burst and render with overlay
    sim.apply_packet(HostPacket::SetSpeechBubble {
        actor_id: "pet_0".into(),
        text: "Hello Voxlet!".into(),
        emoji: Some("sparkle".into()),
        duration_ms: 500,
    });
    sim.apply_packet(HostPacket::SetEmotion {
        actor_id: "pet_0".into(),
        emotion: "love".into(),
        intensity: 1.0,
    });
    let ov_snap = sim.step(120.0);
    assert!(!ov_snap.speech_bubbles.is_empty());
    assert!(!ov_snap.emotion_bursts.is_empty());
    let (ov_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &ov_snap, 320, 240)
        .expect("overlay render should succeed");
    let [x0, y0, x1, y1] = renderer.overlay_dirty_rect.unwrap();
    assert!(x1 - x0 < 160 && y1 - y0 < 120);
    assert_ne!(
        base_rgba, ov_rgba,
        "overlay bubble/burst must visibly change the blitted output frame"
    );

    // Clear overlay and verify dirty flag resets cleanly
    sim.apply_packet(HostPacket::SetSpeechBubble {
        actor_id: "*".into(),
        text: String::new(),
        emoji: None,
        duration_ms: 0,
    });
    sim.apply_packet(HostPacket::SetEmotion {
        actor_id: "*".into(),
        emotion: String::new(),
        intensity: 0.0,
    });
    let cleared_snap = sim.step(16.0);
    assert!(cleared_snap.speech_bubbles.is_empty());
    assert!(cleared_snap.emotion_bursts.is_empty());
    let (cleared_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &cleared_snap, 320, 240)
        .expect("post-clear render should succeed");
    assert!(renderer.overlay_dirty_rect.is_none());

    assert!(renderer.overlay_rgba_buf.iter().all(|&byte| byte == 0));
    let (clean_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &base_snap, 320, 240)
        .unwrap();
    assert_eq!(
        clean_rgba, base_rgba,
        "clearing must leave no overlay pixels"
    );
    assert_ne!(cleared_rgba, ov_rgba);

    // Verify blink shader changes rendered output inside the eye band when ffd_blink > 0.15
    let mut open_snap = cleared_snap.clone();
    open_snap.card_instances[0].ffd_bend = 0.0;
    open_snap.card_instances[0].ffd_squash = 0.0;
    open_snap.card_instances[0].ffd_hair_wave = 0.0;
    open_snap.card_instances[0].ffd_blink = 0.0;
    let (open_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &open_snap, 320, 240)
        .expect("open-eye card render should succeed");

    let mut blink_snap = open_snap.clone();
    blink_snap.card_instances[0].ffd_blink = 0.9;
    let (blink_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &blink_snap, 320, 240)
        .expect("blinked card render should succeed");
    assert_ne!(
        open_rgba, blink_rgba,
        "ffd_blink > 0.15 must visibly compress eye-band texels"
    );

    let mut bent_snap = open_snap;
    bent_snap.card_instances[0].ffd_bend = 0.85;
    bent_snap.card_instances[0].ffd_squash = 0.6;
    let (bent_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &bent_snap, 320, 240)
        .expect("FFD deformed card render should succeed");
    assert_ne!(
        open_rgba, bent_rgba,
        "2D FFD bend/squash on 8x8 grid must visibly deform the card"
    );
}

#[test]
fn ffd_pack_helpers_round_trip_signed_and_unsigned_ranges() {
    let unpack_snorm16 = |bits: u32| -> f32 {
        let v = bits & 65535;
        let s = if v >= 32768 {
            v as i32 - 65536
        } else {
            v as i32
        };
        s as f32 / 32767.0
    };
    for &val in &[-1.0f32, -0.5, 0.0, 0.25, 1.0] {
        let packed = pack_snorm_i16(val) as u32;
        assert!((unpack_snorm16(packed) - val).abs() < 1e-4);
    }
    assert_eq!(pack_unorm_u16(-0.5), 0);
    assert_eq!(pack_unorm_u16(0.0), 0);
    assert_eq!(pack_unorm_u16(1.0), 65535);
    assert_eq!(pack_unorm_u16(1.5), 65535);
}

#[test]
fn dense_shatter_and_morph_use_the_same_non_recursive_material_pairs_as_the_actor() {
    use voxlet_format::{MaterialSlot, VoxelBrickAsset, VoxelBrickFrame};

    let mut bundle = make_card_test_bundle();
    bundle.cards.clear();
    for slot in 1..=5 {
        bundle.palette.set_slot(
            slot,
            MaterialSlot {
                albedo_rgba: [slot, 0, 0, 255],
                ..Default::default()
            },
        );
    }
    bundle.bricks.push(VoxelBrickAsset {
        id: "strip".into(),
        dims: [5, 1, 1],
        pivot: [0.0; 3],
        frames: vec![VoxelBrickFrame {
            name: "idle".into(),
            voxels: vec![1, 2, 3, 4, 5],
            sparse_surface: None,
        }],
    });
    bundle.rigs[0].bones[0].visual = BoneVisual::Brick {
        brick_id: "strip".into(),
        default_frame: 0,
    };
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.apply_packet(HostPacket::SetActorPalette {
        actor_id: bundle.actors[0].id.clone(),
        remap: vec![(1, 2), (2, 3), (3, 4), (4, 1)],
    });
    let snap = sim.evaluate_snapshot();
    let direct = morph::extract_brick_morph_points(&bundle, &snap.brick_instances, 5);
    assert_eq!(
        direct.iter().map(|p| p.rgba[0]).collect::<Vec<_>>(),
        [2, 3, 4, 1, 5]
    );
    assert_eq!(bundle.bricks[0].frames[0].voxels, [1, 2, 3, 4, 5]);
}

pub(super) fn sparse_test_bundle(cells: Vec<u32>, blocks: Vec<Vec<u32>>) -> VoxletWorldBundle {
    use voxlet_format::{SparseSurfaceVolume, VoxelBrickAsset, VoxelBrickFrame};
    let mut bundle = make_card_test_bundle();
    bundle.cards.clear();
    let width = cells.len() as u16;
    bundle.bricks.push(VoxelBrickAsset {
        id: "surface".into(),
        dims: [width * 8, 8, 8],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "frame".into(),
            voxels: vec![],
            sparse_surface: Some(SparseSurfaceVolume {
                grid_dims: [width, 1, 1],
                macro_cells: cells,
                blocks,
            }),
        }],
    });
    bundle.rigs[0].bones[0].visual = BoneVisual::Brick {
        brick_id: "surface".into(),
        default_frame: 0,
    };
    bundle
}

#[test]
fn sparse_pool_bit_ranks_dense_cutoff_and_indexed_shatter_match_source() {
    let leaf = |count| {
        let mut words = vec![0u32; 1024];
        for n in 0..count {
            let i = n * 31 % 512;
            words[2 * i] = 0x0100_0000 | i as u32;
            words[2 * i + 1] = 0xdead_0000 | i as u32;
        }
        words
    };
    let bundle = sparse_test_bundle(
        vec![2, u32::MAX, 0, 1, 0],
        vec![leaf(80), leaf(499), leaf(500)],
    );
    let size = (5 + 184 + 1022 + 1024) * 4;
    let mut limits = wgpu::Limits {
        max_buffer_size: size,
        ..Default::default()
    };
    let upload = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits, 0).unwrap();
    assert_eq!(upload.pool_bytes.len() as u64, size);
    limits.max_buffer_size -= 1;
    assert!(
        matches!(VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits, 0),
        Err(GpuError::PoolTooLarge { bytes, .. }) if bytes == size)
    );
    let words: Vec<_> = upload
        .pool_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect();
    assert_eq!(&words[..5], &[0x8000_0000 | 1206, u32::MAX, 0, 184, 0]);
    let volume = bundle.bricks[0].frames[0].sparse_surface.as_ref().unwrap();
    let masks = &upload.brick_frame_offsets[0][0].masks;
    for (cell, &id) in volume.macro_cells.iter().enumerate() {
        if id == u32::MAX {
            continue;
        }
        let block = &volume.blocks[id as usize];
        let entry = words[cell];
        let base = 5 + (entry & 0x7fff_ffff) as usize;
        let mut occupied = Vec::new();
        for i in 0..512 {
            let present = block[i * 2] >> 24 != 0;
            if present {
                occupied.push(i);
            }
            let off = if entry >> 31 == 1 {
                base + i * 2
            } else {
                let word = i / 32;
                let bit = 1u32 << (i % 32);
                let mask = words[base + word];
                assert_eq!(mask & bit != 0, present);
                if !present {
                    continue;
                }
                let prefix = words[base + 16 + word / 2] >> (16 * (word % 2)) & 65535;
                let rank = prefix + (mask & (bit - 1)).count_ones();
                assert_eq!(rank as usize, occupied.len() - 1);
                base + 24 + rank as usize * 2
            };
            assert_eq!(&words[off..off + 2], &block[i * 2..i * 2 + 2]);
        }
        assert_eq!(masks[id as usize].indices().collect::<Vec<_>>(), occupied);
    }
    let snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    let points = extract_indexed_brick_points(
        &bundle,
        &snap.brick_instances,
        2000,
        &upload.brick_frame_offsets,
    );
    assert_eq!(points.len(), 500 + 80 + 499 + 80);
    assert_eq!(points[0].pos, [-19.5, -3.5, 0.5]);
    let direct = morph::extract_brick_morph_points(&bundle, &snap.brick_instances, 2000);
    assert!(points
        .iter()
        .zip(direct)
        .all(|(a, b)| a.pos == b.pos && a.rgba == b.rgba));
}

#[test]
fn headless_gpu_sparse_shell_matches_dense_leaf_and_reuses_masks() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let dense = [0xff80_60e0u32, 0x0050_8080].repeat(512);
    let mut shell = dense.clone();
    for z in 1..7 {
        for y in 1..7 {
            for x in 1..7 {
                shell[((z * 8 + y) * 8 + x) * 2] = 0;
            }
        }
    }
    let bundle = sparse_test_bundle(vec![0], vec![shell, dense]);
    let mut dense_bundle = bundle.clone();
    dense_bundle.bricks[0].frames[0]
        .sparse_surface
        .as_mut()
        .unwrap()
        .macro_cells[0] = 1;
    let mut snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    snap.transparent_bg = true;
    renderer.try_upload_bundle(&dense_bundle).unwrap();
    let dense_frame = renderer
        .render_rgba8_frame(&dense_bundle, &snap, 192, 192)
        .unwrap()
        .0;
    renderer.try_upload_bundle(&bundle).unwrap();
    let shell_frame = renderer
        .render_rgba8_frame(&bundle, &snap, 192, 192)
        .unwrap()
        .0;
    assert!(shell_frame.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    assert_eq!(shell_frame, dense_frame);
    let masks = renderer.brick_frame_offsets[0][0].masks.as_ptr();
    for mode in [0, 1, 0] {
        snap.shatter_mode = mode;
        snap.shatter_amount = 0.55;
        renderer
            .render_rgba8_frame(&bundle, &snap, 192, 192)
            .unwrap();
        assert_eq!(
            renderer.brick_shatter_cache,
            Some(BrickShatterCache {
                mode,
                roster_revision: snap.roster_revision,
                count: 296,
            })
        );
        assert_eq!(masks, renderer.brick_frame_offsets[0][0].masks.as_ptr());
    }
}

#[test]
fn scaled_brick_culling_uses_the_padded_box_relative_to_its_pivot() {
    let mut sim = VoxletSimulation::new(sparse_test_bundle(vec![0, 0], vec![vec![0; 1024]]));
    sim.secondary_motion_enabled = false;
    sim.try_apply_packet(HostPacket::SetActorTransform {
        actor_id: "pet_0".into(),
        position: [62., 0., 0.],
        yaw: 0.,
        scale: Some(4.),
        duration_ms: 0,
    })
    .unwrap();
    let mut brick = sim.evaluate_snapshot().brick_instances[0];
    let clip = Mat4::from_scale(Vec3::splat(1. / 32.));
    // The 16-wide brick reaches x=30 inside the right edge at x=32.
    assert!(!brick_outside_view(clip, &brick, 0.25));
    brick.world_from_local.w_axis.x = 64.5;
    assert!(brick_outside_view(clip, &brick, 0.));
    assert!(!brick_outside_view(clip, &brick, 0.25));
    brick.pivot[0] = 0.;
    assert!(brick_outside_view(clip, &brick, 0.25));
}

#[test]
fn brick_shatter_tracks_spawn_and_removal_without_overwriting_playback_on_inspection() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let block = [0xff80_60e0u32, 0x0050_8080].repeat(512);
    let mut sim = VoxletSimulation::new(sparse_test_bundle(vec![0], vec![block]));
    sim.secondary_motion_enabled = false;
    sim.try_apply_packet(HostPacket::SetShatter { amount: 0.2 })
        .unwrap();
    renderer.try_upload_bundle(&sim.bundle).unwrap();
    let draw = |gpu: &mut VoxletGpuRenderer, sim: &VoxletSimulation, frame: &SimFrameSnapshot| {
        gpu.render_rgba8_frame(&sim.bundle, frame, 128, 128)
            .unwrap()
            .0
    };
    let solo = sim.evaluate_snapshot();
    let original = draw(&mut renderer, &sim, &solo);
    sim.try_apply_packet(HostPacket::SpawnActor {
        actor_id: "copy".into(),
        template_id: "pet_0".into(),
        position: [12., 0., 0.],
        yaw: 0.,
    })
    .unwrap();
    let pair = sim.evaluate_snapshot();
    let preview = renderer
        .render_observation(&sim.bundle, &pair, [128, 128], 1, true)
        .unwrap()
        .0;
    assert_ne!(preview, original);
    assert_eq!(draw(&mut renderer, &sim, &solo), original);
    assert_eq!(draw(&mut renderer, &sim, &pair), preview);
    assert_eq!(renderer.brick_shatter_cache.unwrap().count, 1024);
    sim.try_apply_packet(HostPacket::DespawnActor {
        actor_id: "copy".into(),
    })
    .unwrap();
    let restored = sim.evaluate_snapshot();
    assert_eq!(draw(&mut renderer, &sim, &restored), original);
    assert_eq!(renderer.brick_shatter_cache.unwrap().count, 512);
}

#[test]
fn perspective_parallax_brick_dda_renders_non_empty_pixels() {
    use voxlet_format::{
        encode_octahedral_normal, MaterialKind, MaterialSlot, SparseSurfaceVolume, VoxelBrickAsset,
        VoxelBrickFrame, WaterRegionSpec,
    };

    let mut palette = MaterialPalette::default();
    palette.set_slot(
        1,
        MaterialSlot {
            albedo_rgba: [224, 72, 54, 255],
            night_rgba: [150, 48, 38, 255],
            emissive: 0,
            roughness: 180,
            wind_weight: 0,
            kind: MaterialKind::Solid,
        },
    );

    let dense_brick = VoxelBrickAsset {
        id: "dense_cube".into(),
        dims: [8, 8, 8],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "idle".into(),
            voxels: vec![1u8; 8 * 8 * 8],
            sparse_surface: None,
        }],
    };

    let mut sparse_block = vec![0u32; 1024];
    let oct = encode_octahedral_normal([0.0, -0.6, 0.8]);
    let rgba_word = u32::from_le_bytes([56, 148, 238, 255]);
    let norm_word = (oct[0] as u32) | ((oct[1] as u32) << 8) | (120u32 << 16);
    for z in 1..7usize {
        for y in 1..7usize {
            for x in 1..7usize {
                let w_idx = ((z * 8 + y) * 8 + x) * 2;
                sparse_block[w_idx] = rgba_word;
                sparse_block[w_idx + 1] = norm_word;
            }
        }
    }
    let sparse_brick = VoxelBrickAsset {
        id: "sparse_cube".into(),
        dims: [8, 8, 8],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "idle".into(),
            voxels: Vec::new(),
            sparse_surface: Some(SparseSurfaceVolume {
                grid_dims: [1, 1, 1],
                macro_cells: vec![0],
                blocks: vec![sparse_block],
            }),
        }],
    };

    let make_brick_rig = |rig_id: &str, brick_id: &str| RigTemplate {
        id: rig_id.into(),
        bones: vec![RigBoneSpec {
            id: "body".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: brick_id.into(),
                default_frame: 0,
            },
        }],
        clips: vec![MotionClip3D {
            id: "idle".into(),
            duration_ms: 1000,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: Vec::new(),
        }],
        walk_reference_speed: 10.0,
        sockets: Vec::new(),
        extensions: None,
    };

    let mut env = EnvironmentSpec {
        silk_bg_day_rgba: [18, 22, 30, 255],
        silk_bg_night_rgba: [10, 12, 18, 255],
        ..EnvironmentSpec::default()
    };
    env.water = None;

    let mut bundle = VoxletWorldBundle {
        meta: BundleMetadata {
            id: "gpu_persp_brick_test".into(),
            title: "Perspective Brick DDA Test".into(),
            author: "test".into(),
            description: String::new(),
        },
        palette,
        environment: env,
        chunks: Vec::new(),
        bricks: vec![dense_brick, sparse_brick],
        cards: Vec::new(),
        placed_cards: Vec::new(),
        rigs: vec![
            make_brick_rig("dense_rig", "dense_cube"),
            make_brick_rig("sparse_rig", "sparse_cube"),
        ],
        splines: Vec::new(),
        actors: vec![
            SceneActorSpec {
                id: "dense_actor".into(),
                role_tag: "prop".into(),
                rig_id: "dense_rig".into(),
                initial_position: [-7.0, -8.0, 2.0],
                initial_yaw: 0.2,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 2,
                palette_remap: Vec::new(),
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            },
            SceneActorSpec {
                id: "sparse_actor".into(),
                role_tag: "prop".into(),
                rig_id: "sparse_rig".into(),
                initial_position: [7.0, 8.0, 2.0],
                initial_yaw: -0.2,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 3,
                palette_remap: Vec::new(),
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            },
        ],
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset {
            id: "hero".into(),
            name: "Hero".into(),
            target: [0.0, 0.0, 6.0],
            yaw_rad: 0.0,
            pitch_rad: 0.38,
            ortho_height_voxels: 36.0,
        }],
        scroll_tour: Vec::new(),
        surfels: Vec::new(),
        surfel_bindings: Vec::new(),
    };

    let Some(mut renderer) = new_headless_or_skip(2) else {
        return;
    };
    renderer.try_upload_bundle(&bundle).unwrap();

    let mut sim = VoxletSimulation::new(bundle.clone());
    let mut ortho_snap = sim.evaluate_snapshot();
    ortho_snap.parallax_strength = 0.0;
    let (ortho_rgba, ortho_stats) = renderer
        .render_rgba8_frame(&bundle, &ortho_snap, 320, 240)
        .expect("orthographic brick render should succeed");
    assert_eq!(ortho_stats.brick_instances, 2);

    let mut persp_snap = ortho_snap.clone();
    persp_snap.parallax_strength = 0.5;
    let (persp_rgba, persp_stats) = renderer
        .render_rgba8_frame(&bundle, &persp_snap, 320, 240)
        .expect("perspective-parallax brick DDA render should succeed");
    assert_eq!(persp_stats.brick_instances, 2);

    let bg = [18u8, 22, 30];
    let non_bg_pixels = persp_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| {
            px[0].abs_diff(bg[0]) > 4 || px[1].abs_diff(bg[1]) > 4 || px[2].abs_diff(bg[2]) > 4
        })
        .count();
    assert!(
        non_bg_pixels > 400,
        "expected substantial non-background brick pixels under parallax_strength=0.5, got {non_bg_pixels}"
    );
    assert_ne!(
        ortho_rgba, persp_rgba,
        "perspective parallax rays must visibly shift depth-offset bricks relative to ortho"
    );

    // Also exercise the perspective water intersection path in composite.wgsl.
    bundle.environment.water = Some(WaterRegionSpec {
        x_min: -40.0,
        x_max: 40.0,
        y_min: -40.0,
        y_max: 40.0,
        surface_z: 1.0,
        flow_velocity: [1.0, 0.0],
        deep_color_rgba: [24, 68, 108, 255],
        shallow_color_rgba: [48, 128, 168, 255],
        foam_color_rgba: [230, 240, 245, 255],
        reflection_strength: 0.5,
    });
    let (water_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &persp_snap, 320, 240)
        .expect("perspective-parallax water composite render should succeed");
    assert_ne!(
        persp_rgba, water_rgba,
        "water plane intersection under parallax_strength=0.5 must render visibly"
    );

    // Verify universal 3D brick Shatter (mode=0) & Singularity/Implode (mode=1) dissolve dense + sparse 3D bricks
    bundle.environment.water = None;
    let mut shatter_snap = ortho_snap.clone();
    shatter_snap.shatter_mode = 0;
    shatter_snap.shatter_amount = 0.55;
    let (shatter_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &shatter_snap, 320, 240)
        .expect("3D brick shatter render should succeed");
    assert_ne!(
        ortho_rgba, shatter_rgba,
        "3D brick shatter must visibly explode dense and sparse 3D voxels"
    );

    let mut implode_snap = ortho_snap;
    implode_snap.shatter_mode = 1;
    implode_snap.shatter_amount = 0.65;
    let (implode_rgba, _) = renderer
        .render_rgba8_frame(&bundle, &implode_snap, 320, 240)
        .expect("3D brick implode/singularity render should succeed");
    assert_ne!(
        shatter_rgba, implode_rgba,
        "3D brick singularity implode must visibly differ from outward shatter"
    );
}

#[test]
fn indexed_delta_card_renders_exact_true_color_pixels_blend_shatter_and_morph() {
    let mut rgba_bundle = make_card_test_bundle();
    // Add a second distinct animation frame so XOR-delta decoding, dual-frame blend,
    // cross-clip morph, and shatter are all verified end-to-end.
    let mut frame1 = vec![0u8; 16 * 16 * 4];
    for y in 2..14 {
        for x in 3..13 {
            let idx = (y * 16 + x) * 4;
            let col = if (5..=6).contains(&y) && (x == 6 || x == 9) {
                [20, 20, 30, 255]
            } else if y >= 10 {
                [44, 152, 224, 255]
            } else {
                [235, 195, 165, 255]
            };
            frame1[idx..idx + 4].copy_from_slice(&col);
        }
    }
    rgba_bundle.cards[0].rgba_frames.push(frame1);

    let mut indexed_bundle = rgba_bundle.clone();
    indexed_bundle.cards[0].encode_indexed_delta(255);
    assert!(indexed_bundle.cards[0].is_indexed_palette());
    assert!(indexed_bundle.cards[0].is_true_color());
    assert!(indexed_bundle.cards[0].rgba_frames.is_empty());
    assert_eq!(indexed_bundle.cards[0].frame_count(), 2);

    // Verify CPU morph point extraction parity (used by cross-form morph).
    let mut sim = VoxletSimulation::new(rgba_bundle.clone());
    let mut snap = sim.evaluate_snapshot();
    let (cam_r, cam_u, cam_f) = crate::morph::camera_basis_from_state(snap.camera);
    let pts_rgba = crate::morph::extract_card_world_points(
        &rgba_bundle,
        &snap.card_instances[0],
        1,
        cam_r,
        cam_u,
        cam_f,
    );
    let pts_indexed = crate::morph::extract_card_world_points(
        &indexed_bundle,
        &snap.card_instances[0],
        1,
        cam_r,
        cam_u,
        cam_f,
    );
    assert!(!pts_indexed.is_empty());
    assert_eq!(pts_rgba.len(), pts_indexed.len());
    for (a, b) in pts_rgba.iter().zip(pts_indexed.iter()) {
        assert_eq!(a.rgba, b.rgba);
        assert_eq!(a.pos, b.pos);
    }

    let Some(mut renderer) = new_headless_or_skip(2) else {
        return;
    };

    // 1. Render raw RGBA8 baseline across frame 0, frame 1, blended+lit, and morph.
    renderer.try_upload_bundle(&rgba_bundle).unwrap();
    snap.card_instances[0].frame_index = 0;
    snap.card_instances[0].prev_frame_index = 0;
    snap.card_instances[0].frame_blend = 0.0;
    let (rgba_f0, _) = renderer
        .render_rgba8_frame(&rgba_bundle, &snap, 320, 240)
        .expect("rgba frame 0 render should succeed");

    snap.card_instances[0].frame_index = 1;
    snap.card_instances[0].prev_frame_index = 1;
    let (rgba_f1, _) = renderer
        .render_rgba8_frame(&rgba_bundle, &snap, 320, 240)
        .expect("rgba frame 1 render should succeed");

    let mut blend_snap = snap.clone();
    blend_snap.sprite_lighting = 0.8;
    blend_snap.card_instances[0].prev_frame_index = 0;
    blend_snap.card_instances[0].frame_index = 1;
    blend_snap.card_instances[0].frame_blend = 0.5;
    let (rgba_blend, _) = renderer
        .render_rgba8_frame(&rgba_bundle, &blend_snap, 320, 240)
        .expect("rgba dual-frame blend + bevel lighting render should succeed");

    let mut morph_snap = blend_snap.clone();
    morph_snap.card_instances[0].is_cross_clip_morph = true;
    let (rgba_morph, _) = renderer
        .render_rgba8_frame(&rgba_bundle, &morph_snap, 320, 240)
        .expect("rgba cross-clip morph render should succeed");

    // 2. Upload 256-color indexed-delta card and verify 4x-compact pool packing metadata.
    renderer.try_upload_bundle(&indexed_bundle).unwrap();
    let meta = &renderer.card_frame_offsets[0];
    assert_ne!(meta.facing_code & 64, 0, "bit 6 must mark is_card_indexed");
    assert_eq!(meta.facing_code & 128, 0, "bit 7 (is_rgba) must be clear");
    assert_eq!(meta.frame_offsets.len(), 2);
    assert_eq!(
        meta.frame_offsets[1] - meta.frame_offsets[0],
        16 * 16,
        "indexed frames must pack 1 byte per pixel (4x smaller than RGBA8)"
    );

    snap.card_instances[0].frame_index = 0;
    snap.card_instances[0].prev_frame_index = 0;
    snap.card_instances[0].frame_blend = 0.0;
    let (idx_f0, stats) = renderer
        .render_rgba8_frame(&indexed_bundle, &snap, 320, 240)
        .expect("indexed frame 0 render should succeed");
    assert_eq!(stats.card_instances, 1);
    assert_eq!(
        rgba_f0, idx_f0,
        "indexed-delta frame 0 must render pixel-exact true colors"
    );

    let bg = rgba_bundle.environment.silk_bg_day_rgba;
    let non_bg_pixels = idx_f0
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| {
            px[0].abs_diff(bg[0]) > 4 || px[1].abs_diff(bg[1]) > 4 || px[2].abs_diff(bg[2]) > 4
        })
        .count();
    assert!(
        non_bg_pixels > 400,
        "indexed-delta card must render substantial non-background pixels, got {non_bg_pixels}"
    );

    snap.card_instances[0].frame_index = 1;
    snap.card_instances[0].prev_frame_index = 1;
    let (idx_f1, _) = renderer
        .render_rgba8_frame(&indexed_bundle, &snap, 320, 240)
        .expect("indexed frame 1 render should succeed");
    assert_eq!(
        rgba_f1, idx_f1,
        "indexed-delta XOR frame 1 must render pixel-exact true colors"
    );
    assert_ne!(
        idx_f0, idx_f1,
        "frame 0 and frame 1 must visibly differ after XOR delta decode"
    );

    let (idx_blend, _) = renderer
        .render_rgba8_frame(&indexed_bundle, &blend_snap, 320, 240)
        .expect("indexed dual-frame blend + bevel lighting render should succeed");
    assert_eq!(
        rgba_blend, idx_blend,
        "indexed-delta dual-frame blend and bevel normal lighting must match RGBA8"
    );

    let (idx_morph, _) = renderer
        .render_rgba8_frame(&indexed_bundle, &morph_snap, 320, 240)
        .expect("indexed cross-clip morph render should succeed");
    assert_eq!(
        rgba_morph, idx_morph,
        "indexed-delta cross-clip morph must match RGBA8"
    );

    let mut shatter_snap = snap;
    shatter_snap.shatter_amount = 0.45;
    let (idx_shatter, _) = renderer
        .render_rgba8_frame(&indexed_bundle, &shatter_snap, 320, 240)
        .expect("indexed shatter render should succeed");
    let shatter_non_bg = idx_shatter
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| {
            px[0].abs_diff(bg[0]) > 4 || px[1].abs_diff(bg[1]) > 4 || px[2].abs_diff(bg[2]) > 4
        })
        .count();
    assert!(
        shatter_non_bg > 200,
        "indexed-delta shatter must emit visible shattered pixels, got {shatter_non_bg}"
    );
    assert_ne!(
        idx_f1, idx_shatter,
        "indexed-delta shatter must visibly explode the card"
    );
}

pub(super) fn skinned_sphere(count: usize) -> voxlet_format::SurfelAsset {
    use voxlet_format::{SurfelAsset, SurfelLodLevel, SurfelSkinStream, UnpackedSurfel};

    let bmin = [-10.0, -10.0, 0.0];
    let bmax = [10.0, 10.0, 20.0];
    let r_scale = 2.0;
    let mut points = Vec::with_capacity(count);
    let mut influences = Vec::with_capacity(count);
    for i in 0..count {
        let fi = (i as f32 + 0.5) / (count as f32);
        let phi = (1.0 - 2.0 * fi).acos();
        let theta = (i as f32) * 2.3999632;
        let nx = phi.sin() * theta.cos();
        let ny = phi.sin() * theta.sin();
        let nz = phi.cos();
        let pos = [nx * 8.0, ny * 8.0, 10.0 + nz * 8.0];
        let up = UnpackedSurfel {
            pos,
            radius: 1.05,
            rgb: [220, 64, 48],
            metallic: 0.6,
            normal: [nx, ny, nz],
            roughness: 0.22,
            emissive: 0.0,
        };
        points.push(SurfelAsset::pack_point(bmin, bmax, r_scale, &up));
        let upper_w = ((nz + 1.0) * 0.5).clamp(0.0, 1.0);
        influences.push(SurfelAsset::pack_skin_influence(
            [0, 1, 0, 0],
            [1.0 - upper_w, upper_w, 0.0, 0.0],
        ));
    }

    SurfelAsset {
        id: "sphere_shell".into(),
        bounds_min: bmin,
        bounds_max: bmax,
        radius_scale: r_scale,
        surface_area: 4.0 * std::f32::consts::PI * 64.0,
        points: points.into(),
        skin: Some(SurfelSkinStream {
            joint_palette: vec![0, 1],
            influences,
            extended_joints: Vec::new(),
            bone_weighted_centroids: vec![
                [0.0, 0.0, 6.0, count as f32 * 0.5],
                [0.0, 0.0, 14.0, count as f32 * 0.5],
            ],
            bone_local_bounds: vec![([-8.0, -8.0, 2.0], [8.0, 8.0, 18.0]); 2],
        }),
        lod_levels: vec![SurfelLodLevel {
            count: count as u32,
            radius_multiplier: 1.0,
        }],
        outline_enabled: false,
        double_sided: false,
        unlit_shading: false,
        morph_table: None,
    }
}

mod world_upload;

pub(super) fn make_surfel_bundle(asset: voxlet_format::SurfelAsset) -> VoxletWorldBundle {
    use voxlet_format::SurfelRigBinding;
    let mut env = EnvironmentSpec {
        silk_bg_day_rgba: [22, 26, 36, 255],
        silk_bg_night_rgba: [10, 12, 18, 255],
        ..EnvironmentSpec::default()
    };
    env.water = None;
    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "surfel_gpu_test".into(),
            title: "Surfel GPU Test".into(),
            author: "test".into(),
            description: String::new(),
        },
        palette: MaterialPalette::default(),
        environment: env,
        chunks: Vec::new(),
        bricks: Vec::new(),
        cards: Vec::new(),
        placed_cards: Vec::new(),
        rigs: vec![RigTemplate {
            id: "srig".into(),
            walk_reference_speed: 1.0,
            bones: vec![
                RigBoneSpec {
                    id: "root".into(),
                    parent_index: None,
                    rest_offset: [0.0; 3],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0; 3],
                    visual: BoneVisual::Empty,
                },
                RigBoneSpec {
                    id: "upper".into(),
                    parent_index: Some(0),
                    rest_offset: [0.0, 0.0, 10.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0; 3],
                    visual: BoneVisual::Empty,
                },
            ],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: Vec::new(),
            }],
            sockets: Vec::new(),
            extensions: None,
        }],
        splines: Vec::new(),
        actors: vec![SceneActorSpec {
            id: "hero".into(),
            role_tag: "sculpture".into(),
            rig_id: "srig".into(),
            initial_position: [0.0; 3],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 100,
            palette_remap: Vec::new(),
            visual_overrides: Vec::new(),
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset {
            id: "hero".into(),
            name: "Hero".into(),
            target: [0.0, 0.0, 10.0],
            yaw_rad: 0.4,
            pitch_rad: 0.25,
            ortho_height_voxels: 32.0,
        }],
        scroll_tour: Vec::new(),
        surfel_bindings: vec![SurfelRigBinding {
            rig_id: "srig".into(),
            surfel_id: asset.id.clone(),
            root_bone_id: None,
            inverse_bind_matrices: vec![
                Mat4::IDENTITY.to_cols_array(),
                Mat4::from_translation(glam::Vec3::new(0.0, 0.0, -10.0)).to_cols_array(),
            ],
        }],
        surfels: vec![asset],
    }
}

#[test]
fn unequal_surfel_pairs_only_address_live_endpoints() {
    for (src_count, dst_count) in [(16, 96), (96, 16)] {
        let src = skinned_sphere(src_count);
        let dst = skinned_sphere(dst_count);
        let pairs = morph::build_surfel_morph_pairs(&src, src_count, &dst, dst_count);
        assert_eq!(pairs.len(), 96);
        let mut live = [0, 0];
        for pair in pairs {
            let has_src = pair.src_idx & 0x8000_0000 == 0;
            let has_dst = pair.dst_idx & 0x8000_0000 == 0;
            assert!(has_src || has_dst);
            if has_src {
                assert!((pair.src_idx as usize) < src_count);
                live[0] += 1;
            }
            if has_dst {
                assert!((pair.dst_idx as usize) < dst_count);
                live[1] += 1;
            }
        }
        assert_eq!(live, [src_count, dst_count]);
    }
}

#[test]
fn headless_gpu_surfel_morph_handles_unequal_skinned_endpoints_in_both_directions() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    for (src_count, dst_count) in [(16, 96), (96, 16)] {
        let scope = renderer
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let mut src = VoxletSimulation::new(make_surfel_bundle(skinned_sphere(src_count)));
        let mut dst = VoxletSimulation::new(make_surfel_bundle(skinned_sphere(dst_count)));
        renderer.try_upload_bundle(&src.bundle).unwrap();
        let src_snap = src.evaluate_snapshot();
        let endpoint = renderer
            .capture_primary_surfel_endpoint(&src.bundle, &src_snap)
            .unwrap();
        renderer.try_upload_bundle(&dst.bundle).unwrap();
        let mut dst_snap = dst.evaluate_snapshot();
        dst_snap.transparent_bg = true;
        assert!(renderer.begin_surfel_cross_form_morph(endpoint, &dst.bundle, &dst_snap, 500.0, 0));
        // At 50% both the matched and unmatched surfels contribute to the image.
        assert!(renderer.advance_cross_form_morph(250.0, [0.0; 2], [1.0; 2], 0.0));
        let (rgba, stats) = renderer
            .render_rgba8_frame(&dst.bundle, &dst_snap, 192, 192)
            .unwrap();
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "{src_count} -> {dst_count}: {error:?}");
        assert_eq!(stats.surfel_instances, 1);
        assert_eq!(stats.active_surfels, 96);
        let visible = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0 && px[0] > px[2])
            .count();
        assert!(
            visible > 100,
            "expected visible surfels for {src_count} -> {dst_count}"
        );
        renderer.cancel_cross_form_morph();
    }
}

#[test]
fn headless_gpu_crowd_compacts_once_per_pass_reuses_bindings_and_budgets_visible_actors() {
    use std::sync::Arc;
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut asset = skinned_sphere(1024);
    asset.lod_levels.insert(
        0,
        voxlet_format::SurfelLodLevel {
            count: 512,
            radius_multiplier: 1.5,
        },
    );
    let mut bundle = make_surfel_bundle(asset);
    bundle.camera_presets[0].yaw_rad = 0.0;
    bundle.actors[0].initial_position[0] = -11.0;
    for (name, x) in [("right", 11.0), ("outside", 5000.0)] {
        let mut actor = bundle.actors[0].clone();
        actor.id = name.into();
        actor.initial_position[0] = x;
        actor.outline_group += 1;
        bundle.actors.push(actor);
    }
    renderer.try_upload_bundle(&bundle).unwrap();
    renderer.set_max_surfel_points_per_frame(1200);
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.surfel_use_compute = true;
    sim.transparent_bg = true;
    let mut snap = sim.evaluate_snapshot();
    assert_eq!(snap.surfel_instances.len(), 2);
    assert_eq!(snap.surfel_skin_matrices.len(), 4);
    let mut outside = snap.surfel_instances[0];
    outside.bounds_center.x = 5000.0;
    snap.surfel_instances.push(outside);
    let prepare = |renderer: &mut VoxletGpuRenderer, snap: &SimFrameSnapshot| {
        let frustum = compute_camera_frustum(&bundle, snap, 256, 128, 0);
        renderer.surfel_state.prepare_draws(
            &renderer.device,
            &renderer.queue,
            &renderer.surfel_draw_bgl,
            &renderer.surfel_compute_bgl,
            &renderer.surfel_pre_bgl,
            snap,
            &[],
            &frustum,
            crate::DrawPass::Playback,
        )
    };
    let (first, count) = prepare(&mut renderer, &snap);
    assert_eq!(count, 1200);
    assert_eq!(first.len(), 2);
    assert_eq!(first.iter().filter(|d| d.pre_bg.is_some()).count(), 1);
    assert!(first
        .iter()
        .all(|d| d.use_ewa && d.compute_bg.is_some() && d.active_count == 600));
    let (next, _) = prepare(&mut renderer, &snap);
    for (a, b) in first.iter().zip(next) {
        assert!(Arc::ptr_eq(
            a.compute_bg.as_ref().unwrap(),
            b.compute_bg.as_ref().unwrap()
        ));
    }
    let (pixels, stats) = renderer
        .render_rgba8_frame(&bundle, &snap, 256, 128)
        .unwrap();
    assert_eq!((stats.surfel_instances, stats.active_surfels), (2, 1200));
    assert_eq!(stats.surfel_compute_draws, 2);
    assert_eq!(stats.surfel_ewa_draws, 2);
    assert_eq!(stats.surfel_point_draws, 0);
    for half in [0, 1] {
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(i, p)| i % 256 / 128 == half && p[3] > 0)
                .count()
                > 200
        );
    }
    sim.apply_packet(HostPacket::SetShatter { amount: 0.5 });
    let burst = sim.evaluate_snapshot();
    assert_eq!(burst.surfel_instances.len(), 3);
    let (draws, _) = prepare(&mut renderer, &burst);
    assert_eq!(draws.iter().filter(|d| d.pre_bg.is_some()).count(), 1);
    assert!(draws.iter().all(|d| !d.use_ewa && d.compute_bg.is_some()));
    let (burst_pixels, stats) = renderer
        .render_rgba8_frame(&bundle, &burst, 256, 128)
        .unwrap();
    assert_ne!(pixels, burst_pixels);
    assert_eq!(stats.active_surfels, 1200);
    assert_eq!(stats.surfel_compute_draws, 2);
    assert_eq!(stats.surfel_ewa_draws, 0);
    renderer.set_max_surfel_points_per_frame(2048);
    assert_eq!(prepare(&mut renderer, &snap).1, 2048);
    renderer.set_max_surfel_points_per_frame(0);
    assert_eq!(prepare(&mut renderer, &snap).1, 0);
}

#[test]
fn headless_gpu_surfel_morph_shares_source_handles_and_selects_viewport_prefix() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut asset = skinned_sphere(8192);
    asset.lod_levels.insert(
        0,
        voxlet_format::SurfelLodLevel {
            count: 4096,
            radius_multiplier: 1.5,
        },
    );
    let bundle = make_surfel_bundle(asset);
    let snap = VoxletSimulation::new(bundle.clone()).evaluate_snapshot();
    renderer.try_upload_bundle(&bundle).unwrap();
    renderer.render_rgba8_frame(&bundle, &snap, 64, 64).unwrap();
    let endpoint = renderer
        .capture_primary_surfel_endpoint(&bundle, &snap)
        .unwrap();
    assert!(crate::surfel_rt::AssetRef::ptr_eq(
        &endpoint.asset,
        &renderer.surfel_state.assets[0]
    ));
    renderer.try_upload_bundle(&bundle).unwrap();
    assert!(renderer.begin_surfel_cross_form_morph(endpoint, &bundle, &snap, 300.0, 0));
    let (_, stats) = renderer.render_rgba8_frame(&bundle, &snap, 64, 64).unwrap();
    assert_eq!(stats.active_surfels, 4096);
}

#[test]
fn headless_gpu_surfel_static_skinned_compute_outline_shatter_and_morph() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let count = 1024usize;
    let surfel = skinned_sphere(count);

    let bundle_a = make_surfel_bundle(surfel.clone());
    renderer.try_upload_bundle(&bundle_a).unwrap();
    let mut sim = VoxletSimulation::new(bundle_a.clone());
    let snap = sim.evaluate_snapshot();
    assert_eq!(snap.surfel_instances.len(), 1);
    assert_eq!(snap.surfel_skin_matrices.len(), 2);

    // 1. Normal vertex-skinned PBR Surfel render
    let (rgba_norm, st_norm) = renderer
        .render_rgba8_frame(&bundle_a, &snap, 256, 256)
        .expect("normal surfel render should succeed");
    assert_eq!(st_norm.surfel_instances, 1);
    assert_eq!(st_norm.surfel_compute_draws, 0);
    assert_eq!(st_norm.surfel_ewa_draws, 1);
    assert!(st_norm.active_surfels > 200);
    let bg = [22u8, 26, 36];
    let lit_px = rgba_norm
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| {
            px[0].abs_diff(bg[0]) > 5 || px[1].abs_diff(bg[1]) > 5 || px[2].abs_diff(bg[2]) > 5
        })
        .count();
    assert!(
        lit_px > 2500,
        "expected solid rendered surfel sphere, got {lit_px} px"
    );

    // 2. P1 Compute pre-transform path renders visibly matching sphere
    let mut compute_snap = snap.clone();
    compute_snap.surfel_use_compute = true;
    let (rgba_comp, st_comp) = renderer
        .render_rgba8_frame(&bundle_a, &compute_snap, 256, 256)
        .expect("compute pre-transform surfel render should succeed");
    assert_eq!(st_comp.surfel_instances, 1);
    let comp_px = rgba_comp
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| {
            px[0].abs_diff(bg[0]) > 5 || px[1].abs_diff(bg[1]) > 5 || px[2].abs_diff(bg[2]) > 5
        })
        .count();
    assert!(
        comp_px > 2500,
        "expected compute surfel sphere, got {comp_px} px"
    );

    // Keep the projected XY position fixed but move the sphere past the near/far planes.
    let (.., forward) = crate::morph::camera_basis_from_state(snap.camera);
    for offset in [-3000.0, 3000.0] {
        let mut outside = compute_snap.clone();
        outside.transparent_bg = true;
        outside.camera.target += forward * offset;
        let (rgba, stats) = renderer
            .render_rgba8_frame(&bundle_a, &outside, 128, 128)
            .unwrap();
        assert_eq!(stats.surfel_instances, 1);
        assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0));
    }

    // 3. Optional 1px silhouette outline (`mat_kind = 9`) visibly changes edge pixels
    let mut outline_snap = snap.clone();
    outline_snap.surfel_instances[0].outline_enabled = true;
    let (rgba_out, _) = renderer
        .render_rgba8_frame(&bundle_a, &outline_snap, 256, 256)
        .expect("outlined surfel render should succeed");
    assert_ne!(
        rgba_norm, rgba_out,
        "1px silhouette outline must visibly change silhouette"
    );

    // 3b. Double-sided + unlit anime EWA path (`mat_kind = 10`) renders cleanly and differs from PBR studio shading
    let mut anime_surfel = surfel.clone();
    anime_surfel.double_sided = true;
    anime_surfel.unlit_shading = true;
    let bundle_anime = make_surfel_bundle(anime_surfel);
    renderer.try_upload_bundle(&bundle_anime).unwrap();
    let (rgba_anime, _) = renderer
        .render_rgba8_frame(&bundle_anime, &snap, 256, 256)
        .expect("double-sided unlit anime EWA surfel render should succeed");
    let anime_px = rgba_anime
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| {
            px[0].abs_diff(bg[0]) > 5 || px[1].abs_diff(bg[1]) > 5 || px[2].abs_diff(bg[2]) > 5
        })
        .count();
    assert!(
        anime_px > 2500,
        "expected solid anime EWA surfel sphere, got {anime_px} px"
    );
    assert_ne!(
        rgba_norm, rgba_anime,
        "unlit anime shading must visibly differ from PBR studio shading"
    );
    renderer.try_upload_bundle(&bundle_a).unwrap();

    // 4. Unified GPU Shatter & Singularity (zero CPU resampling!)
    let mut shatter_snap = snap.clone();
    shatter_snap.shatter_mode = 0;
    shatter_snap.shatter_amount = 0.55;
    let (rgba_shat, st_shat) = renderer
        .render_rgba8_frame(&bundle_a, &shatter_snap, 256, 256)
        .expect("surfel GPU shatter render should succeed");
    assert_eq!(st_shat.active_surfels, st_norm.active_surfels);
    assert_ne!(
        rgba_norm, rgba_shat,
        "GPU surfel shatter must disperse surfels"
    );

    let mut implode_snap = snap.clone();
    implode_snap.shatter_mode = 1;
    implode_snap.shatter_amount = 0.7;
    let (rgba_imp, _) = renderer
        .render_rgba8_frame(&bundle_a, &implode_snap, 256, 256)
        .expect("surfel GPU singularity render should succeed");
    assert_ne!(
        rgba_shat, rgba_imp,
        "singularity collapse must differ from shatter"
    );

    // Point lists bypass compute even when explicitly requested.
    implode_snap.shatter_amount = 0.95;
    implode_snap.surfel_use_compute = true;
    let (_, points) = renderer
        .render_rgba8_frame(&bundle_a, &implode_snap, 256, 256)
        .unwrap();
    assert_eq!(points.surfel_compute_draws, 0);
    assert_eq!(points.surfel_ewa_draws, 0);
    assert_eq!(points.surfel_point_draws, 1);

    // 5. Dual-endpoint Surfel <-> Surfel full-PBR Cross-Form Morph (8B index pairs)
    let captured = renderer
        .capture_primary_surfel_endpoint(&bundle_a, &snap)
        .expect("capture primary surfel endpoint");
    let mut surfel_b = surfel;
    surfel_b.id = "sphere_blue".into();
    for w in &mut surfel_b.points {
        let mut b = w[2].to_le_bytes();
        b[0] = 48;
        b[1] = 140;
        b[2] = 240;
        w[2] = u32::from_le_bytes(b);
    }
    let bundle_b = make_surfel_bundle(surfel_b);
    renderer.try_upload_bundle(&bundle_b).unwrap();
    let mut sim_b = VoxletSimulation::new(bundle_b.clone());
    let snap_b = sim_b.evaluate_snapshot();
    assert!(renderer.begin_surfel_cross_form_morph(captured, &bundle_b, &snap_b, 500.0, 1));
    assert!(renderer.advance_cross_form_morph(250.0, [0.22, 1.0], [0.36, 1.0], 0.65));
    let (rgba_morph, st_morph) = renderer
        .render_rgba8_frame(&bundle_b, &snap_b, 256, 256)
        .expect("dual-endpoint surfel morph render should succeed");
    assert_eq!(st_morph.surfel_instances, 1);
    assert_eq!(st_morph.active_surfels, count);
    assert_ne!(rgba_norm, rgba_morph);
}

#[test]
fn oblique_particle_plane_keeps_a_solid_interior_for_both_tangent_orders() {
    use voxlet_format::{SurfelAsset, UnpackedSurfel};
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    // Both bind matrices are identity at rest. Replace the sphere samples with
    // a 16 x 16 plane centered at the existing camera target.
    let mut asset = skinned_sphere(32 * 32);
    for (i, point) in asset.points.iter_mut().enumerate() {
        *point = SurfelAsset::pack_point(
            asset.bounds_min,
            asset.bounds_max,
            asset.radius_scale,
            &UnpackedSurfel {
                pos: [
                    (i % 32) as f32 * 0.5 - 7.75,
                    (i / 32) as f32 * 0.5 - 7.75,
                    10.0,
                ],
                normal: [0., 0., 1.],
                radius: 0.395,
                rgb: [246, 178, 94],
                metallic: 0.,
                roughness: 1.,
                emissive: 0.4,
            },
        );
    }
    let bundle = make_surfel_bundle(asset);
    renderer.try_upload_bundle(&bundle).unwrap();
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.camera.pitch_rad = 0.085;
    for yaw in [0., std::f32::consts::FRAC_PI_2] {
        sim.camera.yaw_rad = yaw;
        let mut snap = sim.evaluate_snapshot();
        for compute in [false, true] {
            snap.surfel_use_compute = compute;
            let (rgba, stats) = renderer
                .render_rgba8_frame(&bundle, &snap, 256, 256)
                .unwrap();
            assert_eq!(stats.surfel_ewa_draws, 1);
            let holes = (125..131)
                .flat_map(|y| (80..176).map(move |x| y * 256 + x))
                .filter(|&i| rgba[4 * i] < 60)
                .count();
            assert_eq!(holes, 0, "yaw={yaw} compute={compute}");
        }
    }
}

#[test]
fn budget_below_one_tier_preserves_both_hemispheres() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    // Point IDs run from north to south. Taking the first quarter loses the entire south.
    let bundle = make_surfel_bundle(skinned_sphere(1024));
    renderer.try_upload_bundle(&bundle).unwrap();
    renderer.set_max_surfel_points_per_frame(256);
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.transparent_bg = true;
    sim.camera.pitch_rad = 0.;
    sim.camera.target = glam::Vec3::Z * 10.;
    sim.camera.ortho_height_voxels = 32.;
    let mut snap = sim.evaluate_snapshot();
    for compute in [false, true] {
        snap.surfel_use_compute = compute;
        let (rgba, stats) = renderer
            .render_rgba8_frame(&bundle, &snap, 256, 256)
            .unwrap();
        assert_eq!(stats.active_surfels, 256);
        for rows in [80..118, 138..176] {
            let covered = rows
                .flat_map(|y| (100..156).map(move |x| y * 256 + x))
                .filter(|i| rgba[i * 4 + 3] > 127)
                .count();
            assert!(covered > 1400, "compute={compute} covered={covered}");
        }
    }
}

#[test]
fn a_budget_between_tiers_keeps_the_base_and_fills_across_the_next_tier() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut sphere = skinned_sphere(1024);
    // Keep a complete first group and fill the remaining 192 slots across
    // the entire spatially ordered refinement, including its far end.
    sphere.lod_levels.insert(
        0,
        voxlet_format::SurfelLodLevel {
            count: 64,
            radius_multiplier: 2.0,
        },
    );
    let bundle = make_surfel_bundle(sphere);
    renderer.try_upload_bundle(&bundle).unwrap();
    renderer.set_max_surfel_points_per_frame(256);
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.transparent_bg = true;
    sim.camera.pitch_rad = 0.;
    sim.camera.target = glam::Vec3::Z * 10.;
    sim.camera.ortho_height_voxels = 32.;
    let mut snap = sim.evaluate_snapshot();
    for compute in [false, true] {
        snap.surfel_use_compute = compute;
        let frame = renderer
            .inspect_frame(&bundle, &snap, [256, 256], None)
            .unwrap();
        assert_eq!(frame.stats.active_surfels, 256);
        let draw = frame.allocations[0];
        assert_eq!(draw.sample_interval, Some([64, 1024]));
        assert_eq!(draw.compute, compute);
        assert!((1.0..2.0).contains(&draw.radius_mul));
        for rows in [80..118, 138..176] {
            let covered = rows
                .flat_map(|y| (100..156).map(move |x| y * 256 + x))
                .filter(|i| frame.rgba[i * 4 + 3] > 127)
                .count();
            assert!(covered > 1400, "compute={compute} covered={covered}");
        }
    }
}

#[test]
fn fixed_surface_sampling_matches_single_tier_reviews_and_restores_automatic_lod() {
    use voxlet_format::surfel::SurfelDetail;

    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut sphere = skinned_sphere(1024);
    sphere.lod_levels.insert(
        0,
        voxlet_format::SurfelLodLevel {
            count: 64,
            radius_multiplier: 2.,
        },
    );
    let bundle = make_surfel_bundle(sphere);
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.camera.pitch_rad = 0.;
    sim.camera.target = glam::Vec3::Z * 10.;
    sim.camera.ortho_height_voxels = 32.;
    let snap = sim.evaluate_snapshot();
    renderer.try_upload_bundle(&bundle).unwrap();
    let before = renderer
        .inspect_frame(&bundle, &snap, [256, 256], None)
        .unwrap();
    assert_eq!(before.stats.active_surfels, 1024);
    renderer.set_max_surfel_points_per_frame(256);
    for (tier, expected) in [(SurfelDetail::Coarse, 64), (SurfelDetail::Full, 256)] {
        renderer.set_surfel_detail(Some(tier));
        let pinned = renderer
            .inspect_frame(&bundle, &snap, [256, 256], None)
            .unwrap();
        assert_eq!(pinned.stats.active_surfels, expected);
        // The command-line evidence path loads a copy with only one tier.
        let mut review = bundle.clone();
        let levels = &mut review.surfels[0].lod_levels;
        *levels = vec![*tier.level(levels).unwrap()];
        renderer.set_surfel_detail(None);
        renderer.try_upload_bundle(&review).unwrap();
        let reference = renderer
            .inspect_frame(&review, &snap, [256, 256], None)
            .unwrap();
        assert_eq!(
            pinned.allocations[0].sample_interval,
            reference.allocations[0].sample_interval
        );
        assert!(pinned.rgba == reference.rgba);
        renderer.try_upload_bundle(&bundle).unwrap();
    }
    renderer.set_max_surfel_points_per_frame(crate::surfel_rt::DEFAULT_MAX_SURFEL_POINTS_PER_FRAME);
    let restored = renderer
        .inspect_frame(&bundle, &snap, [256, 256], None)
        .unwrap();
    assert!(before.rgba == restored.rgba);
}

#[test]
fn omission_reuses_the_peers_actual_budget_without_affecting_later_frames() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = make_surfel_bundle(skinned_sphere(1024));
    let mut peer = bundle.actors[0].clone();
    peer.id = "peer".into();
    peer.initial_position = [18., 0., 0.];
    bundle.actors.push(peer);
    renderer.try_upload_bundle(&bundle).unwrap();
    renderer.set_max_surfel_points_per_frame(501);
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.transparent_bg = true;
    sim.camera.target = glam::Vec3::new(9., 0., 10.);
    sim.camera.yaw_rad = 0.;
    sim.camera.pitch_rad = 0.;
    sim.camera.ortho_height_voxels = 48.;
    let mut observation = sim.step_observed(0.);
    for compute in [false, true] {
        observation.frame.surfel_use_compute = compute;
        let original = observation.actor("hero").unwrap();
        let frame = renderer
            .inspect_frame(
                &bundle,
                &observation.frame,
                [256, 256],
                Some((original, Some(0))),
            )
            .unwrap();
        assert_eq!(frame.allocations.len(), 2);
        let peer = frame.allocations[1];
        assert_eq!(peer.sample_interval, Some([0, 1024]));
        assert_eq!(peer.compute, compute);
        assert_eq!(peer.count, 251);
        assert!(peer.desired > peer.count);
        assert_eq!(frame.stats.active_surfels, 501);
        let (reference, stats) = frame.reference.unwrap();
        assert_eq!(stats.active_surfels, 251);
        assert_ne!(reference, frame.rgba);
        let mut covered = 0;
        for y in 0..256 {
            for x in 160..240 {
                let i = 4 * (y * 256 + x);
                covered += usize::from(reference[i + 3] > 127);
                assert!((0..4).all(|k| reference[i + k].abs_diff(frame.rgba[i + k]) <= 1));
            }
        }
        assert!(covered > 1000);
        let (_, next) = renderer
            .render_rgba8_frame(&bundle, &observation.frame, 256, 256)
            .unwrap();
        assert_eq!(next.active_surfels, 501);
    }
}
