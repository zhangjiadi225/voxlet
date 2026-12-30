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

#[test]
fn visible_particle_roundtrips_a_cropped_shared_drawing_without_changing_its_peers() {
    use voxlet_format::grid::{GridColor, GridEdit};
    use voxlet_format::VoxletLimits;

    let (mut bundle, mut frame) = scene();
    let layers = &mut bundle.rigs[0]
        .extensions
        .as_mut()
        .unwrap()
        .live_layers
        .as_mut()
        .unwrap()
        .layers;
    let shared = layers[0].frames[1].clone();
    layers[0].frames.push(shared);
    frame.layer_instances[1].bend = Some([1.25, -2.]);
    frame.layer_instances[1].sampling = LayerSampling::Linear;
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    gpu.try_upload_bundle(&bundle).unwrap();
    gpu.read_frame(&bundle, &frame, 8, 8, DrawPass::Playback)
        .unwrap();
    let hit = gpu
        .pick_live_particle_at(&bundle, frame.frame_id, [8, 8], [0.125, -0.125])
        .unwrap()
        .unwrap();
    assert_eq!(hit.layer.actor_id, "top");
    let pick = serde_json::to_value(&hit).unwrap();
    let at: GridAddress = serde_json::from_value(pick["particle"].clone()).unwrap();
    assert_eq!(pick["particle"]["rigId"], "hero_rig");
    assert_eq!(pick["particle"]["frame"], 1);
    let src = at.read(&bundle).unwrap();
    assert!(src.occupied());
    let replacement = GridColor::Rgba([241, 129, 31, 27]);
    let mut edit = GridEdit {
        at,
        color: replacement,
        expected: Some(replacement),
    };
    let limits = VoxletLimits::default();
    assert!(edit.apply(&mut bundle, &limits).is_err());
    assert_eq!(bundle.cards.len(), 2);
    edit.expected = Some(src);
    assert_eq!(edit.apply(&mut bundle, &limits).unwrap(), src);
    let reopened = VoxletWorldBundle::decode_vxc(&bundle.encode_vxc().unwrap(), &limits).unwrap();
    assert_eq!(reopened.cards.len(), 3);
    assert_eq!(edit.at.read(&reopened).unwrap(), replacement);
    let GridAddress::Part { frame, .. } = &mut edit.at else {
        panic!()
    };
    *frame = 2;
    assert_eq!(edit.at.read(&reopened).unwrap(), src);
}

#[test]
fn grid_flight_roundtrips_cropped_layers_and_indexed_drawings_on_the_actor_clock() {
    use voxlet_format::{
        grid::{GridColor, GridFlight},
        VoxletLimits,
    };
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    let limits = VoxletLimits::default();
    for layered in [false, true] {
        let mut bundle = if layered {
            scene().0
        } else {
            make_card_test_bundle()
        };
        let (id, drawing) = if layered {
            // The (2, 3) crop puts local cell (3, 7) at (5, 10).
            bundle.actors.truncate(1);
            (5 + 20 * 10, 1)
        } else {
            let card = &mut bundle.cards[0];
            let mut other = card.rgba_frames[0].clone();
            other[(7 * 16 + 3) * 4] = 9;
            card.rgba_frames.push(other);
            assert!(card.try_encode_grid_palette());
            (3 + 16 * 7, 0)
        };
        let at = GridAddress::Part {
            rig_id: "hero_rig".into(),
            part: "root".into(),
            frame: drawing,
            id,
        };
        let flight = GridFlight {
            clip: "float".into(),
            duration_ms: 600,
            offset: [-2., 0.],
        };
        let color = at.read(&bundle).unwrap();
        assert!(color.occupied());
        assert!(flight
            .apply(&mut bundle, &at, Some(GridColor::Rgba([0; 4])), &limits)
            .is_err());
        let name = flight
            .apply(&mut bundle, &at, Some(color), &limits)
            .unwrap();
        assert!(flight.apply(&mut bundle, &at, None, &limits).is_err());
        let reopened =
            VoxletWorldBundle::decode_vxc(&bundle.encode_vxc().unwrap(), &limits).unwrap();
        assert_eq!(at.read(&reopened).unwrap(), color);
        let free = GridAddress::Part {
            rig_id: "hero_rig".into(),
            part: name,
            frame: 1,
            id: if layered { id } else { 0 },
        };
        assert_eq!(free.read(&reopened).unwrap(), color);
        if !layered {
            assert_eq!(
                reopened.cards[0].grid_color(2, id),
                Some(GridColor::Rgba([0; 4]))
            );
            assert_ne!(reopened.cards[0].grid_color(1, id), Some(color));
        }
        gpu.try_upload_bundle(&reopened).unwrap();
        let mut sim = VoxletSimulation::new(reopened);
        let mut sample = |clock| {
            sim.seek_actor_time_ms("pet_0", "float", clock).unwrap();
            let mut frame = sim.step(0.);
            frame.camera.pitch_rad = 0.;
            frame.camera.yaw_rad = 0.;
            frame.camera.ortho_height_voxels = 24.;
            if layered {
                assert_eq!(frame.layer_instances.len(), 2);
                assert_eq!(
                    frame.layer_instances[0].frame,
                    if clock > 0 && clock < 600 { 2 } else { 1 }
                );
            }
            gpu.render_rgba8_frame(&sim.bundle, &frame, 192, 192)
                .unwrap()
                .0
        };
        let original = sample(0);
        let moved = sample(300);
        assert!(original != moved);
        assert!(original == sample(600));
        assert!(moved == sample(300));
        assert!(original == sample(0));
    }
}
