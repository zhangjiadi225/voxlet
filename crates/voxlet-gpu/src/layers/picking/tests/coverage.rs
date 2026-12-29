use super::*;

mod timings;

fn masked_scene() -> (VoxletWorldBundle, SimFrameSnapshot) {
    let (mut bundle, mut frame) = scene();
    let rig = &mut bundle.rigs[0];
    let mut mask_bone = rig.bones[0].clone();
    mask_bone.id = "window".into();
    rig.bones.push(mask_bone);
    let live = rig
        .extensions
        .as_mut()
        .unwrap()
        .live_layers
        .as_mut()
        .unwrap();
    let mut mask = live.layers[0].clone();
    mask.bone_index = 1;
    mask.mask_only = true;
    live.layers[0].mask_bone = Some(1);
    live.layers.push(mask);
    let mut source = frame.layer_instances[1];
    source.bone_index = 1;
    source.mask_only = true;
    let mut subject = frame.layer_instances[0];
    subject.actor_index = 1;
    subject.mask_bone = Some(1);
    frame.layer_instances = vec![subject, source];
    frame.transparent_bg = true;
    (bundle, frame)
}

fn at(x: u32, y: u32, side: u32) -> [f32; 2] {
    let step = 2. / side as f32;
    [(x as f32 + 0.5) * step - 1., 1. - (y as f32 + 0.5) * step]
}

// Test-only readback of the SAME submitted texture as the picker, including
// the playback premultiplication. No second pose or diagnostic pass.
fn check_pixels(
    gpu: &mut VoxletGpuRenderer,
    bundle: &VoxletWorldBundle,
    frame: &SimFrameSnapshot,
    side: u32,
    verify: impl Fn(u32, u32, &[u8], Option<LiveLayerHit<'_>>),
) -> Vec<u8> {
    let (image, _) = gpu
        .read_frame(bundle, frame, side, side, DrawPass::Playback)
        .unwrap();
    let margin = side / 3;
    let inside = margin..side - margin;
    let all = gpu
        .live_layer_hit_regions(bundle, frame.frame_id, [side; 2], None)
        .unwrap();
    let clipped = gpu
        .live_layer_hit_regions(
            bundle,
            frame.frame_id,
            [side; 2],
            Some([inside.start, inside.start, inside.end, inside.end]),
        )
        .unwrap();
    for (i, rgba) in image.as_chunks::<4>().0.iter().enumerate() {
        let x = i as u32 % side;
        let y = i as u32 / side;
        let hit = gpu
            .pick_live_layer_at(bundle, frame.frame_id, [side; 2], at(x, y, side))
            .unwrap();
        assert_eq!(
            hit.is_some(),
            rgba[3] != 0,
            "coverage at {x},{y} of {side} {rgba:?}"
        );
        let px = (x as f32 + 0.5) / side as f32;
        let py = (y as f32 + 0.5) / side as f32;
        let contains = |[l, t, r, b]: &[f32; 4]| px >= *l && px < *r && py >= *t && py < *b;
        assert_eq!(all.iter().any(contains), hit.is_some(), "region {x},{y}");
        assert_eq!(
            clipped.iter().any(contains),
            inside.contains(&x) && inside.contains(&y) && hit.is_some(),
            "clipped {x},{y}"
        );
        verify(x, y, rgba, hit);
    }
    image
}

#[test]
fn picking_matches_mirrored_slanted_hair_overlap_and_tiny_output() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    let (mut bundle, mut frame) = scene();
    frame.transparent_bg = true;
    for pixel in bundle.cards[1].rgba_frames[0].as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[255, 0, 0, 255]);
    }
    for (i, pixel) in bundle.cards[0].rgba_frames[0]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        // A single-texel diagonal strand with a transparent gap and a faint tip.
        let x = i % 16;
        let y = i / 16;
        let alpha = if y == 8 || x != 4 + y / 2 {
            0
        } else if y == 14 {
            8
        } else {
            255
        };
        pixel.copy_from_slice(&[0, 0, 255, alpha]);
    }
    gpu.try_upload_bundle(&bundle).unwrap();
    let front = &mut frame.layer_instances[1];
    front.tile_to_world.x_axis = (-Vec3::X).extend(0.);
    front.tile_to_world.y_axis.x = 0.25;
    front.tile_to_world.w_axis.x = 6.;
    let image = check_pixels(&mut gpu, &bundle, &frame, 16, |x, y, rgba, hit| {
        let top = hit.unwrap().actor_id == "top";
        assert_eq!(top, rgba[2] > 0, "actor at {x},{y}");
    });
    assert_eq!(
        image.as_chunks::<4>().0.iter().filter(|p| p[2] > 0).count(),
        15
    );
    frame.layer_instances.remove(0);
    frame.layer_instances[0].sampling = LayerSampling::Linear;
    for side in [1, 3, 16, 32] {
        let image = check_pixels(&mut gpu, &bundle, &frame, side, |_, _, _, hit| {
            if let Some(hit) = hit {
                assert_eq!(hit.actor_id, "top");
            }
        });
        assert!(image.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    }
    assert!(gpu.layers.as_ref().unwrap().controlled.is_none());
}

