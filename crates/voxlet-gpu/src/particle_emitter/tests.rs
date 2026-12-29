use super::*;
use crate::{
    tests::{make_card_test_bundle, new_headless_or_skip},
    VoxletGpuRenderer,
};
use voxlet_sim::{packet::HostPacket, VoxletSimulation};

impl Emitter {
    /// Read indirect args and the first position/velocity pair without mapping live buffers.
    fn probe(&self, device: &Device, queue: &Queue) -> ([u32; 4], [f32; 8]) {
        let dst = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-test-readback"),
            size: 48,
            usage: Usage::COPY_DST | Usage::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.indirect[self.current], 0, &dst, 0, 16);
        encoder.copy_buffer_to_buffer(&self.state[self.current], 0, &dst, 16, 32);
        queue.submit([encoder.finish()]);
        let slice = dst.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range().unwrap();
        (
            bytemuck::pod_read_unaligned(&mapped[..16]),
            bytemuck::pod_read_unaligned(&mapped[16..]),
        )
    }
}

#[test]
fn persistent_particles_ping_pong_bounce_expire_and_reset() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_card_test_bundle();
    world.actors.clear();
    world.environment.base_ground_z = 8.0;
    world.environment.wind_direction = [1.0, 0.0];
    world.environment.wind_strength = 4.0;
    gpu.try_upload_bundle(&world).unwrap();
    let mut sim = VoxletSimulation::new(world);
    sim.transparent_bg = true;
    let render = |gpu: &mut VoxletGpuRenderer, sim: &mut VoxletSimulation, dt: f32| {
        let snap = sim.step(dt);
        gpu.render_rgba8_frame(&sim.bundle, &snap, 96, 96).unwrap()
    };
    let probe = |gpu: &VoxletGpuRenderer| {
        gpu.persistent
            .as_ref()
            .unwrap()
            .probe(&gpu.device, &gpu.queue)
    };
    let (empty, stats) = render(&mut gpu, &mut sim, 0.);
    assert_eq!(stats.persistent_particles_capacity, 0);
    assert!(gpu.persistent.is_none());
    sim.receive_packet_json(
        r#"{
            "cmd":"spawnParticleBurst","origin":[0,0,8.5],"count":3,"speed":0,
            "spread":0,"lifetime_sec":1,"gravity":-16,"size":6,
            "color_rgba":[255,0,0,255],"end_color_rgba":[0,255,0,255],
            "emissive":1,"drag":0,"bounce":0.5
        }"#,
    )
    .unwrap();
    // A pending burst belongs to the next real step, even after repeated peeks.
    assert!(sim.peek_world().frame.particle_bursts.is_empty());
    assert!(sim.peek_observed().frame.particle_bursts.is_empty());
    let (born, stats) = render(&mut gpu, &mut sim, 0.);
    assert_eq!(stats.persistent_particles_capacity, CAPACITY);
    assert_ne!(empty, born);
    assert_eq!(
        probe(&gpu),
        ([4, 3, 0, 0], [0., 0., 8.5, 0., 0., 0., 0., 1.])
    );
    let mut observation = sim.peek_observed().frame;
    observation.frame_id += 50;
    observation.dt_sec = 2.;
    let frozen = probe(&gpu);
    for (live, expected) in [(true, &born), (false, &empty), (true, &born)] {
        let (image, _) = gpu
            .render_observation(&sim.bundle, &observation, [96, 96], 1, live)
            .unwrap();
        assert_eq!(&image, expected);
        assert_eq!(probe(&gpu), frozen);
    }
    gpu.render_observation(&sim.bundle, &observation, [96, 96], 3, false)
        .unwrap();
    assert_eq!(gpu.pixel_upscale, 1);
    assert_eq!(probe(&gpu), frozen);
    sim.paused = true;
    assert_eq!(render(&mut gpu, &mut sim, 500.).0, born);
    sim.paused = false;
    let (bounced, _) = render(&mut gpu, &mut sim, 250.);
    assert_ne!(born, bounced);
    // dz = -16 * .25^2, reflected vz = 4 * .5. Wind accelerates x.
    assert_eq!(
        probe(&gpu),
        ([4, 3, 0, 0], [0.25, 0., 8., 0.25, 1., 0., 2., 1.])
    );
    let (expired, _) = render(&mut gpu, &mut sim, 750.);
    assert_eq!(probe(&gpu).0, [4, 0, 0, 0]);
    assert_eq!(expired, empty);
    assert_eq!(
        render(&mut gpu, &mut sim, 16.)
            .1
            .persistent_particles_capacity,
        0
    );

    let emitter = |enabled| HostPacket::SetParticleEmitter {
        enabled,
        origin: [0., 0., 10.],
        rate: 2.,
        speed: 1.,
        spread: 0.,
        lifetime_sec: 2.,
        gravity: 0.,
        size: 3.,
        color_rgba: [255; 4],
        end_color_rgba: [0; 4],
        emissive: 0.,
        drag: 1.,
        bounce: 0.,
    };
    sim.apply_packet(emitter(true));
    render(&mut gpu, &mut sim, 250.);
    assert_eq!(probe(&gpu).0, [4, 0, 0, 0]);
    render(&mut gpu, &mut sim, 250.);
    assert_eq!(probe(&gpu).0, [4, 1, 0, 0]);
    sim.apply_packet(emitter(false));
    sim.apply_packet(HostPacket::SetShatter { amount: 0.8 });
    render(&mut gpu, &mut sim, 500.);
    let (args, p) = probe(&gpu);
    assert_eq!(args, [4, 1, 0, 0]);
    assert!((p[6] - (-0.5f32).exp()).abs() < 1e-5);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    assert!(gpu.persistent.is_none());
}

