use super::*;
use voxlet_format::{LayerSampling, LayerTile, LiveLayer, LiveLayers};
use voxlet_sim::ViewSpec;

#[test]
fn live_layer_pick_rejects_a_second_view_or_a_reused_actor_slot() {
    let mut gpu = match VoxletGpuRenderer::new_headless(1) {
        Ok(gpu) => gpu,
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping live layer pick test without a GPU adapter");
            return;
        }
        Err(error) => panic!("headless renderer failed: {error}"),
    };
    let mut bundle = build_two_actor_bundle();
    bundle.cards[0].rgba_frames.truncate(1);
    let rig = &mut bundle.rigs[0];
    rig.bones[0].visual = BoneVisual::Empty;
    rig.extensions.get_or_insert_default().live_layers = Some(LiveLayers {
        canvas: [2; 2],
        world_height: 4.,
        layers: vec![LiveLayer {
            bone_index: 0,
            pivot: [0.; 2],
            frames: vec![
                LayerTile {
                    card_id: "card_a".into(),
                    origin: [0; 2],
                };
                2
            ],
            anchors: Default::default(),
            sampling: LayerSampling::Nearest,
            mask_bone: None,
            mask_only: false,
        }],
    });
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
    let sim = rt.sim.as_mut().unwrap();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    for (actor_id, x) in [("left", 0.), ("right", 8.)] {
        sim.try_apply_packet(HostPacket::SpawnActor {
            actor_id: actor_id.into(),
            template_id: "actor_a".into(),
            position: [x, 0., 0.],
            yaw: 0.,
        })
        .unwrap();
    }
    sim.camera.target = glam::Vec3::new(0., 0., 2.);
    sim.camera.pitch_rad = 0.;
    sim.camera.yaw_rad = 0.;
    sim.camera.ortho_height_voxels = 16.;
    rt.step_deterministic(0.).unwrap();

    // Use the normal playback pass on a 32x32 offscreen view. A missed
    // presentation must retain both this sample and its renderer submission.
    let sim = rt.sim.as_mut().unwrap();
    let first = &rt.observed.as_ref().unwrap().frame;
    let first_id = first.frame_id;
    gpu.advance_headless_frame(&sim.bundle, first);
    rt.main_submission = gpu.live_layer_submission();
    let skipped = sim.step_rendered(16.);
    rt.finish_rendered(skipped, Ok(observation::Presentation::Skipped))
        .unwrap();

    // Replay can advance history without a submission. The previously drawn
    // actor remains the only valid target until another view is presented.
    let sim = rt.sim.as_mut().unwrap();
    let advanced = sim.step_rendered(16.);
    assert!(gpu.advance_replay_frame(&sim.bundle, &advanced.frame, &advanced.actors));
    rt.finish_rendered(advanced, Ok(observation::Presentation::Advanced))
        .unwrap();
    let sim = rt.sim.as_ref().unwrap();
    let sample = rt.observed.as_ref().unwrap();
    let main = &sample.frame;
    assert_eq!(main.frame_id, first_id);
    let mut camera = main.camera;
    camera.target.x = 8.;
    let second = sim.evaluate_view(
        sample,
        &ViewSpec {
            view_id: "other".into(),
            camera,
            camera_version: 2,
            parallax_strength: 0.,
            lod_bias: 0.,
        },
    );
    assert_eq!(main.frame_id, second.frame.frame_id);
    let center = |gpu: &VoxletGpuRenderer, bundle: &VoxletWorldBundle| {
        gpu.pick_live_layer_at(bundle, main.frame_id, [32; 2], [0.; 2])
            .unwrap()
            .unwrap()
            .actor_id
            .to_owned()
    };
    assert_eq!(center(&gpu, &sim.bundle), "left");
    assert_eq!(rt.live_layer_frame_id(sim, &gpu), Ok(main.frame_id));
    gpu.advance_headless_frame(&sim.bundle, &second.frame);
    assert_eq!(center(&gpu, &sim.bundle), "right");
    assert_eq!(rt.live_layer_frame_id(sim, &gpu), Err("staleSample"));

    gpu.advance_headless_frame(&sim.bundle, main);
    rt.main_submission = gpu.live_layer_submission();
    assert_eq!(rt.live_layer_frame_id(sim, &gpu), Ok(main.frame_id));
    let slot = sample.actor("left").unwrap().actor_index;
    let sim = rt.sim.as_mut().unwrap();
    sim.try_apply_packet(HostPacket::DespawnActor {
        actor_id: "left".into(),
    })
    .unwrap();
    let sim = rt.sim.as_ref().unwrap();
    // The old slot now resolves to a different actor sharing the very same tile.
    assert_eq!(sim.bundle.actors[slot].id, "right");
    assert_eq!(rt.live_layer_frame_id(sim, &gpu), Err("staleSample"));
}
