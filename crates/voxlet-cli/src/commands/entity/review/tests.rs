use super::{force_detail, Detail, Replay, VoxletGpuRenderer};
use voxlet_compiler::entity::Document;
use voxlet_gpu::GpuError;

#[test]
fn bending_particles_keep_the_sleeve_contiguous_from_behind() {
    let mut renderer = match VoxletGpuRenderer::new_headless(1) {
        Ok(r) => r,
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping particle render check without a GPU adapter");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    let doc: Document = serde_json::from_str(include_str!(
        "../../../../../../examples/authoring/flex/entity.json"
    ))
    .unwrap();
    let product = doc.encode("shell").unwrap().decode().unwrap();
    for detail in [Detail::Full, Detail::Coarse] {
        let mut world = product.bundle.clone();
        force_detail(&mut world, Some(detail)).unwrap();
        renderer.upload_bundle(&world);
        let mut replay = Replay::new(&world);
        replay.sim.camera.yaw_rad = 157f32.to_radians();
        replay.sim.camera.pitch_rad = 25f32.to_radians();
        replay.play("flex", "turn").unwrap();
        let mut frame = replay.at(300).unwrap().frame;
        for compute in [false, true] {
            frame.surfel_use_compute = compute;
            let (rgba, stats) = renderer
                .render_rgba8_frame(&world, &frame, 640, 540)
                .unwrap();
            // The renderer can promote large draws automatically. The small
            // tier exercises both paths explicitly.
            if matches!(detail, Detail::Coarse) {
                assert_eq!(stats.surfel_compute_draws > 0, compute);
            }
            // The inner edge of this elbow used to break up at grazing angles.
            // Only inspect rows between the collars, away from reflections.
            for y in 294..355 {
                let mut band = (273..355).filter(|x| {
                    let o = (y * 640 + x) * 4;
                    rgba[o + 2].saturating_sub(rgba[o]) > 45
                });
                let start = band.next().expect("missing visible sleeve");
                let mut end = start;
                for x in band {
                    assert_eq!(x, end + 1, "{detail:?} compute={compute} row={y}");
                    end = x;
                }
                assert!(end - start > 25, "too little of the surface visible");
            }
        }
    }
}

#[test]
fn review_evidence_binds_the_captured_pose_and_budget_to_the_png() {
    use voxlet_authoring::{guard::Policy, repository::Index};
    use voxlet_compiler::media::storage::ScratchDir;
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let doc: Document = serde_json::from_str(include_str!(
        "../../../../../../examples/authoring/flex/entity.json"
    ))
    .unwrap();
    let index = Index::create(tmp.path(), &doc, Policy::default()).unwrap();
    let mut snapshot = index.current(tmp.path()).unwrap();
    if matches!(VoxletGpuRenderer::new_headless(1), Err(GpuError::NoAdapter)) {
        return;
    }
    let request = serde_json::from_value(
        serde_json::json!({"op":"render","action":"turn","times_ms":[300],
        "size":[160,144],"views_deg":[[157,25]],"particle_budget":501,"detail":"full"}),
    )
    .unwrap();
    let mut response = super::render(tmp.path(), &index.build, request).unwrap();
    let proof = &response["frames"][0]["image"]["capture"];
    assert_eq!(proof["actual_clip"], "turn");
    assert_eq!(proof["budget"], 501);
    assert_eq!(proof["time_ms"], 300);
    assert!(proof["allocations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["drawn"].as_u64() < a["desired"].as_u64()));
    response["review"]["reviewer"] = "fixture".into();
    snapshot.review = Some(serde_json::from_value(response["review"].clone()).unwrap());
    snapshot.verify(tmp.path()).unwrap();
    response["review"]["images"]["shell"][0]["capture"]["time_ms"] = 0.into();
    snapshot.review = Some(serde_json::from_value(response["review"].clone()).unwrap());
    assert!(snapshot.verify(tmp.path()).unwrap_err().contains("capture"));
}
