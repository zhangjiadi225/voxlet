use super::*;
use crate::{
    tests::{make_card_test_bundle, make_surfel_bundle, new_headless_or_skip, skinned_sphere},
    VoxletGpuRenderer,
};
use voxlet_sim::{packet::HostPacket, ActorParticleFrame, VoxletSimulation};

#[test]
fn actor_particles_do_not_replace_a_second_instance_of_the_same_card() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_card_test_bundle();
    let mut other = world.actors[0].clone();
    world.actors[0].initial_position[0] = -15.;
    other.initial_position[0] = 15.;
    other.id = "other".into();
    world.actors.push(other);
    gpu.try_upload_bundle(&world).unwrap();
    let mut sim = VoxletSimulation::new(world);
    sim.transparent_bg = true;
    sim.camera = (&sim.bundle.camera_presets[0]).into();
    let mut render = |sim: &mut VoxletSimulation| {
        let snapshot = sim.evaluate_snapshot();
        gpu.render_rgba8_frame(&sim.bundle, &snapshot, 192, 96)
            .unwrap()
            .0
    };
    let original = render(&mut sim);
    let hold = |motion, progress| HostPacket::SetActorParticles {
        actor_id: "pet_0".into(),
        motion,
        progress,
    };
    sim.try_apply_packet(hold(ParticleMotion::Eclipse, 0.42))
        .unwrap();
    let ring = render(&mut sim);
    assert_ne!(original, ring);
    fn right(frame: &[u8]) -> impl Iterator<Item = &[u8]> {
        frame
            .as_chunks::<{ 192 * 4 }>()
            .0
            .iter()
            .map(|row| &row[100 * 4..])
    }
    assert!(right(&original).any(|row| row.as_chunks::<4>().0.iter().any(|px| px[3] != 0)));
    assert!(right(&ring).eq(right(&original)));
    sim.try_apply_packet(hold(ParticleMotion::Transit, 0.29))
        .unwrap();
    assert_ne!(render(&mut sim), ring);
    sim.try_apply_packet(hold(ParticleMotion::Eclipse, 0.42))
        .unwrap();
    assert_eq!(render(&mut sim), ring);
    sim.try_apply_packet(hold(ParticleMotion::Eclipse, 0.))
        .unwrap();
    assert_eq!(render(&mut sim), original);
}

type Record = [[f32; 4]; 4];

