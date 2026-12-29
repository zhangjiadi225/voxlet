//! On-demand 3D picking experiment. Neither the production shaders nor the
//! attachments need COPY_SRC. Only the two requested words cross to the CPU.
use super::*;
use std::{sync::mpsc, time::Instant};
use voxlet_sim::ViewSpec;

const SIDE: u32 = 256;
const CENTER: [u32; 2] = [128, 128];
const CORNER: [u32; 2] = [96, 159];

#[derive(Debug, PartialEq)]
struct Pixel {
    group: u16,
    depth: f32,
}

struct Probe {
    pipeline: wgpu::ComputePipeline,
    words: wgpu::Buffer,
    readback: wgpu::Buffer,
}

struct Pending<'a> {
    source: &'a SimFrameSnapshot,
    readback: &'a wgpu::Buffer,
    submission: wgpu::SubmissionIndex,
    ready: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

impl Probe {
    fn new(device: &wgpu::Device) -> Self {
        use wgpu::BufferUsages as U;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test-read-one-pixel"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
                @group(0) @binding(0) var ids: texture_2d<f32>;
                @group(0) @binding(1) var depth: texture_depth_2d;
                @group(0) @binding(2) var<storage, read_write> words: vec2<u32>;

                @compute @workgroup_size(1)
                fn read_pixel() {
                    let xy = vec2<i32>(words);
                    let rg = vec2<u32>(round(textureLoad(ids, xy, 0).rg * 255.0));
                    words = vec2<u32>(rg.x | (rg.y << 8u), bitcast<u32>(textureLoad(depth, xy, 0)));
                }
            "#
                .into(),
            ),
        });
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                usage,
                size: 8,
                mapped_at_creation: false,
            })
        };
        Self {
            pipeline: device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: None,
                module: &shader,
                entry_point: Some("read_pixel"),
                compilation_options: Default::default(),
                cache: None,
            }),
            words: buffer(U::STORAGE | U::COPY_SRC | U::COPY_DST),
            readback: buffer(U::MAP_READ | U::COPY_DST),
        }
    }

    fn submit<'a>(
        &'a mut self,
        renderer: &VoxletGpuRenderer,
        source: &'a SimFrameSnapshot,
        xy: [u32; 2],
    ) -> Pending<'a> {
        let targets = renderer.targets.as_ref().unwrap();
        assert!(xy[0] < targets.width && xy[1] < targets.height);
        let device = &renderer.device;
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.id_mat_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.words.as_entire_binding(),
                },
            ],
        });
        renderer
            .queue
            .write_buffer(&self.words, 0, bytemuck::bytes_of(&xy));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&self.words, 0, &self.readback, 0, 8);
        let submission = renderer.queue.submit([encoder.finish()]).unwrap();
        let (tx, ready) = mpsc::channel();
        self.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
        Pending {
            source,
            readback: &self.readback,
            submission,
            ready,
        }
    }
}

impl Pending<'_> {
    fn receive(self, device: &wgpu::Device, presented: &SimFrameSnapshot) -> Option<Pixel> {
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(self.submission),
                timeout: None,
            })
            .unwrap();
        self.ready.recv().unwrap().unwrap();
        // Logical frames can be shared by several cameras. Reject stale results
        // at delivery, even if the map callback ran before the newer draw.
        let current = self.source.frame_id == presented.frame_id
            && self.source.roster_revision == presented.roster_revision
            && self.source.view_id == presented.view_id
            && self.source.camera_version == presented.camera_version;
        let pixel = current.then(|| {
            let data = self.readback.slice(..).get_mapped_range().unwrap();
            let [group, depth] = bytemuck::pod_read_unaligned::<[u32; 2]>(&data);
            Pixel {
                group: group as u16,
                depth: f32::from_bits(depth),
            }
        });
        self.readback.unmap();
        pixel
    }
}

fn ray(inverse: Mat4, [x, y]: [u32; 2]) -> (Vec3, Vec3) {
    let ndc = |i| (i as f32 + 0.5) * 2. / SIDE as f32 - 1.;
    let near = inverse.transform_point3(Vec3::new(ndc(x), -ndc(y), 0.));
    (near, inverse.z_axis.truncate().normalize())
}

