use super::*;
use crate::{
    readback::readback_texture_rgba8,
    tests::{
        make_card_test_bundle, make_surfel_bundle, new_headless_or_skip, skinned_sphere,
        sparse_test_bundle,
    },
    EffectCommand,
};
use serde_json::json;
use voxlet_format::ParticleMotion;
use voxlet_sim::{observation::ObservedFrame, packet::HostPacket, VoxletSimulation};

mod performance;
mod replay;

const SIDE: u32 = 64;
const SIZE: [u32; 2] = [SIDE; 2];

fn scene() -> VoxletSimulation {
    let mut world = make_card_test_bundle();
    world.actors[0].initial_position[0] = -10.;
    moving_actor(world)
}

fn moving_actor(world: VoxletWorldBundle) -> VoxletSimulation {
    let mut sim = VoxletSimulation::new(world);
    sim.transparent_bg = true;
    sim.try_apply_packet(HostPacket::SetActorTransform {
        actor_id: "pet_0".into(),
        position: [10., 0., 0.],
        yaw: 0.5,
        scale: None,
        duration_ms: 12_000,
    })
    .unwrap();
    sim.try_apply_packet(HostPacket::PlayActorParticles {
        actor_id: "pet_0".into(),
        motion: ParticleMotion::Eclipse,
        duration_ms: 1500,
    })
    .unwrap();
    sim
}

fn effects() -> EffectCommand {
    serde_json::from_value(json!({
        "op":"play", "id":"motion", "startMs":0,
        "tracks":[
            {"at":{"actor":"pet_0","bone":"root","offset":[0,0,18]},
             "durationMs":12000,"color":0x00ffff,"depth":0.,
             "effect":{"kind":"trail","width":5,"historyMs":900}},
            {"at":{"actor":"pet_0","offset":[4,0,4]},
             "durationMs":12000,"color":0x55ff00,"depth":0.,
             "effect":{"kind":"shockwave","radius":10,"width":2}}
        ]
    }))
    .unwrap()
}

struct Output {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Output {
    fn new(gpu: &VoxletGpuRenderer) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: gpu.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        Self { texture, view }
    }

    fn read(&self, gpu: &VoxletGpuRenderer) -> Vec<u8> {
        readback_texture_rgba8(&gpu.device, &gpu.queue, &self.texture, SIDE, SIDE).unwrap()
    }

    fn play(
        &self,
        gpu: &mut VoxletGpuRenderer,
        bundle: &VoxletWorldBundle,
        sample: &ObservedFrame,
    ) {
        gpu.prepare_effects(bundle, &sample.frame, &sample.actors, SIZE);
        gpu.render_to_view(bundle, &sample.frame, &self.view, SIDE, SIDE);
    }
}