fn read<T: bytemuck::Pod>(gpu: &VoxletGpuRenderer, records: &wgpu::Buffer) -> Vec<T> {
    let size = records.size();
    let dst = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("actor-particles-test-readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(records, 0, &dst, 0, size);
    gpu.queue.submit([encoder.finish()]);
    let slice = dst.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range().unwrap();
    bytemuck::cast_slice(&mapped).to_vec()
}

// Expand sorted references only in tests, so assertions can inspect the same
// source coordinates, color and bounding sphere that the vertex shader sees.
fn read_records(gpu: &VoxletGpuRenderer) -> Vec<Record> {
    let renderer = gpu.actor_particles.as_ref().unwrap();
    let scratch = renderer.scratch.as_ref().unwrap();
    let points = read::<[u32; 8]>(gpu, &scratch.points);
    let centers = read::<[f32; 4]>(gpu, &scratch.centers);
    let references = read::<[u32; 4]>(gpu, &scratch.records);
    references[..renderer.count]
        .iter()
        .map(|&[index, cue, tile, div]| {
            let bounds = centers[cue as usize];
            if index == u32::MAX {
                return [[0.; 4], [0.; 4], bounds, [cue as f32, 0., 0., 1.]];
            }
            let [x, y, z, d, color, source, _, _] = points[index as usize];
            let [x, y, z, d] = [x, y, z, d].map(f32::from_bits);
            let offset = |cell: u32| (cell as f32 + 0.5 - 0.5 * div as f32) * d;
            [
                [x + offset(tile % 4), y + offset(tile / 4), z, d],
                color.to_le_bytes().map(|c| c as f32 / 255.),
                bounds,
                [cue as f32, 0., (source * 16 + tile) as f32, 0.],
            ]
        })
        .collect()
}

fn world(record: &Record, frame: &SimFrameSnapshot) -> Vec3 {
    let (r, u, f) = morph::camera_basis_from_state(frame.camera);
    let [x, y, z, _] = record[0];
    let [cx, cy, cz, radius] = record[2];
    Vec3::new(cx, cy, cz) + (r * x + u * y + f * z) * radius
}

#[test]
fn particle_sources_follow_bent_layer_opacity_without_emitting_mask_only_art() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    use glam::Mat4;
    use voxlet_format::{LayerSampling, ParticleMotion};
    use voxlet_sim::{layers::EvaluatedLayer, VoxletSimulation};

    let mut bundle = make_card_test_bundle();
    let mut mask = bundle.cards[0].clone();
    mask.id = "mask".into();
    for (i, pixel) in mask.rgba_frames[0]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        pixel.copy_from_slice(&[0, 0, 255, if i % 16 < 8 { 128 } else { 0 }]);
    }
    bundle.cards.push(mask);
    for pixel in bundle.cards[0].rgba_frames[0]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
    {
        pixel.copy_from_slice(&[255, 0, 0, 128]);
    }
    let mut frame = VoxletSimulation::new(bundle.clone()).step(0.);
    frame.camera.target = Vec3::ZERO;
    frame.camera.pitch_rad = 0.;
    frame.camera.yaw_rad = 0.;
    frame.camera.ortho_height_voxels = 16.;
    let paint = EvaluatedLayer {
        actor_index: 0,
        bone_index: 0,
        card_index: 0,
        pixels_per_voxel: 1.,
        frame: 0,
        sampling: LayerSampling::Nearest,
        mask_bone: Some(1),
        mask_only: false,
        bend: Some([2., 0.]),
        tile_to_world: Mat4::from_cols(
            Vec3::X.extend(0.),
            (-Vec3::Z).extend(0.),
            Vec3::Y.extend(0.),
            Vec3::new(-8., 0., 8.).extend(1.),
        ),
    };
    frame.layer_instances = vec![
        paint,
        EvaluatedLayer {
            bone_index: 1,
            card_index: 1,
            mask_bone: None,
            mask_only: true,
            bend: None,
            ..paint
        },
    ];
    let cue = ActorParticleFrame {
        actor_index: 0,
        motion: ParticleMotion::Ripple,
        progress: 0.5,
        cards: 0..0,
        bricks: 0..0,
        surfels: 0..0,
        layers: 0..2,
    };
    gpu.try_upload_bundle(&bundle).unwrap();
    frame.card_instances.clear();
    frame.actor_particles = vec![cue];
    let (_, stats) = gpu.render_rgba8_frame(&bundle, &frame, 64, 64).unwrap();
    assert_eq!(stats.card_instances, 0);
    let records = read_records(&gpu);
    assert!(records
        .iter()
        .all(|s| s[1].map(|v| (v * 255.).round() as u8) == [255, 0, 0, 64]));
    let cell = |s: &&Record| s[3][2] as u32 / 16;
    let moved: Vec<_> = records.iter().filter(|s| cell(s) == 7 * 16 + 5).collect();
    assert_eq!(moved.len(), 16);
    let center = moved.iter().map(|s| world(s, &frame)).sum::<Vec3>() / 16.;
    assert!(center.abs_diff_eq(Vec3::new(-1.125, 0., 0.5), 1e-5));
    // A point originally in the window moved beyond its right edge.
    assert!(!records.iter().any(|s| cell(&s) == 7 * 16 + 7));
}