#[test]
fn picking_applies_mask_in_independent_pose_before_reduction_in_either_order() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    let (mut bundle, mut frame) = masked_scene();
    for card in &mut bundle.cards {
        for pixel in card.rgba_frames[0].as_chunks_mut::<4>().0 {
            if pixel[3] != 0 {
                pixel[3] = 128;
            }
        }
    }
    gpu.try_upload_bundle(&bundle).unwrap();
    frame.layer_instances[0].bend = Some([3., -2.]);
    let mask = &mut frame.layer_instances[1];
    mask.sampling = LayerSampling::Linear;
    mask.tile_to_world.w_axis.x += 2.25;
    let verify = |x, y, rgba: &[u8], hit: Option<LiveLayerHit<'_>>| {
        if let Some(hit) = hit {
            assert_eq!(hit.part, "root");
            assert!((2..14).contains(&y) && (5..=15).contains(&x));
        }
        if y == 8 {
            let expected = match x {
                5 => 48,
                6..=14 => 64,
                15 => 16,
                _ => 0,
            };
            assert_eq!(rgba[3], expected, "row at {x}");
        }
    };
    let image = check_pixels(&mut gpu, &bundle, &frame, 16, verify);
    let hit = gpu
        .pick_live_layer_at(&bundle, frame.frame_id, [16; 2], [0.375, 0.25])
        .unwrap()
        .unwrap();
    assert_eq!(hit.local, [8., 8.]); // The displaced centre still selects the original centre.
    frame.layer_instances.reverse();
    assert_eq!(check_pixels(&mut gpu, &bundle, &frame, 16, verify), image);
    // A visible mask still participates at its own painter's position.
    frame.layer_instances[0].mask_only = false;
    for part in ["root", "window"] {
        check_pixels(&mut gpu, &bundle, &frame, 16, |_, _, _, hit| {
            if let Some(hit) = hit {
                assert_eq!(hit.part, part);
            }
        });
        frame.layer_instances.reverse();
    }
    frame.layer_instances[0].mask_only = true;

    // Disjoint alternating strips have 50% coverage independently, but
    // multiplying the sampled coverages BEFORE the 2:1 reduction leaves zero.
    frame.layer_instances[0].tile_to_world = frame.layer_instances[1].tile_to_world;
    frame.layer_instances[1].bend = None;
    for (id, card) in bundle.cards.iter_mut().enumerate() {
        for (i, pixel) in card.rgba_frames[0]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            pixel[3] = if i % 2 == id { 255 } else { 0 };
        }
    }
    gpu.try_upload_bundle(&bundle).unwrap();
    let empty = check_pixels(&mut gpu, &bundle, &frame, 8, |_, _, _, hit| {
        assert!(hit.is_none())
    });
    assert!(empty.iter().all(|&v| v == 0));
}

