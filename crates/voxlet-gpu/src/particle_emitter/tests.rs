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

    fn probe_indirect(&self, device: &Device, queue: &Queue) -> Vec<u32> {
        let size = self.indirect[self.current].size();
        let dst = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-test-indirect-readback"),
            size,
            usage: Usage::COPY_DST | Usage::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.indirect[self.current], 0, &dst, 0, size);
        queue.submit([encoder.finish()]);
        let slice = dst.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range().unwrap();
        mapped
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect()
    }

    fn probe_particle(&self, device: &Device, queue: &Queue, index: u32) -> [f32; 8] {
        let dst = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle-test-slot-readback"),
            size: 32,
            usage: Usage::COPY_DST | Usage::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(
            &self.state[self.current],
            PARTICLE_BYTES * u64::from(index),
            &dst,
            0,
            32,
        );
        queue.submit([encoder.finish()]);
        let slice = dst.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range().unwrap();
        bytemuck::pod_read_unaligned(&mapped[..32])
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
    assert_eq!(stats.persistent_particles_capacity, INITIAL_CAPACITY);
    assert_eq!(
        gpu.persistent.as_ref().unwrap().capacity(),
        INITIAL_CAPACITY
    );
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
        ("ParticleStep", std::mem::size_of::<ParticleStepParams>()),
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
    let draw_args = m
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("ParticleDrawArgs"))
        .unwrap()
        .1;
    let naga::TypeInner::Struct { members, span } = &draw_args.inner else {
        panic!("expected struct")
    };
    let offsets: Vec<_> = members.iter().map(|member| member.offset).collect();
    assert_eq!(offsets, [0, 4, 8, 12, 16, 20]);
    let index_member = members.last().unwrap();
    assert_eq!(index_member.name.as_deref(), Some("index_data"));
    let naga::TypeInner::Array {
        size: naga::ArraySize::Dynamic,
        stride: 4,
        ..
    } = m.types[index_member.ty].inner
    else {
        panic!("expected dynamic u32 array")
    };
    assert!(*span as usize <= indirect_words(INITIAL_CAPACITY) * 4);
    assert_eq!(indirect_words(CAPACITY) * 4, 2580);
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