#[test]
fn persistent_bursts_share_capacity_without_evicting_survivors() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let burst = |count, lifetime_sec| HostPacket::SpawnParticleBurst {
        origin: [0., 0., 9.],
        count,
        speed: 1.,
        spread: std::f32::consts::PI,
        lifetime_sec,
        gravity: 0.,
        size: 0.1,
        color_rgba: [255; 4],
        end_color_rgba: [255; 4],
        emissive: 1.,
        drag: 0.,
        bounce: 0.5,
    };
    let mut step = |sim: &mut VoxletSimulation, dt: f32| {
        let snap = sim.step(dt);
        gpu.render_rgba8_frame(&sim.bundle, &snap, 48, 48).unwrap();
        gpu.persistent
            .as_ref()
            .unwrap()
            .probe(&gpu.device, &gpu.queue)
            .0
    };
    sim.apply_packet(burst(7, 3.));
    sim.apply_packet(burst(u32::MAX, 1.));
    assert_eq!(step(&mut sim, 0.), [4, CAPACITY, 0, 0]);
    sim.apply_packet(burst(50, 3.));
    assert_eq!(step(&mut sim, 500.), [4, CAPACITY, 0, 0]);
    sim.apply_packet(burst(2, 1.));
    assert_eq!(step(&mut sim, 500.), [4, 9, 0, 0]);
    assert_eq!(step(&mut sim, 1000.), [4, 7, 0, 0]);
    assert_eq!(step(&mut sim, 1000.), [4, 0, 0, 0]);
}

#[test]
fn persistent_snapshot_consumes_bursts_once_and_accumulates_fractional_rates() {
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    let mut queue = SpawnQueue::default();
    let params = ParticleParams {
        origin: [1., 2., 3.],
        speed: 4.,
        spread: 0.5,
        lifetime_sec: 2.,
        gravity: -8.,
        size: 4.,
        color_rgba: [1, 2, 3, 4],
        end_color_rgba: [5, 6, 7, 8],
        emissive: 1.,
        drag: 0.2,
        bounce: 0.4,
    };
    sim.set_particle_emitter(Some(voxlet_sim::ParticleEmitter { rate: 2., params }));
    sim.spawn_particle_burst(voxlet_sim::ParticleBurst { count: 5, params });
    sim.spawn_particle_burst(voxlet_sim::ParticleBurst {
        count: u32::MAX,
        params,
    });
    sim.paused = true;
    let base = sim.step_observed(500.);
    let first = sim
        .evaluate_view(
            &base,
            &voxlet_sim::ViewSpec {
                view_id: "side".into(),
                camera: voxlet_sim::CameraState {
                    yaw_rad: 1.,
                    ..base.frame.camera
                },
                camera_version: 1,
                parallax_strength: 0.,
                lod_bias: 1.,
            },
        )
        .frame;
    assert_eq!(first.dt_sec, 0.);
    assert_eq!(first.particle_bursts.len(), 2);
    assert_eq!(queue.prepare(&first), Some(0.));
    assert_eq!(queue.prepare(&base.frame), None);
    assert_eq!(queue.prepare(&first), None);
    assert_eq!(queue.spawn_count(), CAPACITY);
    assert_eq!(queue.batches.len(), 2);
    assert_eq!(
        queue.batches[0].colors_end_index,
        [0x04030201, 0x08070605, 5, 0]
    );
    sim.paused = false;
    sim.time_scale = 0.5;
    for expected in [0, 1] {
        let snap = sim.step(500.);
        assert!(snap.particle_bursts.is_empty());
        assert_eq!(snap.dt_sec, 0.25);
        assert_eq!(queue.prepare(&snap), Some(snap.dt_sec));
        assert_eq!(queue.spawn_count(), expected);
    }
    sim.set_particle_emitter(None);
    let last = sim.step(4000.);
    assert_eq!(queue.prepare(&last), Some(last.dt_sec));
    assert_eq!(queue.spawn_count(), 0);
    assert_eq!(queue.remaining_sec, 0.);
}

