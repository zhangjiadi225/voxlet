use std::sync::{mpsc, Arc};

use serde_json::json;
use voxlet_gpu::particle_rig::RigRenderer;
use voxlet_gpu::{GpuError, VoxletGpuRenderer};
use voxlet_sim::particle_rig::{Actor, Element, ParticleKey, Rig, Values};

const WIDTH: u32 = 11;
const HEIGHT: u32 = 9;
const STEP: u32 = 3;
const LOCAL: [u32; 4] = [2, 1, 7, 7];
const OVERLAY_RECT: [u32; 4] = [3, 2, 5, 4];
const ASSET_ID: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn headless_gpu_or_skip() -> Option<(wgpu::Device, wgpu::Queue)> {
    match VoxletGpuRenderer::new_headless(1) {
        Ok(renderer) => Some((renderer.device, renderer.queue)),
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping headless GPU test: no compatible wgpu adapter available");
            None
        }
        Err(err) => {
            panic!("headless wgpu device creation should succeed: {err:?}")
        }
    }
}

fn grid_dims(width: u32, height: u32, step: u32) -> [u32; 2] {
    [
        (width - 1).div_ceil(step) + 1,
        (height - 1).div_ceil(step) + 1,
    ]
}

fn push_i16_le(buf: &mut Vec<u8>, value: i16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn build_fixture_vxrig() -> Vec<u8> {
    let pixel_count = (WIDTH * HEIGHT) as usize;
    let mut payload = Vec::new();

    // Base RGBA8 image with opaque, semi-transparent, and transparent pixels.
    let mut rgba = vec![0u8; pixel_count * 4];
    let mut owners = vec![0u16; pixel_count];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let idx = (y * WIDTH + x) as usize;
            let in_local = x >= LOCAL[0]
                && x < LOCAL[0] + LOCAL[2]
                && y >= LOCAL[1]
                && y < LOCAL[1] + LOCAL[3];

            let (px, owner) = if x == 4 && y == 3 {
                // Transparent pixel inside overlay rect with non-zero hidden RGB.
                ([200, 100, 50, 0], 0)
            } else if x == 0 && y == 4 {
                // Edge opaque pixel to exercise out-of-bounds outer sampling.
                ([240, 40, 20, 255], 1)
            } else if x == 0 || x == WIDTH - 1 || y == 0 || y == HEIGHT - 1 {
                ([0, 0, 0, 0], 0)
            } else if (x == 5 && y == 4) || (x == 6 && y == 5) {
                // Semi-transparent pixels inside the local region.
                ([40 + (x as u8) * 20, 120 + (y as u8) * 15, 210, 128], 2)
            } else if x == 2 && y == 7 {
                // Semi-transparent pixel outside overlay rect.
                ([220, 160, 40, 192], 2)
            } else {
                let r = 30 + (x as u8) * 18;
                let g = 45 + (y as u8) * 22;
                let b = 220 - ((x + y) as u8) * 8;
                ([r, g, b, 255], if in_local { 2 } else { 1 })
            };

            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&px);
            owners[idx] = owner;
        }
    }
    payload.extend_from_slice(&rgba);
    for owner in owners {
        payload.extend_from_slice(&owner.to_le_bytes());
    }

    // Outer displacement field: knots [-1.0, 0.0, 1.0].
    let [outer_nx, outer_ny] = grid_dims(WIDTH, HEIGHT, STEP);
    let outer_offset = payload.len();
    for sample in 0..3 {
        for gy in 0..outer_ny {
            for gx in 0..outer_nx {
                let (dx, dy): (i16, i16) = match sample {
                    0 => (-192 - (gx as i16) * 16, 128 + (gy as i16) * 12),
                    1 => (0, 0),
                    _ => (256 + (gx as i16) * 24, -160 - (gy as i16) * 16),
                };
                push_i16_le(&mut payload, dx);
                push_i16_le(&mut payload, dy);
            }
        }
    }

    // Inner (local) displacement field: knots [-1.0, 0.0, 1.0].
    let [inner_nx, inner_ny] = grid_dims(LOCAL[2], LOCAL[3], STEP);
    let inner_offset = payload.len();
    for sample in 0..3 {
        for gy in 0..inner_ny {
            for gx in 0..inner_nx {
                let (dx, dy): (i16, i16) = match sample {
                    0 => (160, -128 - (gx as i16) * 16),
                    1 => (0, 0),
                    _ => (-224 - (gy as i16) * 20, 192),
                };
                push_i16_le(&mut payload, dx);
                push_i16_le(&mut payload, dy);
            }
        }
    }

    // Overlay tile index table: [sample_count=2, ceil(h/8)=1, ceil(w/8)=1].
    let overlay_table_offset = payload.len();
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&1u32.to_le_bytes());

    // Overlay tiles: tile 0 is all zeros; tile 1 has premultiplied semi-transparent and opaque ink.
    let overlay_tiles_offset = payload.len();
    payload.extend_from_slice(&[0u8; 8 * 8 * 4]);
    let mut tile1 = [0u8; 8 * 8 * 4];
    for ty in 0..OVERLAY_RECT[3] {
        for tx in 0..OVERLAY_RECT[2] {
            let idx = ((ty * 8 + tx) * 4) as usize;
            let px = if tx == 0 && ty == 0 {
                // Opaque premultiplied ink.
                [210, 30, 50, 255]
            } else if (tx + ty) % 2 == 0 {
                // Half-transparent premultiplied ink (RGB <= alpha).
                [100, 24, 12, 128]
            } else {
                // Quarter-transparent premultiplied ink.
                [16, 48, 60, 64]
            };
            tile1[idx..idx + 4].copy_from_slice(&px);
        }
    }
    payload.extend_from_slice(&tile1);

    let spec = json!({
        "asset": ASSET_ID,
        "size": [WIDTH, HEIGHT],
        "local": LOCAL,
        "step": STEP,
        "parts": ["", "body", "detail"],
        "channels": {
            "c_outer": [-1.0, 1.0],
            "c_inner": [-1.0, 1.0],
            "c_ink": [0.0, 1.0]
        },
        "fields": [
            {
                "local": false,
                "rect": [0, 0, outer_nx, outer_ny],
                "axes": [{ "channel": "c_outer", "knots": [-1.0, 0.0, 1.0] }],
                "offset": outer_offset
            },
            {
                "local": true,
                "rect": [0, 0, inner_nx, inner_ny],
                "axes": [{ "channel": "c_inner", "knots": [-1.0, 0.0, 1.0] }],
                "offset": inner_offset
            }
        ],
        "overlays": [
            {
                "label": "ink_a",
                "rect": OVERLAY_RECT,
                "axes": [{ "channel": "c_ink", "knots": [0.0, 1.0] }],
                "offset": overlay_table_offset,
                "tiles": overlay_tiles_offset,
                "tile_count": 2
            }
        ],
        "presets": {},
        "visemes": {},
        "springs": []
    });

    let spec_bytes = serde_json::to_vec(&spec).expect("fixture spec should serialize");
    let mut bytes = Vec::with_capacity(8 + 4 + spec_bytes.len() + payload.len());
    bytes.extend_from_slice(b"VXLRIG01");
    bytes.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&spec_bytes);
    bytes.extend_from_slice(&payload);
    bytes
}

