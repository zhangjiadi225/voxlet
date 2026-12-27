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
        renderer.try_upload_bundle(&world).unwrap();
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
    let mut response = super::render(tmp.path(), &index.build, None, request).unwrap();
    let proof = &response["frames"][0]["image"]["capture"];
    assert_eq!(proof["actual_clip"], "turn");
    assert_eq!(proof["budget"], 501);
    assert_eq!(proof["time_ms"], 300);
    assert!(proof["allocations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["drawn"].as_u64() < a["desired"].as_u64()
            && a["sample_interval"][0] == 0
            && a["sample_interval"][1] == a["desired"]));
    let schema = crate::commands::schema::edit_schema();
    let images = &schema["properties"]["review"]["properties"]["images"];
    assert_eq!(images["type"], "object");
    let required = &images["additionalProperties"]["items"]["required"];
    assert!(required.as_array().unwrap().contains(&"capture".into()));
    for field in required.as_array().unwrap() {
        assert!(!response["review"]["images"]["shell"][0][field.as_str().unwrap()].is_null());
    }
    response["review"]["reviewer"] = "fixture".into();
    snapshot.review = Some(serde_json::from_value(response["review"].clone()).unwrap());
    snapshot.verify(tmp.path()).unwrap();
    let mut stale = snapshot.clone();
    stale.calibration_revision = Some("0123456789abcdef".into());
    assert!(stale.verify(tmp.path()).is_err());
    stale.review.as_mut().unwrap().calibration_revision = stale.calibration_revision.clone();
    // Relabeling the review without a matching captured PNG is not enough.
    assert!(stale.verify(tmp.path()).is_err());
    response["review"]["images"]["shell"][0]["capture"]["time_ms"] = 0.into();
    snapshot.review = Some(serde_json::from_value(response["review"].clone()).unwrap());
    assert!(snapshot.verify(tmp.path()).unwrap_err().contains("capture"));
}

#[test]
fn approval_checks_the_requested_frame_and_detects_omitted_draws() {
    use serde_json::json;
    use voxlet_authoring::repository::Index;
    use voxlet_compiler::media::storage::ScratchDir;
    if matches!(VoxletGpuRenderer::new_headless(1), Err(GpuError::NoAdapter)) {
        return;
    }
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let doc: Document = serde_json::from_str(include_str!(
        "../../../../../../examples/authoring/flex/entity.json"
    ))
    .unwrap();
    let policy=serde_json::from_value(json!({
        "rules":{"clearance":{"rep":"shell","kind":"posed_ray","action":"turn","beat":1,
            "origin":[40,40,40],"direction":[0,0,-1],"expect":{"kind":"clear"}}},
        "views":{"joint":{"rep":"shell","action":"turn","time_ms":300,"view_deg":[157,25],"size":[160,144],"full_detail":true}}
    })).unwrap();
    let index = Index::create(tmp.path(), &doc, policy).unwrap();
    let approve = |time: u32, budget: u32| {
        let request =
            serde_json::from_value(json!({"op":"render","action":"turn","times_ms":[time],
            "size":[160,144],"views_deg":[[157,25]],"particle_budget":budget,"detail":"full"}))
            .unwrap();
        let mut result = super::render(tmp.path(), &index.build, None, request).unwrap();
        result["review"]["reviewer"] = "fixture".into();
        let cmd = serde_json::from_value(json!({"mode":"approve","operation_id":"review",
            "base_revision":doc.revision().unwrap(),"review":result["review"]}))
        .unwrap();
        Index::apply(tmp.path(), &cmd)
    };
    for (t, b) in [(300, 0), (300, 501), (299, 650000)] {
        assert!(approve(t, b).unwrap_err().contains("missing required view"));
    }
    approve(300, 650000).unwrap();
    let snapshot = Index::open(tmp.path())
        .unwrap()
        .current(tmp.path())
        .unwrap();
    assert!(snapshot.approved);
    assert_eq!(snapshot.approved_actions()["shell"], ["turn"]);
}