#[test]
fn persistent_particles_grow_across_frames_preserving_state_and_determinism() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let burst = |count| HostPacket::SpawnParticleBurst {
        origin: [0., 0., 10.],
        count,
        speed: 0.,
        spread: 0.,
        lifetime_sec: 4.,
        gravity: -8.,
        size: 4.,
        color_rgba: [255, 80, 0, 200],
        end_color_rgba: [255, 220, 40, 200],
        emissive: 0.5,
        drag: 0.,
        bounce: 0.5,
    };
    let mut run = || {
        let mut world = make_card_test_bundle();
        world.actors.clear();
        world.environment.base_ground_z = 0.0;
        world.environment.wind_direction = [1.0, 0.0];
        world.environment.wind_strength = 4.0;
        gpu.try_upload_bundle(&world).unwrap();
        let mut sim = VoxletSimulation::new(world);
        sim.transparent_bg = true;

        sim.apply_packet(burst(64));
        let frame0 = sim.step(0.);
        gpu.render_rgba8_frame(&sim.bundle, &frame0, 96, 96)
            .unwrap();
        {
            let emitter = gpu.persistent.as_ref().unwrap();
            assert_eq!(emitter.capacity(), INITIAL_CAPACITY);
            assert_eq!(emitter.last_dispatch_groups, 1);
            assert_eq!(emitter.probe(&gpu.device, &gpu.queue).0, [4, 64, 0, 0]);
        }

        sim.apply_packet(burst(240));
        let frame1 = sim.step(250.);
        gpu.render_rgba8_frame(&sim.bundle, &frame1, 96, 96)
            .unwrap();
        {
            let emitter = gpu.persistent.as_ref().unwrap();
            assert_eq!(emitter.capacity(), 512);
            assert_eq!(emitter.last_dispatch_groups, 2);
            assert_eq!(emitter.probe(&gpu.device, &gpu.queue).0, [4, 304, 0, 0]);
            for idx in [0, 63] {
                assert_eq!(
                    emitter.probe_particle(&gpu.device, &gpu.queue, idx),
                    [0.25, 0., 9.5, 0.25, 1., 0., -2., 4.]
                );
            }
            for idx in [64, 303] {
                assert_eq!(
                    emitter.probe_particle(&gpu.device, &gpu.queue, idx),
                    [0., 0., 10., 0., 0., 0., 0., 4.]
                );
            }
        }

        sim.apply_packet(burst(400));
        let frame2 = sim.step(250.);
        let (pixels, _) = gpu
            .render_rgba8_frame(&sim.bundle, &frame2, 96, 96)
            .unwrap();
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), 1024);
        assert_eq!(emitter.last_dispatch_groups, 4);
        assert_eq!(emitter.probe(&gpu.device, &gpu.queue).0, [4, 704, 0, 0]);
        let sampled =
            [0, 63, 64, 303, 304].map(|idx| emitter.probe_particle(&gpu.device, &gpu.queue, idx));
        assert_eq!(sampled[0], [0.75, 0., 8.5, 0.5, 2., 0., -4., 4.]);
        assert_eq!(sampled[1], [0.75, 0., 8.5, 0.5, 2., 0., -4., 4.]);
        assert_eq!(sampled[2], [0.25, 0., 9.5, 0.25, 1., 0., -2., 4.]);
        assert_eq!(sampled[3], [0.25, 0., 9.5, 0.25, 1., 0., -2., 4.]);
        assert_eq!(sampled[4], [0., 0., 10., 0., 0., 0., 0., 4.]);
        (pixels, sampled)
    };
    let (reference_pixels, reference_slots) = run();
    let (replay_pixels, replay_slots) = run();
    assert_eq!(reference_slots, replay_slots);
    assert_eq!(reference_pixels, replay_pixels);
}