#[test]
fn persistent_shader_layout_matches_buffers_and_auto_bindings() {
    use wgpu::naga::{self, valid::*};
    let m = naga::front::wgsl::parse_str(crate::pipelines::PARTICLE_EMITTER_WGSL_SOURCE).unwrap();
    let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&m)
        .unwrap();
    for (name, size) in [
        ("PersistentParticle", 64),
        ("ParticleDrawArgs", std::mem::size_of_val(&RESET)),
        ("ParticleStep", 16),
        ("SpawnBatch", std::mem::size_of::<SpawnBatch>()),
    ] {
        let ty = m
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some(name))
            .unwrap()
            .1;
        let naga::TypeInner::Struct { span, .. } = &ty.inner else {
            panic!("expected struct")
        };
        assert_eq!(*span as usize, size);
    }
    let mut render = std::collections::BTreeSet::new();
    for (i, ep) in m.entry_points.iter().enumerate() {
        let uses = info.get_entry_point(i);
        let bindings: Vec<_> = m
            .global_variables
            .iter()
            .filter_map(|(handle, var)| {
                let b = var.binding.as_ref()?;
                (!uses[handle].is_empty()).then_some(b.binding)
            })
            .collect();
        if ep.stage == naga::ShaderStage::Compute {
            assert_eq!(ep.workgroup_size, [WORKGROUP, 1, 1]);
            if ep.name == "cs_particle_index" {
                assert_eq!(bindings, [4, 5, 7, 8]);
            } else {
                assert_eq!(bindings, [0, 4, 5, 6, 7, 8, 9]);
            }
        } else {
            render.extend(bindings);
        }
    }
    assert_eq!(render.into_iter().collect::<Vec<_>>(), [0, 4]);
}

#[test]
fn skipped_draws_age_old_particles_once_and_preserve_new_births() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let burst = |count, lifetime_sec| HostPacket::SpawnParticleBurst {
        count,
        lifetime_sec,
        origin: [0., 0., 4.],
        speed: 0.,
        gravity: 0.,
        spread: 0.,
        size: 2.,
        color_rgba: [255; 4],
        end_color_rgba: [255; 4],
        emissive: 0.,
        drag: 0.,
        bounce: 0.,
    };
    let count = |gpu: &VoxletGpuRenderer| {
        gpu.persistent
            .as_ref()
            .map_or(0, |p| p.probe(&gpu.device, &gpu.queue).0[1])
    };
    sim.apply_packet(burst(3, 0.02));
    let first = sim.evaluate_snapshot();
    gpu.render_rgba8_frame(&sim.bundle, &first, 64, 64).unwrap();
    assert_eq!(count(&gpu), 3);
    sim.apply_packet(burst(2, 0.03));
    let skipped = sim.step(40.);
    gpu.advance_unpresented_particles(&sim.bundle, &skipped, [64, 64]);
    assert_eq!(count(&gpu), 2);
    gpu.advance_unpresented_particles(&sim.bundle, &skipped, [64, 64]);
    let redraw = sim.evaluate_snapshot();
    gpu.render_rgba8_frame(&sim.bundle, &redraw, 64, 64)
        .unwrap();
    assert_eq!(count(&gpu), 2);
    let end = sim.step(40.);
    gpu.advance_unpresented_particles(&sim.bundle, &end, [64, 64]);
    assert_eq!(count(&gpu), 0);
}

#[test]
fn replayed_translucent_particles_keep_emission_order_after_mixed_expiry() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut render = || {
        let mut world = make_card_test_bundle();
        world.actors.clear();
        gpu.try_upload_bundle(&world).unwrap();
        let mut sim = VoxletSimulation::new(world);
        sim.transparent_bg = true;
        let burst = |count, lifetime_sec, color| HostPacket::SpawnParticleBurst {
            origin: [0., 0., 10.],
            count,
            speed: 26.,
            spread: std::f32::consts::PI,
            lifetime_sec,
            gravity: 0.,
            size: 2.8,
            color_rgba: color,
            end_color_rgba: color,
            emissive: 0.,
            drag: 0.,
            bounce: 0.,
        };
        sim.apply_packet(burst(145, 1., [255, 80, 0, 125]));
        sim.apply_packet(burst(163, 0.02, [0, 255, 0, 160]));
        sim.apply_packet(burst(264, 1., [0, 100, 255, 145]));
        let born = sim.step(0.);
        gpu.render_rgba8_frame(&sim.bundle, &born, 128, 128)
            .unwrap();
        sim.apply_packet(burst(28, 1., [255, 235, 70, 160]));
        let next = sim.step(150.);
        let pixels = gpu
            .render_rgba8_frame(&sim.bundle, &next, 128, 128)
            .unwrap()
            .0;
        let (args, first) = gpu
            .persistent
            .as_ref()
            .unwrap()
            .probe(&gpu.device, &gpu.queue);
        assert_eq!(args[1], 145 + 264 + 28);
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        (pixels, first)
    };
    let (reference, first) = render();
    for _ in 0..3 {
        let (pixels, repeated) = render();
        assert_eq!(first, repeated);
        assert!(reference == pixels, "alpha blend order changed on replay");
    }
}