fn render_and_readback(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut RigRenderer,
    actor: &Actor,
) -> Vec<u8> {
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("particle-rig-test-encoder"),
    });
    renderer
        .draw(queue, &mut encoder, actor)
        .expect("RigRenderer::draw should succeed");

    let tex = renderer.texture();
    let width = tex.width();
    let height = tex.height();
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;

    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("particle-rig-test-readback"),
        size: u64::from(padded_bytes_per_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback_buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );

    let submission = queue
        .submit([encoder.finish()])
        .expect("GPU submission should return a waitable index");
    let slice = readback_buf.slice(..);
    let (tx, ready) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })
        .expect("GPU device poll should succeed");
    ready
        .recv()
        .expect("map_async callback should fire")
        .expect("readback buffer mapping should succeed");

    let mapped = slice
        .get_mapped_range()
        .expect("mapped range should be readable");
    let mut rgba = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
    for row in 0..height {
        let start = (row * padded_bytes_per_row) as usize;
        let end = start + unpadded_bytes_per_row as usize;
        rgba.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    readback_buf.unmap();
    rgba
}

fn assert_gpu_matches_cpu(gpu_rgba: &[u8], actor: &Actor, max_channel_diff: u8, label: &str) {
    let [w, h] = actor.rig().size();
    assert_eq!(gpu_rgba.len(), (w * h * 4) as usize, "{label}: byte length");
    for y in 0..h {
        for x in 0..w {
            let cpu = actor
                .sample([x, y])
                .expect("actor.sample should succeed for in-bounds pixel");
            let idx = ((y * w + x) * 4) as usize;
            let gpu = [
                gpu_rgba[idx],
                gpu_rgba[idx + 1],
                gpu_rgba[idx + 2],
                gpu_rgba[idx + 3],
            ];
            for ch in 0..4 {
                let diff = gpu[ch].abs_diff(cpu[ch]);
                assert!(
                    diff <= max_channel_diff,
                    "{label} mismatch at ({x}, {y}) ch {ch}: gpu={gpu:?} cpu={cpu:?}"
                );
            }
        }
    }
}