#[test]
fn picking_grid_preserves_every_rim_and_internal_seam_and_restores_source_pixels() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    let (mut bundle, mut frame) = scene();
    frame.transparent_bg = true;
    frame.layer_instances.truncate(1);
    for (i, pixel) in bundle.cards[1].rgba_frames[0]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        pixel.copy_from_slice(&[(i % 16 * 12) as u8, (i / 16 * 12) as u8, 0, 255]);
    }
    gpu.try_upload_bundle(&bundle).unwrap();
    let verify = |x, y, rgba: &[u8], hit: Option<LiveLayerHit<'_>>| {
        assert_eq!(rgba[3], 255, "seam at {x},{y}");
        let local = hit.unwrap().local;
        for axis in 0..2 {
            let expected = local[axis].floor() as u8 * 12;
            assert!(
                rgba[axis].abs_diff(expected) <= 1,
                "at {x},{y}, {local:?} {rgba:?}"
            );
        }
    };
    let before = check_pixels(&mut gpu, &bundle, &frame, 32, verify);
    frame.layer_instances[0].bend = Some([3.125, -2.375]);
    let after = check_pixels(&mut gpu, &bundle, &frame, 32, verify);
    assert_ne!(before, after);
    frame.layer_instances[0].bend = None;
    assert_eq!(check_pixels(&mut gpu, &bundle, &frame, 32, verify), before);
}

#[test]
fn picking_rejects_absent_replaced_singular_and_cross_actor_masks_and_folded_cells() {
    let (bundle, mut frame) = masked_scene();
    let pool = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &wgpu::Limits::default(), 0).unwrap();
    let prepare = |frame: &SimFrameSnapshot, hidden: &[bool]| {
        Batch::prepare(
            frame,
            hidden,
            &pool.card_frame_offsets,
            [16; 2],
            &DrawPass::Playback,
            2048,
            None,
        )
    };
    assert_eq!(prepare(&frame, &[]).len(), 1);
    assert_eq!(prepare(&frame, &[false, true]).len(), 0);
    let mask = frame.layer_instances.pop().unwrap();
    assert_eq!(prepare(&frame, &[]).len(), 0);
    frame.layer_instances.push(EvaluatedLayer {
        actor_index: 0,
        ..mask
    });
    assert_eq!(prepare(&frame, &[]).len(), 0);
    frame.layer_instances[1] = EvaluatedLayer {
        tile_to_world: Mat4::ZERO,
        ..mask
    };
    assert_eq!(prepare(&frame, &[]).len(), 0);
    frame.layer_instances[1] = mask;
    for bend in [
        [8., 0.],
        [0., -8.],
        [f32::NAN, 0.],
        [f32::from_bits(8f32.to_bits() - 1), 0.],
    ] {
        frame.layer_instances[0].bend = Some(bend);
        assert_eq!(prepare(&frame, &[]).len(), 0, "folded cell {bend:?}");
    }
    frame.layer_instances[0].bend = Some([6.75, -7.25]);
    let batch = prepare(&frame, &[]);
    let control = &batch.controls[0];
    for y in 0..=32 {
        for x in 0..=32 {
            let p = Vec2::new(x as f32, y as f32) * 0.5;
            let size = Vec2::splat(16.);
            let moved = control.deform(p, size);
            if x == 0 || y == 0 || x == 32 || y == 32 {
                assert_eq!(moved, p);
            }
            assert!((control.unbend(moved, size) - p).abs().max_element() < 0.0001);
        }
    }
}