#[test]
fn local_output_matches_full_replay_on_all_360_frames() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut control = VoxletGpuRenderer::with_device(
        gpu.device.clone(),
        gpu.queue.clone(),
        gpu.surface_format,
        1,
    );
    let world = performance::world();
    let mut sim = performance::stage(&world);
    let mut record = performance::Recording::default();
    let mut events = Vec::new();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    control.try_upload_bundle(&sim.bundle).unwrap();
    gpu.apply_effect_command(&sim.bundle, effects()).unwrap();
    let output = Output::new(&gpu);
    let mut committed = 0;
    let mut previous = Vec::new();
    let mut changes = 0;
    let mut particle_frames = 0;
    for i in 0..360 {
        // Match the Studio manifest's floor(i * 1000 / 30) boundaries while
        // preserving the original 40 Hz input, including its 25 ms steps.
        let time = i * 1000 / 30;
        let steps = time / 25;
        while committed < steps {
            let sample = sim.step_rendered(25.);
            output.play(&mut gpu, &sim.bundle, &sample);
            record.after_submission(&mut sim, &gpu, &sample);
            committed += 1;
        }
        events.extend(sim.drain_events());
        let delta = (time - steps * 25) as f32;
        let preview = sim.preview_rendered(delta);
        assert_eq!(preview.frame.time_ms, time);
        gpu.preview_to_view(
            &sim.bundle,
            &preview.frame,
            &preview.actors,
            &output.view,
            SIZE,
        )
        .unwrap();
        let rgba = output.read(&gpu);
        performance::check_pose(&preview, &rgba);
        if !preview.frame.actor_particles.is_empty() {
            particle_frames += 1;
        }

        // Independent oracle: reconstruct each output from time zero, including
        // trail history. Only its last step submits geometry to this same device.
        let mut replay = performance::stage(&world);
        control
            .apply_effect_command(&replay.bundle, EffectCommand::Clear {})
            .unwrap();
        control
            .apply_effect_command(&replay.bundle, effects())
            .unwrap();
        for _ in 0..steps {
            let source = replay.step_rendered(25.);
            assert!(control.advance_replay_frame(&replay.bundle, &source.frame, &source.actors));
            record.replay_at(&mut replay);
        }
        assert_eq!(json!(events), json!(replay.drain_events()));
        let expected = if delta == 0. {
            replay.evaluate_rendered()
        } else {
            replay.step_rendered(delta)
        };
        assert_eq!(preview.frame.time_ms, expected.frame.time_ms);
        assert_eq!(preview.actors.len(), 2);
        for actor in &preview.actors {
            let other = expected.actor(&actor.actor_id).unwrap();
            assert_eq!(actor.bones, other.bones);
            assert_eq!(actor.clock_ms, other.clock_ms);
        }
        output.play(&mut control, &replay.bundle, &expected);
        let full = output.read(&control);
        assert!(
            rgba == full,
            "different RGBA at output {i} ({} ms)",
            expected.frame.time_ms
        );
        assert_eq!(rgba[3], 0, "transparent corner at {i}");
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        if i == 180 {
            let mut wave = effects();
            let EffectCommand::Play { tracks, .. } = &mut wave else {
                unreachable!()
            };
            tracks.retain(|track| {
                matches!(track.effect, crate::effects::EffectKind::Shockwave { .. })
            });
            control.apply_effect_command(&replay.bundle, wave).unwrap();
            output.play(&mut control, &replay.bundle, &expected);
            let without_trail = output.read(&control);
            assert!(rgba != without_trail, "recorded trail must affect pixels");
            control
                .apply_effect_command(&replay.bundle, EffectCommand::Clear {})
                .unwrap();
            output.play(&mut control, &replay.bundle, &expected);
            assert!(
                without_trail != output.read(&control),
                "shockwave must affect pixels"
            );
        }
        changes += usize::from(i > 0 && previous != rgba);
        previous = rgba;
    }
    // The manifest stops at 11966 ms. Its final exposure still owns the
    // remaining two source steps, which must agree through the 12 s boundary.
    for _ in committed..480 {
        let sample = sim.step_rendered(25.);
        output.play(&mut gpu, &sim.bundle, &sample);
        record.after_submission(&mut sim, &gpu, &sample);
    }
    events.extend(sim.drain_events());
    let mut replay = performance::stage(&world);
    for _ in 0..480 {
        replay.step_rendered(25.);
        record.replay_at(&mut replay);
    }
    assert_eq!(sim.time_ms, 12000);
    let end = sim.evaluate_rendered();
    let expected = replay.evaluate_rendered();
    for actor in &end.actors {
        assert_eq!(actor.bones, expected.actor(&actor.actor_id).unwrap().bones);
    }
    assert_eq!(json!(events), json!(replay.drain_events()));
    performance::check_markers(&events);
    assert!(changes > 60 && particle_frames > 0);
    let info = gpu.adapter_info.unwrap();
    eprintln!("{} {:?}: 360/360 exact {SIDE}x{SIDE} RGBA frames, {changes} changes, {particle_frames} with actor particles", info.name, info.backend);
}

#[test]
fn future_expiry_preserves_the_live_effect_id_submitted_pixels_and_hit_frame() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = scene();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    gpu.apply_effect_command(&sim.bundle, effects()).unwrap();
    let output = Output::new(&gpu);
    let current = sim.step_rendered(6000.);
    output.play(&mut gpu, &sim.bundle, &current);
    let submission = gpu.live_layer_submission().unwrap();
    let live = output.read(&gpu);
    let mut end = sim.preview_rendered(6000.);
    end.frame.pixel_upscale_override = Some(2);
    let stats = gpu
        .preview_to_view(&sim.bundle, &end.frame, &end.actors, &output.view, SIZE)
        .unwrap();
    assert_eq!(stats.virtual_width, SIDE / 2);
    assert_eq!(gpu.live_layer_submission(), Some(submission));
    assert_eq!(gpu.last_render_stats().unwrap().virtual_width, SIDE);
    assert_eq!(gpu.pixel_upscale, 1);
    assert!(gpu.has_effects());
    assert!(gpu
        .pick_live_layer_at(&sim.bundle, current.frame.frame_id, SIZE, [0., 0.])
        .is_ok());
    assert!(gpu
        .pick_live_layer_at(&sim.bundle, end.frame.frame_id, SIZE, [0., 0.])
        .is_err());
    let (again, _) = gpu
        .render_observation(&sim.bundle, &current.frame, SIZE, 1, true)
        .unwrap();
    assert!(again == live);
    gpu.apply_effect_command(
        &sim.bundle,
        EffectCommand::Cancel {
            id: "motion".into(),
        },
    )
    .unwrap();
}