#[test]
fn actor_particles_keep_order_pose_and_live_edits_across_clock_changes() {
    use voxlet_format::{SurfelMorphDelta, SurfelMorphTable, SurfelMorphTarget};
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    // Multiple merge levels, a partial last workgroup, and equal-depth ties.
    let mut asset = skinned_sphere(4103);
    asset.points[511] = asset.points[0];
    let skin = asset.skin.as_mut().unwrap();
    skin.influences[511] = skin.influences[0];
    asset.morph_table = Some(SurfelMorphTable {
        targets: vec![SurfelMorphTarget {
            name: "tip".into(),
            max_displacement: 3.,
            deltas: vec![SurfelMorphDelta {
                point_index: 287,
                pos_delta: [1., 0., 2.],
                normal_delta: [0., 0.1, 0.],
                radius_delta: 0.5,
            }],
        }],
        max_influences_per_point: 1,
    });
    let mut sim = VoxletSimulation::new(make_surfel_bundle(asset));
    gpu.try_upload_editable(&sim.bundle).unwrap();
    sim.try_apply_packet(HostPacket::SetActorParticles {
        actor_id: "hero".into(),
        motion: ParticleMotion::Ripple,
        progress: 0.4,
    })
    .unwrap();
    let mut frame = sim.evaluate_snapshot();
    frame.surfel_morph_weights = vec![0.6];
    frame.surfel_instances[0].morph_weight_count = 1;
    frame.surfel_skin_matrices[1][0][3] += 1.;
    let draw = |gpu: &mut VoxletGpuRenderer, sim: &VoxletSimulation, frame: &SimFrameSnapshot| {
        let (data, stats) = gpu.render_rgba8_frame(&sim.bundle, frame, 96, 96).unwrap();
        assert_eq!(stats.surfel_instances, 0);
        data
    };
    let original = draw(&mut gpu, &sim, &frame);
    let records = read_records(&gpu);
    let cpu = morph::sample_surfaces(
        &sim.bundle,
        &frame.surfel_instances,
        &frame.surfel_skin_matrices,
        &frame.surfel_morph_weights,
        65536,
        0.,
    );
    assert_eq!(records.len(), cpu.len());
    let mut seen = vec![false; cpu.len()];
    for record in &records {
        let id = record[3][2] as usize / 16;
        assert!(!std::mem::replace(&mut seen[id], true));
        assert!(world(record, &frame).abs_diff_eq(Vec3::from_array(cpu[id].pos), 1e-4));
        assert!((record[0][3] * record[2][3] - cpu[id].size).abs() < 1e-4);
    }
    assert!(records.windows(2).all(|w| w[0][0][2] >= w[1][0][2]));
    let lane = |id: u32| {
        records
            .iter()
            .position(|s| s[3][2] as u32 == id * 16)
            .unwrap()
    };
    assert!(lane(0) < lane(511));
    frame.actor_particles[0].progress = 0.7;
    assert_ne!(draw(&mut gpu, &sim, &frame), original);
    frame.actor_particles[0].progress = 0.4;
    assert_eq!(draw(&mut gpu, &sim, &frame), original);
    assert_eq!(gpu.actor_particles.as_ref().unwrap().rebuilds, 1);
    frame.surfel_morph_weights[0] = 0.;
    draw(&mut gpu, &sim, &frame);
    assert_ne!(read_records(&gpu), records);
    frame.surfel_morph_weights[0] = 0.6;
    frame.surfel_skin_matrices[1][0][3] -= 1.;
    assert_ne!(draw(&mut gpu, &sim, &frame), original);
    frame.surfel_skin_matrices[1][0][3] += 1.;
    assert_eq!(draw(&mut gpu, &sim, &frame), original);
    let asset = &mut sim.bundle.surfels[0];
    let prior = asset.points[511];
    asset.points[511][2] = u32::from_le_bytes([37, 178, 90, 0]);
    gpu.try_patch_surface_materials(0, asset, &[(511, prior)])
        .unwrap();
    draw(&mut gpu, &sim, &frame);
    let edited = read_records(&gpu);
    assert_eq!(
        edited[lane(511)][1].map(|v| (v * 255.).round() as u8),
        [37, 178, 90, 255]
    );
    assert_eq!(edited[lane(0)], records[lane(0)]);
}

#[test]
fn fractional_lod_reads_the_same_source_ids_as_cpu_at_rounding_boundaries() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    // Encode each source index as RGB. An odd number of skipped points
    // creates a half-way case, while large indices exercise 32-bit wrap.
    let count = 165_537;
    let mut asset = skinned_sphere(count);
    for (index, point) in asset.points.iter_mut().enumerate() {
        point[2] = index as u32;
    }
    asset.lod_levels.insert(
        0,
        voxlet_format::SurfelLodLevel {
            count: 1,
            radius_multiplier: 2.,
        },
    );
    let cap = instance_budget(&gpu.device) as u32;
    let plan = crate::surfel_rt::Sampling::new(&asset.lod_levels, count as u32, cap);
    let mut sim = VoxletSimulation::new(make_surfel_bundle(asset));
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    sim.try_apply_packet(HostPacket::SetActorParticles {
        actor_id: "hero".into(),
        motion: ParticleMotion::Wind,
        progress: 0.38,
    })
    .unwrap();
    let frame = sim.evaluate_snapshot();
    gpu.render_rgba8_frame(&sim.bundle, &frame, 64, 64).unwrap();
    let records = read_records(&gpu);
    assert_eq!(records.len(), plan.count as usize);
    for point in records {
        let lane = point[3][2] as u32 / 16;
        let rgb = point[1].map(|v| (v * 255.).round() as u8);
        let id = u32::from_le_bytes(rgb) & 0x00ff_ffff;
        assert_eq!(id, plan.point(lane), "lane {lane}");
    }
}