#[test]
fn picking_regions_merge_identical_runs_without_bridging_a_single_pixel_hole() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    let (mut bundle, mut frame) = scene();
    frame.layer_instances.truncate(1);
    frame.transparent_bg = true;
    bundle.cards[1].rgba_frames[0][(8 * 16 + 7) * 4 + 3] = 0;
    gpu.try_upload_bundle(&bundle).unwrap();
    check_pixels(&mut gpu, &bundle, &frame, 16, |_, _, _, _| {});
    let regions =
        |bounds| gpu.live_layer_hit_regions(&bundle, frame.frame_id, [16; 2], Some(bounds));
    let rows = regions([4, 6, 12, 11]).unwrap();
    let px = rows
        .iter()
        .map(|r| r.map(|v| (16. * v) as u32))
        .collect::<Vec<_>>();
    assert_eq!(
        px,
        [[4, 6, 12, 8], [4, 8, 7, 9], [8, 8, 12, 9], [4, 9, 12, 11]]
    );
    assert!(regions([7, 8, 8, 9]).unwrap().is_empty());
    assert!(regions([0, 0, 0, 0]).unwrap().is_empty());
    assert!(regions([4, 3, 2, 1]).is_err());
    assert!(regions([0, 0, 16, 17]).is_err());
    assert!(gpu
        .live_layer_hit_regions(&bundle, frame.frame_id + 1, [16; 2], None)
        .is_err());
    assert!(gpu
        .live_layer_hit_regions(&bundle, frame.frame_id, [16, 17], None)
        .is_err());
    gpu.invalidate_live_layer_frame();
    assert!(gpu
        .live_layer_hit_regions(&bundle, frame.frame_id, [16; 2], None)
        .is_err());
    assert!(gpu
        .pick_live_layer_at(&bundle, frame.frame_id, [16; 2], [0.5, 0.])
        .is_err());
    check_pixels(&mut gpu, &bundle, &frame, 16, |_, _, _, _| {});
}

#[test]
fn picking_compares_an_unpadded_cut_an_overdrawn_cut_and_one_bent_drawing() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    // A 16x8 ribbon. Both halves pivot about their outer ends. Match the
    // centre and endpoints of the bent centreline in every variant.
    let (mut bundle, mut frame) = masked_scene();
    let live = bundle.rigs[0]
        .extensions
        .as_mut()
        .unwrap()
        .live_layers
        .as_mut()
        .unwrap();
    live.layers[0].mask_bone = None;
    live.layers[1].mask_only = false;
    live.layers[1].frames[1].origin = [0; 2];
    frame.layer_instances[0].mask_bone = None;
    frame.layer_instances[1].mask_only = false;
    let base = frame.layer_instances[0].tile_to_world;
    let cut = |slope: f32, lift| {
        let transform = Mat4::from_cols(
            Vec3::new(1., slope, 0.).extend(0.),
            Vec3::new(-slope, 1., 0.).extend(0.),
            Vec3::Z.extend(0.),
            Vec3::new(slope * 8., lift, 0.).extend(1.),
        );
        assert_eq!(
            transform.transform_point3(Vec3::new(8., 8., 0.)),
            Vec3::new(8., 11., 0.)
        );
        base * transform
    };
    frame.layer_instances[0].tile_to_world = cut(3. / 8., 0.);
    frame.layer_instances[1].tile_to_world = cut(-3. / 8., 6.);
    let gaps = [Some(0), Some(1), None].map(|overlap| {
        for (id, card) in bundle.cards.iter_mut().enumerate() {
            for (i, pixel) in card.rgba_frames[0]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let x = i % 16;
                let keep =
                    overlap.is_none_or(|pad| if id == 1 { x < 8 + pad } else { x >= 8 - pad });
                pixel[3] = if keep && (4..12).contains(&(i / 16)) {
                    255
                } else {
                    0
                };
            }
        }
        if overlap.is_none() {
            frame.layer_instances.truncate(1);
            frame.layer_instances[0].tile_to_world = base;
            frame.layer_instances[0].bend = Some([0., 3.]);
        }
        gpu.try_upload_bundle(&bundle).unwrap();
        // Sample [7,9) x [11,13) inside the intended join, eight output
        // pixels per source unit. This excludes the different outer contours.
        let pixels = check_pixels(&mut gpu, &bundle, &frame, 128, |_, _, _, _| {});
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                (56..72).contains(&(i % 128)) && (88..104).contains(&(i / 128)) && p[3] == 0
            })
            .count()
    });
    eprintln!("transparent join pixels out of 256 (flush cut, one-pixel overlap, mesh): {gaps:?}");
    assert!(gaps[0] > 0);
    assert_eq!(&gaps[1..], &[0, 0]);
}