// The finite-disc intersection used by compiler/pipelines/surface/probes.rs,
// on the simulation's actual transformed samples. Both spheres are at rest
// and uniformly scaled, so their tangent discs stay circular.
fn intersections<'a>(
    bundle: &'a VoxletWorldBundle,
    frame: &SimFrameSnapshot,
    inverse: Mat4,
    xy: [u32; 2],
) -> Vec<(&'a str, f32)> {
    let (origin, dir) = ray(inverse, xy);
    let mut hits = Vec::new();
    for draw in &frame.surfel_instances {
        let asset = &bundle.surfels[draw.surfel_index as usize];
        let mut best = f32::INFINITY;
        for i in 0..asset.points.len() {
            let (pos, normal, radius) = draw
                .sample_world(
                    asset,
                    &frame.surfel_skin_matrices,
                    &frame.surfel_morph_weights,
                    i,
                )
                .unwrap();
            let denom = dir.dot(normal);
            if denom.abs() < 1e-6 || (denom > 0. && !asset.double_sided) {
                continue;
            }
            let delta = pos - origin;
            let t = delta.dot(normal) / denom;
            if t >= 0. && t < best && (delta - dir * t).length_squared() <= radius * radius {
                best = t;
            }
        }
        if best.is_finite() {
            hits.push((bundle.actors[draw.actor_index as usize].id.as_str(), best));
        }
    }
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits
}

fn compare(
    renderer: &VoxletGpuRenderer,
    probe: &mut Probe,
    bundle: &VoxletWorldBundle,
    frame: &SimFrameSnapshot,
    xy: [u32; 2],
    expected: &[&str],
) -> Pixel {
    let inverse = renderer
        .view_projection(bundle, frame, SIDE, SIDE)
        .inverse();
    let hits = intersections(bundle, frame, inverse, xy);
    assert!(
        hits.iter().map(|h| h.0).eq(expected.iter().copied()),
        "{hits:?}"
    );
    let px = probe
        .submit(renderer, frame, xy)
        .receive(&renderer.device, frame)
        .unwrap();
    let candidates: Vec<_> = bundle
        .actors
        .iter()
        .filter(|a| a.outline_group == px.group)
        .map(|a| a.id.as_str())
        .collect();
    eprintln!(
        "pixel {xy:?} camera {} frame {}: {px:?} candidates {candidates:?}, disc hits {hits:?}",
        frame.camera_version, frame.frame_id
    );
    if let Some(&(actor, distance)) = hits.first() {
        assert!(candidates.contains(&actor));
        // The depth prepass adds a visibility bias to the frontmost disc.
        assert!((px.depth * inverse.z_axis.truncate().length() - distance).abs() < 2.);
    } else {
        assert_eq!(px.depth, 1.);
    }
    px
}

