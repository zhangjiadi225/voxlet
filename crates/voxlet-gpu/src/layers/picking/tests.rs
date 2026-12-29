use super::*;
use crate::{tests::make_card_test_bundle, DrawPass};
use glam::{Mat4, Vec3};
use voxlet_format::{BoneVisual, LayerSampling, LayerTile, LiveLayer, LiveLayers};
use voxlet_sim::{layers::EvaluatedLayer, SimFrameSnapshot, VoxletSimulation};

mod coverage;

fn scene() -> (VoxletWorldBundle, SimFrameSnapshot) {
    let mut bundle = make_card_test_bundle();
    let mut solid = bundle.cards[0].clone();
    solid.id = "solid".into();
    solid.rgba_frames[0].fill(255);
    bundle.cards.push(solid);
    let rig = &mut bundle.rigs[0];
    rig.bones[0].visual = BoneVisual::Empty;
    rig.extensions.get_or_insert_default().live_layers = Some(LiveLayers {
        canvas: [20, 22],
        world_height: 22.,
        layers: vec![LiveLayer {
            bone_index: 0,
            pivot: [0.; 2],
            frames: vec![
                LayerTile {
                    card_id: "solid".into(),
                    origin: [0, 0],
                },
                LayerTile {
                    card_id: "hero_card".into(),
                    origin: [2, 3],
                },
            ],
            anchors: Default::default(),
            mask_bone: None,
            mask_only: false,
            sampling: LayerSampling::Nearest,
        }],
    });
    let mut top = bundle.actors[0].clone();
    top.id = "top".into();
    bundle.actors.push(top);
    let mut frame = VoxletSimulation::new(bundle.clone()).step(0.);
    frame.camera.target = Vec3::ZERO;
    frame.camera.pitch_rad = 0.;
    frame.camera.yaw_rad = 0.;
    frame.camera.ortho_height_voxels = 16.;
    // Project a complete tile across the viewport. Both players share the
    // rig and the top actor currently uses its second drawing, with a hole.
    frame.layer_instances = (0..2)
        .map(|actor_index| EvaluatedLayer {
            actor_index,
            pixels_per_voxel: 1.,
            mask_bone: None,
            mask_only: false,
            bend: None,
            bone_index: 0,
            card_index: 1 - actor_index,
            frame: actor_index as u16,
            sampling: LayerSampling::Nearest,
            tile_to_world: Mat4::from_cols(
                Vec3::X.extend(0.),
                (-Vec3::Z).extend(0.),
                Vec3::Y.extend(0.),
                Vec3::new(-8., 0., 8.).extend(1.),
            ),
        })
        .collect();
    (bundle, frame)
}

#[test]
fn picking_uses_submitted_order_cropped_origins_and_particle_replacements() {
    let (bundle, mut frame) = scene();
    let pool = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &wgpu::Limits::default(), 0).unwrap();
    let prepare = |f: &SimFrameSnapshot, hidden: &[bool], previous| {
        Batch::prepare(
            f,
            hidden,
            &pool.card_frame_offsets,
            [16, 16],
            &DrawPass::Playback,
            2048,
            previous,
        )
    };
    let batch = prepare(&frame, &[], None);
    // An edit after submission cannot move the previous drawing.
    frame.layer_instances[1].tile_to_world = Mat4::ZERO;
    let hit = batch
        .pick(&bundle, Vec2::new(0.0625, -0.0625))
        .unwrap()
        .unwrap();
    assert_eq!(
        hit,
        LiveLayerHit {
            actor_id: "top",
            part: "root",
            frame: 1,
            local: [10.5, 11.5],
        }
    );
    assert_eq!(
        batch
            .pick(&bundle, Vec2::new(-0.8125, 0.))
            .unwrap()
            .unwrap()
            .actor_id,
        "pet_0"
    );
    let singular = prepare(&frame, &[], Some(batch));
    assert_eq!(
        singular
            .pick(&bundle, Vec2::ZERO)
            .unwrap()
            .unwrap()
            .actor_id,
        "pet_0"
    );
    frame.layer_instances[1].tile_to_world = frame.layer_instances[0].tile_to_world;
    let replaced = prepare(&frame, &[false, true], Some(singular));
    assert_eq!(
        replaced
            .pick(&bundle, Vec2::ZERO)
            .unwrap()
            .unwrap()
            .actor_id,
        "pet_0"
    );
    let hidden = prepare(&frame, &[true, true], Some(replaced));
    assert_eq!(hidden.pick(&bundle, Vec2::ZERO).unwrap(), None);
}

#[test]
fn picking_resolves_rotated_filtered_tiles_and_subpixel_coverage() {
    // The pointer is just outside a rotated tile, inside its linear filter.
    let mut quad = Quad {
        x: [0., 1., -0.5, 0.],
        y: [1., 0., 0.25, 0.],
        tile: [0, 1, 1, 0],
    };
    let pixel = |q: &Quad| {
        let layer = LayerSample::new(q, &[0, 0, 0, 255], None, Vec2::ONE)?;
        layer
            .covers(Vec2::ZERO, Vec2::ONE)
            .then(|| layer.inverse * -q.origin())
    };
    assert_eq!(pixel(&quad), None);
    quad.tile[3] = 1;
    assert_eq!(pixel(&quad), Some(Vec2::new(-0.25, 0.5)));
    assert_eq!(quad.alpha(&[], Vec2::splat(f32::MAX)), 0.);
    assert_eq!(quad.alpha(&[], Vec2::NAN), 0.);

    // One source texel in the upper left contributes a quarter of the output.
    let quad = Quad {
        x: [1., 0., -1., 0.],
        y: [0., -1., 1., 0.],
        tile: [0, 2, 2, 1],
    };
    let pixel = |a| {
        let mut rgba = [0; 16];
        rgba[3] = a;
        LayerSample::new(&quad, &rgba, None, Vec2::splat(2.))
            .unwrap()
            .covers(Vec2::ZERO, Vec2::splat(2.))
    };
    assert!(!pixel(1));
    assert!(pixel(2));
}

#[test]
fn picking_rejects_mismatched_viewports_frames_and_reloaded_bundles() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    let (bundle, frame) = scene();
    gpu.try_upload_bundle(&bundle).unwrap();
    gpu.advance_headless_frame(&bundle, &frame);
    let pick =
        |gpu: &VoxletGpuRenderer, id, size| gpu.pick_live_layer_at(&bundle, id, size, [0.; 2]);
    assert_eq!(
        pick(&gpu, frame.frame_id, [32; 2])
            .unwrap()
            .unwrap()
            .actor_id,
        "top"
    );
    assert!(pick(&gpu, frame.frame_id, [16; 2]).is_err());
    assert!(pick(&gpu, frame.frame_id + 1, [32; 2]).is_err());
    gpu.try_upload_bundle(&bundle).unwrap();
    assert!(pick(&gpu, frame.frame_id, [32; 2]).is_err());
}