#[test]
fn persistent_particles_adapt_dispatch_clear_stale_masks_and_reclaim_on_idle() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_card_test_bundle();
    world.actors.clear();
    world.environment.base_ground_z = 0.0;
    world.environment.wind_strength = 0.0;
    gpu.try_upload_bundle(&world).unwrap();
    let mut sim = VoxletSimulation::new(world);
    sim.transparent_bg = true;
    let burst = |count, lifetime_sec| HostPacket::SpawnParticleBurst {
        origin: [0., 0., 10.],
        count,
        speed: 0.,
        spread: 0.,
        lifetime_sec,
        gravity: 0.,
        size: 2.,
        color_rgba: [255; 4],
        end_color_rgba: [255; 4],
        emissive: 0.,
        drag: 0.,
        bounce: 0.,
    };
    let emitter_packet = |enabled| HostPacket::SetParticleEmitter {
        enabled,
        origin: [0., 0., 10.],
        rate: 0.,
        speed: 0.,
        spread: 0.,
        lifetime_sec: 1.,
        gravity: 0.,
        size: 2.,
        color_rgba: [255; 4],
        end_color_rgba: [255; 4],
        emissive: 0.,
        drag: 0.,
        bounce: 0.,
    };
    let step = |gpu: &mut VoxletGpuRenderer, sim: &mut VoxletSimulation, dt: f32| {
        let snap = sim.step(dt);
        gpu.render_rgba8_frame(&sim.bundle, &snap, 64, 64).unwrap();
    };

    // 510 live particles allocate 512 slots (4 blocks of 128).
    sim.apply_packet(burst(500, 0.25));
    sim.apply_packet(burst(10, 2.0));
    step(&mut gpu, &mut sim, 0.);
    assert_eq!(gpu.persistent.as_ref().unwrap().capacity(), 512);
    // Advance so both ping-pong indirect buffers hold 510-particle offsets and masks.
    step(&mut gpu, &mut sim, 125.);
    assert_eq!(gpu.persistent.as_ref().unwrap().last_dispatch_groups, 4);
    step(&mut gpu, &mut sim, 125.);
    assert_eq!(gpu.persistent.as_ref().unwrap().last_dispatch_groups, 4);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        let indirect = emitter.probe_indirect(&gpu.device, &gpu.queue);
        assert_eq!(&indirect[..5], &[4, 10, 0, 0, 10]);
        assert_eq!(&indirect[5..9], &[0, 0, 0, 0]);
        assert_eq!(indirect[9 + 15], 0x3FF << 20);
        assert!(indirect[9..9 + 15].iter().all(|&m| m == 0));
    }

    // Next step writes into the ping-pong buffer that previously held 510 live bits.
    step(&mut gpu, &mut sim, 125.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), 512);
        assert_eq!(emitter.last_dispatch_groups, 1);
        let indirect = emitter.probe_indirect(&gpu.device, &gpu.queue);
        assert_eq!(&indirect[..5], &[4, 10, 0, 0, 10]);
        assert_eq!(&indirect[5..9], &[0, 10, 10, 10]);
        assert_eq!(indirect[9], 0x3FF);
        assert!(indirect[10..].iter().all(|&m| m == 0));
        assert_eq!(
            emitter.probe_particle(&gpu.device, &gpu.queue, 0),
            [0., 0., 10., 0.375, 0., 0., 0., 2.]
        );
    }

    // Expire the remaining 10 particles while a quiet emitter keeps the slot alive.
    sim.apply_packet(emitter_packet(true));
    step(&mut gpu, &mut sim, 2000.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert!(emitter.idle());
        assert_eq!(emitter.last_dispatch_groups, 1);
        let indirect = emitter.probe_indirect(&gpu.device, &gpu.queue);
        assert_eq!(&indirect[..5], &[4, 0, 0, 0, 0]);
        assert!(indirect[5..].iter().all(|&word| word == 0));
    }

    // An idle tick shrinks buffers back to INITIAL_CAPACITY without running compute.
    step(&mut gpu, &mut sim, 16.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), INITIAL_CAPACITY);
        assert_eq!(emitter.last_dispatch_groups, 0);
        let indirect = emitter.probe_indirect(&gpu.device, &gpu.queue);
        assert_eq!(&indirect[..5], &[4, 0, 0, 0, 0]);
        assert!(indirect[5..].iter().all(|&word| word == 0));
    }

    // Disabling the emitter reclaims the GPU emitter completely.
    sim.apply_packet(emitter_packet(false));
    step(&mut gpu, &mut sim, 16.);
    assert!(gpu.persistent.is_none());
}