#[test]
fn occlusion_camera_and_shared_groups() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut probe = Probe::new(&renderer.device);
    let output = renderer
        .device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: SIDE,
                height: SIDE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: renderer.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default());
    let draw = |r: &mut VoxletGpuRenderer, b: &VoxletWorldBundle, f: &SimFrameSnapshot| {
        let stats = r.render_to_view(b, f, &output, SIDE, SIDE);
        assert_eq!(stats.active_surfels, 2048);
    };
    let mut bundle = make_surfel_bundle(skinned_sphere(1024));
    bundle.camera_presets[0].yaw_rad = 0.;
    bundle.camera_presets[0].pitch_rad = 0.;
    bundle.actors[0].initial_position = [3.5, -12., 3.5];
    let mut other = bundle.actors[0].clone();
    other.id = "other".into();
    other.outline_group = 513;
    other.initial_position = [0., 12., 0.];
    bundle.actors.push(other);
    let mut sim = VoxletSimulation::new(bundle.clone());
    let front = sim.step_observed(0.);
    let frame = &front.frame;
    assert_eq!(frame.parallax_strength, 0.);
    renderer.try_upload_bundle(&bundle).unwrap();
    draw(&mut renderer, &bundle, frame);
    let center = compare(
        &renderer,
        &mut probe,
        &bundle,
        frame,
        CENTER,
        &["hero", "other"],
    );
    assert_eq!(center.group, 100);
    compare(&renderer, &mut probe, &bundle, frame, [0, 0], &[]);

    // In this axis-aligned front view both declared boxes cover the pixel.
    // The nearer box is empty at its corner, leaving the rear sphere visible.
    let inverse = renderer
        .view_projection(&bundle, frame, SIDE, SIDE)
        .inverse();
    let (origin, _) = ray(inverse, CORNER);
    let asset = &bundle.surfels[0];
    let front_faces = bundle
        .actors
        .iter()
        .map(|actor| {
            let offset = Vec3::from(actor.initial_position);
            let min = offset + Vec3::from(asset.bounds_min);
            let max = offset + Vec3::from(asset.bounds_max);
            assert!((min.x..max.x).contains(&origin.x) && (min.z..max.z).contains(&origin.z));
            min.y
        })
        .collect::<Vec<_>>();
    assert!(front_faces[0] < front_faces[1]);
    let corner = compare(&renderer, &mut probe, &bundle, frame, CORNER, &["other"]);
    assert_eq!(corner.group, 513);

    // Warm per-click cost on the same already-rendered frame. No CPU point
    // cache, no full-frame readback, no shader compilation or redraw in timings.
    let mut cpu = Vec::new();
    let mut gpu = Vec::new();
    for _ in 0..50 {
        let start = Instant::now();
        let hits = intersections(&bundle, frame, inverse, CENTER);
        cpu.push(start.elapsed());
        assert_eq!(hits[0].0, "hero");
        let start = Instant::now();
        let pixel = probe
            .submit(&renderer, frame, CENTER)
            .receive(&renderer.device, frame);
        gpu.push(start.elapsed());
        assert_eq!(pixel.as_ref(), Some(&center));
    }
    cpu.sort_unstable();
    gpu.sort_unstable();
    let info = renderer.adapter_info.as_ref().unwrap();
    eprintln!(
        "{} {:?} 50 warm center probes p50/p95: CPU {:?}/{:?}, GPU 8-byte roundtrip {:?}/{:?}",
        info.name, info.backend, cpu[24], cpu[47], gpu[24], gpu[47]
    );

    let mut view = ViewSpec {
        view_id: frame.view_id.clone(),
        camera: frame.camera,
        camera_version: frame.camera_version + 1,
        parallax_strength: 0.,
        lod_bias: 0.,
    };
    view.camera.yaw_rad = std::f32::consts::PI;
    let rear = sim.evaluate_view(&front, &view);
    let pending = probe.submit(&renderer, frame, CENTER);
    draw(&mut renderer, &bundle, &rear.frame);
    assert_eq!(rear.frame.frame_id, frame.frame_id);
    assert!(pending.receive(&renderer.device, &rear.frame).is_none());
    let back = compare(
        &renderer,
        &mut probe,
        &bundle,
        &rear.frame,
        CENTER,
        &["other", "hero"],
    );
    assert_eq!(back.group, 513);
    let pending = probe.submit(&renderer, &rear.frame, CENTER);
    let next = sim.step_observed(16.);
    let newer = sim.evaluate_view(&next, &view);
    draw(&mut renderer, &bundle, &newer.frame);
    assert!(pending.receive(&renderer.device, &newer.frame).is_none());

    // Same camera and geometry, different front actor. A shared outline group
    // makes even the pair (depth, group) identical in the two scenes.
    bundle.actors[1].outline_group = bundle.actors[0].outline_group;
    let mut shared = |b: &VoxletWorldBundle, expected: &[&str]| {
        renderer.try_upload_bundle(b).unwrap();
        let f = VoxletSimulation::new(b.clone()).evaluate_snapshot();
        draw(&mut renderer, b, &f);
        compare(&renderer, &mut probe, b, &f, CENTER, expected)
    };
    let first = shared(&bundle, &["hero", "other"]);
    let [a, b] = &mut bundle.actors[..] else {
        unreachable!()
    };
    std::mem::swap(&mut a.initial_position, &mut b.initial_position);
    let swapped = shared(&bundle, &["other", "hero"]);
    assert_eq!(first, swapped);
}