fn controls(entries: &[(&str, f32)]) -> Values {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_string(), *v))
        .collect()
}

#[test]
fn gpu_matches_cpu_sample_across_neutral_outer_inner_and_ink() {
    let Some((device, queue)) = headless_gpu_or_skip() else {
        return;
    };

    let rig = Arc::new(Rig::decode(&build_fixture_vxrig()).expect("fixture rig should decode"));
    let mut actor = Actor::new(Arc::clone(&rig));
    let mut renderer = RigRenderer::new(&device, &actor).expect("RigRenderer::new should succeed");

    assert_eq!(renderer.texture().format(), wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(renderer.texture().width(), WIDTH);
    assert_eq!(renderer.texture().height(), HEIGHT);

    // Neutral pose (includes semi-transparent and transparent pixels).
    let neutral = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&neutral, &actor, 0, "neutral");
    assert_eq!(
        actor.sample([5, 4]).unwrap()[3],
        128,
        "semi-transparent fixture pixel should preserve alpha"
    );

    // Outer displacement only (positive and negative).
    actor
        .pose(&controls(&[("c_outer", 0.75)]))
        .expect("outer pose should succeed");
    let outer_pos = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&outer_pos, &actor, 1, "outer +0.75");
    assert_ne!(
        outer_pos, neutral,
        "outer displacement should change output"
    );

    actor
        .pose(&controls(&[("c_outer", -0.6)]))
        .expect("negative outer pose should succeed");
    let outer_neg = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&outer_neg, &actor, 1, "outer -0.6");

    // Inner (local) displacement only.
    actor
        .pose(&controls(&[("c_inner", 0.65)]))
        .expect("inner pose should succeed");
    let inner_pos = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&inner_pos, &actor, 1, "inner +0.65");
    assert_ne!(
        inner_pos, neutral,
        "inner displacement should change output"
    );

    // Ink overlay only: verify overlay applies on opaque/semi-transparent pixels and skips alpha=0.
    actor
        .pose(&controls(&[("c_ink", 1.0)]))
        .expect("ink pose should succeed");
    let ink_only = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&ink_only, &actor, 1, "ink 1.0");
    assert_ne!(ink_only, neutral, "ink overlay should change output");
    let transparent_idx = ((3 * WIDTH + 4) * 4) as usize;
    assert_eq!(
        ink_only[transparent_idx + 3],
        0,
        "ink overlay must not paint over transparent source pixels"
    );

    // Combined outer + inner + fractional ink.
    actor
        .pose(&controls(&[
            ("c_outer", 0.5),
            ("c_inner", -0.4),
            ("c_ink", 0.8),
        ]))
        .expect("combined pose should succeed");
    let combined = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&combined, &actor, 1, "combined outer+inner+ink");
}