#[test]
fn persistent_particles_cap_at_hard_budget_without_overflow() {
    assert_eq!(
        capacity_for(0, INITIAL_CAPACITY, CAPACITY),
        INITIAL_CAPACITY
    );
    assert_eq!(
        capacity_for(1, INITIAL_CAPACITY, CAPACITY),
        INITIAL_CAPACITY
    );
    assert_eq!(
        capacity_for(INITIAL_CAPACITY, INITIAL_CAPACITY, CAPACITY),
        INITIAL_CAPACITY
    );
    assert_eq!(
        capacity_for(INITIAL_CAPACITY + 1, INITIAL_CAPACITY, CAPACITY),
        512
    );
    assert_eq!(capacity_for(CAPACITY, INITIAL_CAPACITY, CAPACITY), CAPACITY);
    assert_eq!(capacity_for(u32::MAX, INITIAL_CAPACITY, CAPACITY), CAPACITY);

    assert_eq!(dispatch_workgroups(0, 0, INITIAL_CAPACITY), 0);
    assert_eq!(dispatch_workgroups(1, 0, INITIAL_CAPACITY), 1);
    assert_eq!(dispatch_workgroups(128, 0, 512), 1);
    assert_eq!(dispatch_workgroups(129, 0, 512), 2);
    assert_eq!(dispatch_workgroups(500, 10, 512), 4);
    assert_eq!(
        dispatch_workgroups(u32::MAX, u32::MAX, CAPACITY),
        MAX_GROUPS
    );

    // Coalescing bounds active wave metadata while remaining conservative.
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    let mut queue = SpawnQueue::default();
    let total_waves = MAX_ACTIVE_WAVES + 40;
    for i in 0..total_waves {
        sim.spawn_particle_burst(voxlet_sim::ParticleBurst {
            count: 1,
            params: ParticleParams {
                origin: [0., 0., 5.],
                speed: 0.,
                spread: 0.,
                lifetime_sec: 1.0 + i as f32 * 0.01,
                gravity: 0.,
                size: 1.,
                color_rgba: [255; 4],
                end_color_rgba: [255; 4],
                emissive: 0.,
                drag: 0.,
                bounce: 0.,
            },
        });
        let snap = sim.step(1.);
        assert_eq!(queue.prepare(&snap), Some(snap.dt_sec));
        assert!(queue.waves.len() <= MAX_ACTIVE_WAVES);
    }
    assert_eq!(queue.live_bound, total_waves as u32);
    let end = sim.step(10_000.);
    assert_eq!(queue.prepare(&end), Some(end.dt_sec));
    assert!(queue.idle());
    assert_eq!(queue.live_bound, 0);
    assert_eq!(queue.remaining_sec, 0.);
    assert!(queue.waves.is_empty());

    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_card_test_bundle();
    world.actors.clear();
    gpu.try_upload_bundle(&world).unwrap();
    let mut sim = VoxletSimulation::new(world);
    let burst = |count| HostPacket::SpawnParticleBurst {
        origin: [0., 0., 9.],
        count,
        speed: 0.,
        spread: 0.,
        lifetime_sec: 1.,
        gravity: 0.,
        size: 0.1,
        color_rgba: [255; 4],
        end_color_rgba: [255; 4],
        emissive: 0.,
        drag: 0.,
        bounce: 0.,
    };
    let step = |gpu: &mut VoxletGpuRenderer, sim: &mut VoxletSimulation, dt: f32| {
        let snap = sim.step(dt);
        gpu.render_rgba8_frame(&sim.bundle, &snap, 48, 48).unwrap();
    };

    sim.apply_packet(burst(100));
    step(&mut gpu, &mut sim, 0.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), INITIAL_CAPACITY);
        assert_eq!(emitter.last_dispatch_groups, 1);
        assert_eq!(emitter.probe(&gpu.device, &gpu.queue).0, [4, 100, 0, 0]);
    }
    sim.apply_packet(burst(6000));
    step(&mut gpu, &mut sim, 100.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), 8192);
        assert_eq!(emitter.last_dispatch_groups, 47);
        assert_eq!(emitter.probe(&gpu.device, &gpu.queue).0, [4, 6100, 0, 0]);
    }
    sim.apply_packet(burst(12_000));
    step(&mut gpu, &mut sim, 100.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), CAPACITY);
        assert_eq!(emitter.last_dispatch_groups, 94);
        assert_eq!(
            emitter.probe(&gpu.device, &gpu.queue).0,
            [4, CAPACITY, 0, 0]
        );
    }
    step(&mut gpu, &mut sim, 100.);
    {
        let emitter = gpu.persistent.as_ref().unwrap();
        assert_eq!(emitter.capacity(), CAPACITY);
        assert_eq!(emitter.last_dispatch_groups, MAX_GROUPS);
        assert_eq!(
            emitter.probe(&gpu.device, &gpu.queue).0,
            [4, CAPACITY, 0, 0]
        );
    }
    step(&mut gpu, &mut sim, 2000.);
    assert_eq!(
        gpu.persistent
            .as_ref()
            .unwrap()
            .probe(&gpu.device, &gpu.queue)
            .0,
        [4, 0, 0, 0]
    );
    step(&mut gpu, &mut sim, 16.);
    assert!(gpu.persistent.is_none());
}