#[test]
fn preview_zoom_and_roster_change_leave_frozen_surface_and_brick_particles_intact() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let output = Output::new(&gpu);
    let mut sphere = skinned_sphere(1024);
    sphere.lod_levels.insert(
        0,
        voxlet_format::SurfelLodLevel {
            count: 64,
            radius_multiplier: 2.,
        },
    );
    let mut sim = VoxletSimulation::new(make_surfel_bundle(sphere));
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let near = sim.evaluate_rendered();
    assert!(!gpu.advance_replay_frame(&sim.bundle, &near.frame, &near.actors));
    output.play(&mut gpu, &sim.bundle, &near);
    assert_eq!(gpu.last_render_stats().unwrap().active_surfels, 1024);
    sim.camera.ortho_height_voxels = 512.;
    let far = sim.preview_rendered(25.);
    let preview = gpu
        .preview_to_view(&sim.bundle, &far.frame, &far.actors, &output.view, SIZE)
        .unwrap();
    assert_eq!(preview.active_surfels, 64);
    // Shattering freezes the previous LOD even at the new zoom.
    sim.try_apply_packet(HostPacket::SetShatter { amount: 0.2 })
        .unwrap();
    let shatter = sim.step_rendered(25.);
    output.play(&mut gpu, &sim.bundle, &shatter);
    assert_eq!(gpu.last_render_stats().unwrap().active_surfels, 1024);

    let block = [0xff80_60e0u32, 0x0050_8080].repeat(512);
    let mut sim = VoxletSimulation::new(sparse_test_bundle(vec![0], vec![block]));
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    sim.try_apply_packet(HostPacket::SetShatter { amount: 0.2 })
        .unwrap();
    let solo = sim.evaluate_rendered();
    assert!(!gpu.advance_replay_frame(&sim.bundle, &solo.frame, &solo.actors));
    output.play(&mut gpu, &sim.bundle, &solo);
    let live = output.read(&gpu);
    sim.try_apply_packet(HostPacket::SpawnActor {
        actor_id: "copy".into(),
        template_id: "pet_0".into(),
        position: [12., 0., 0.],
        yaw: 0.,
    })
    .unwrap();
    let pair = sim.preview_rendered(0.);
    gpu.preview_to_view(&sim.bundle, &pair.frame, &pair.actors, &output.view, SIZE)
        .unwrap();
    assert!(output.read(&gpu) != live);
    assert_eq!(gpu.brick_shatter_cache.unwrap().count, 512);
    output.play(&mut gpu, &sim.bundle, &solo);
    assert!(output.read(&gpu) == live);
}

#[test]
fn irreversible_particles_and_cross_form_transitions_request_independent_replay() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = scene();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let output = Output::new(&gpu);
    sim.receive_packet_json(
        r#"{
        "cmd":"spawnParticleBurst","origin":[0,0,8],"count":3,"speed":0,
        "spread":0,"lifetime_sec":1,"gravity":0,"size":3,
        "color_rgba":[255,0,0,255],"end_color_rgba":[0,255,0,255],
        "emissive":0,"drag":0,"bounce":0
    }"#,
    )
    .unwrap();
    let sample = sim.preview_rendered(10.);
    assert!(!gpu.can_preview(&sample.frame));
    assert!(!gpu.advance_replay_frame(&sim.bundle, &sample.frame, &sample.actors));
    let mut emission = sample.frame.clone();
    emission.particle_emitter = Some(voxlet_sim::ParticleEmitter {
        rate: 10.,
        params: emission.particle_bursts.pop().unwrap().params,
    });
    assert!(!gpu.can_preview(&emission));
    assert!(!gpu.advance_replay_frame(&sim.bundle, &emission, &sample.actors));
    assert!(gpu
        .preview_to_view(
            &sim.bundle,
            &sample.frame,
            &sample.actors,
            &output.view,
            SIZE
        )
        .is_err());
    assert!(gpu.persistent.is_none());
    let actual = sim.step_rendered(10.);
    output.play(&mut gpu, &sim.bundle, &actual);
    assert!(gpu.persistent_particles_active());
    let next = sim.preview_rendered(5.);
    assert!(next.frame.particle_bursts.is_empty());
    assert!(!gpu.can_preview(&next.frame));
    assert!(!gpu.advance_replay_frame(&sim.bundle, &next.frame, &next.actors));
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    assert!(gpu.can_preview(&next.frame));
    let points = crate::morph::extract_snapshot_morph_points(&sim.bundle, &next.frame, 256);
    gpu.begin_cross_form_morph(&points, &sim.bundle, &next.frame, 500., 1);
    assert!(!gpu.can_preview(&next.frame));
    assert!(!gpu.advance_replay_frame(&sim.bundle, &next.frame, &next.actors));
}