#[test]
fn gpu_tracks_paint_and_revision_updates() {
    let Some((device, queue)) = headless_gpu_or_skip() else {
        return;
    };

    let rig = Arc::new(Rig::decode(&build_fixture_vxrig()).expect("fixture rig should decode"));
    let mut actor = Actor::new(Arc::clone(&rig));
    let mut renderer = RigRenderer::new(&device, &actor).expect("RigRenderer::new should succeed");

    let rev0 = actor.revision();
    let before = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&before, &actor, 0, "before paint");

    let key_a = ParticleKey {
        asset: rig.asset().to_string(),
        element: Element::Pixel { x: 3, y: 2 },
    };
    actor
        .paint(&key_a, [12, 240, 24])
        .expect("paint on opaque pixel should succeed");
    let rev1 = actor.revision();
    assert!(rev1 > rev0, "paint should increment actor revision");

    let after_a = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&after_a, &actor, 0, "after first paint");
    assert_ne!(after_a, before, "painted pixel should update GPU output");

    // Paint a semi-transparent pixel while posed and verify GPU uploads the new revision.
    actor
        .pose(&controls(&[
            ("c_outer", 0.35),
            ("c_inner", 0.45),
            ("c_ink", 0.5),
        ]))
        .expect("pose before second paint should succeed");
    let key_b = ParticleKey {
        asset: rig.asset().to_string(),
        element: Element::Pixel { x: 5, y: 4 },
    };
    actor
        .paint(&key_b, [250, 20, 220])
        .expect("paint on semi-transparent pixel should succeed");
    assert!(
        actor.revision() > rev1,
        "second paint should increment actor revision again"
    );

    let after_b = render_and_readback(&device, &queue, &mut renderer, &actor);
    assert_gpu_matches_cpu(&after_b, &actor, 1, "after second paint with pose");
}

#[test]
fn shared_rig_dual_instances_are_isolated_and_renderer_bound() {
    let Some((device, queue)) = headless_gpu_or_skip() else {
        return;
    };

    let rig = Arc::new(Rig::decode(&build_fixture_vxrig()).expect("fixture rig should decode"));
    let mut actor_a = Actor::new(Arc::clone(&rig));
    let actor_b = Actor::new(Arc::clone(&rig));

    let mut renderer_a =
        RigRenderer::new(&device, &actor_a).expect("RigRenderer::new for actor_a should succeed");
    let mut renderer_b =
        RigRenderer::new(&device, &actor_b).expect("RigRenderer::new for actor_b should succeed");

    // A renderer must reject drawing a different actor instance even when sharing the same Rig.
    let mut mismatch_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("particle-rig-mismatch-encoder"),
    });
    assert!(
        renderer_a
            .draw(&queue, &mut mismatch_encoder, &actor_b)
            .is_err(),
        "RigRenderer bound to actor_a must reject actor_b"
    );

    let rev_b_before = actor_b.revision();
    let baseline_b = render_and_readback(&device, &queue, &mut renderer_b, &actor_b);

    // Mutate only actor_a via pose and paint.
    actor_a
        .pose(&controls(&[
            ("c_outer", 0.6),
            ("c_inner", -0.5),
            ("c_ink", 0.9),
        ]))
        .expect("actor_a pose should succeed");
    actor_a
        .paint(
            &ParticleKey {
                asset: rig.asset().to_string(),
                element: Element::Pixel { x: 6, y: 4 },
            },
            [255, 250, 10],
        )
        .expect("actor_a paint should succeed");

    let frame_a = render_and_readback(&device, &queue, &mut renderer_a, &actor_a);
    let frame_b = render_and_readback(&device, &queue, &mut renderer_b, &actor_b);

    assert_gpu_matches_cpu(&frame_a, &actor_a, 1, "actor_a mutated");
    assert_gpu_matches_cpu(&frame_b, &actor_b, 0, "actor_b isolated");
    assert_eq!(
        actor_b.revision(),
        rev_b_before,
        "mutating actor_a must not change actor_b revision"
    );
    assert_eq!(
        frame_b, baseline_b,
        "mutating actor_a must not affect actor_b GPU output"
    );
    assert_ne!(
        frame_a, frame_b,
        "isolated actors with different state should produce different frames"
    );
}
