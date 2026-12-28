use super::*;
use voxlet_compiler::entity::Document;
use voxlet_gpu::GpuError;
use voxlet_sim::packet::HostPacket;

fn session() -> McpSession {
    let doc: Document = serde_json::from_str(include_str!(
        "../../../../../../examples/authoring/flex/entity.json"
    ))
    .unwrap();
    let bundle = doc.encode("shell").unwrap().decode().unwrap().bundle;
    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.start_observation("flex", "turn").unwrap();
    sim.camera.yaw_rad = 0.4;
    sim.night_blend = 0.35;
    sim.step(137.);
    McpSession {
        bundle: Some(bundle),
        sim: Some(sim),
        ..Default::default()
    }
}

fn preview(sim: &mut VoxletSimulation) {
    sim.try_apply_packet(HostPacket::SetBonePreview {
        actor_id: "flex".into(),
        bone_id: sim.bundle.rigs[0].bones[0].id.clone(),
        rotation_quat: Some([0., 0., 1., 0.]),
    })
    .unwrap();
}

#[test]
fn replay_is_independent_of_request_order_and_preserves_the_next_step() {
    let mut active = session();
    let mut control = session();
    let sim = active.sim.as_ref().unwrap();
    let sample = |time| {
        with_sample(sim, Some(time), |_, base| {
            assert_eq!(base.frame.time_ms, u64::from(time));
            assert_eq!(base.frame.camera.yaw_rad, sim.camera.yaw_rad);
            assert_eq!(base.actor("flex")?.resolved.as_deref(), Some("turn"));
            Ok(base.actor("flex")?.bones.clone())
        })
        .unwrap()
    };
    let times = [200, 317, 400];
    let first = times.map(sample);
    for i in (0..3).rev() {
        assert_eq!(sample(times[i]), first[i]);
    }
    for args in [
        json!({"time_ms":200,"timestamps_ms":[300,400]}),
        json!({"diag_views":true,"timestamps_ms":[300,400]}),
        json!({"timestamps_ms":[100,200,"300"]}),
        json!({"time_ms":MAX_REPLAY_MS+1,"night_blend":0.8}),
    ] {
        assert_eq!(call_render_view(&mut active, &args)["isError"], true);
        assert!(active.renderer.is_none());
    }
    let next = active.sim.as_mut().unwrap().step_observed(16.);
    let expected = control.sim.as_mut().unwrap().step_observed(16.);
    assert_eq!(next.frame.time_ms, expected.frame.time_ms);
    assert_eq!(next.frame.frame_id, expected.frame.frame_id);
    assert_eq!(next.frame.night_blend, expected.frame.night_blend);
    assert_eq!(next.actors[0].bones, expected.actors[0].bones);
}

#[test]
fn temporary_pose_is_available_now_and_never_substituted_with_a_replay() {
    let mut active = session();
    let sim = active.sim.as_mut().unwrap();
    preview(sim);
    let before = sim.peek_observed();
    assert!(sim.has_pose_preview());
    assert!(Request::parse(&json!({"diag_views":true,"night_blend":0.7}), sim).is_ok());
    for args in [
        json!({"time_ms":200}),
        json!({"timestamps_ms":[400,300,200]}),
        json!({"diag_views":true,"time_ms":0}),
    ] {
        let response = call_render_view(&mut active, &args);
        assert_eq!(response["isError"], true);
        assert!(response["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("current pose"));
    }
    let sim = active.sim.as_ref().unwrap();
    assert!(sim.has_pose_preview());
    let after = sim.peek_observed();
    assert_eq!(before.frame.frame_id, after.frame.frame_id);
    assert_eq!(before.actors[0].bones, after.actors[0].bones);
    assert!(active.renderer.is_none());
}

fn performance(active: &mut McpSession) -> Value {
    let reply = super::super::handle_mcp_request(
        active,
        &json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "voxlet_performance", "arguments": {}}
        }),
    )
    .unwrap();
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn performance_without_a_renderer_is_read_only() {
    let mut active = session();
    let stats = performance(&mut active);
    assert!(stats["resident_surfels"].as_u64().unwrap() > 0);
    assert!(stats["estimated_gpu_bytes"].is_null());
    assert!(stats["last_submission"].is_null());
    assert!(active.renderer.is_none());
}

#[test]
fn single_reverse_strip_and_six_views_return_actual_pixels_without_changing_the_scene() {
    let mut renderer = match VoxletGpuRenderer::new_headless(1) {
        Ok(renderer) => renderer,
        Err(GpuError::NoAdapter) => return,
        Err(error) => panic!("{error}"),
    };
    let mut active = session();
    renderer
        .try_upload_bundle(active.bundle.as_ref().unwrap())
        .unwrap();
    active.renderer = Some(renderer);
    let render = |session: &mut McpSession, args: Value| -> Value {
        let reply = call_render_view(session, &args);
        assert_eq!(reply["isError"], false, "{}", reply["content"][0]["text"]);
        assert_eq!(reply["content"][1]["mimeType"], "image/png");
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let strip = render(
        &mut active,
        json!({"width":96,"height":96,"timestamps_ms":[200,300,400],"night_blend":0.8}),
    );
    assert_eq!(strip["source"], "bundle_replay");
    assert_eq!(strip["night_blend"].as_f64().unwrap() as f32, 0.8);
    for (idx, time) in [200, 300, 400].into_iter().enumerate().rev() {
        let single = render(
            &mut active,
            json!({"width":96,"height":96,"time_ms":time,"night_blend":0.8}),
        );
        assert_eq!(single["samples"][0], strip["samples"][idx]);
    }
    let sim = active.sim.as_mut().unwrap();
    preview(sim);
    let before = sim.peek_observed();
    let current = render(&mut active, json!({"width":96,"height":96}));
    let stats = performance(&mut active);
    assert_eq!(
        stats["last_submission"]["submitted_surfels"],
        current["active_surfels"]
    );
    assert!(stats["estimated_gpu_bytes"].as_u64().unwrap() > 0);
    assert!(stats["last_submission"]["render_readback_ms"].is_number());
    let views = render(&mut active, json!({"diag_views":true,"night_blend":0.9}));
    assert_eq!(current["source"], "live");
    assert_eq!(views["samples"].as_array().unwrap().len(), 6);
    assert_eq!(views["time_ms"], 137);
    let sim = active.sim.as_ref().unwrap();
    assert!(sim.has_pose_preview());
    assert_eq!(sim.time_ms, 137);
    assert_eq!(sim.camera.yaw_rad, 0.4);
    assert_eq!(sim.night_blend, 0.35);
    let after = sim.peek_observed();
    assert_eq!(after.frame.frame_id, before.frame.frame_id);
    assert_eq!(after.actors[0].bones, before.actors[0].bones);
}

#[test]
fn failed_replacement_keeps_the_previous_source_pose_and_gpu_image_together() {
    let mut active = session();
    active.source_path = Some("original.vxc".into());
    preview(active.sim.as_mut().unwrap());
    let mut next = active.bundle.as_ref().unwrap().clone();
    next.meta.id = "replacement".into();
    assert!(active
        .load_converted(b"invalid", std::path::Path::new("invalid.vxc"))
        .is_err());
    assert!(active.renderer.is_none());
    assert_eq!(active.source_path.as_deref(), Some("original.vxc"));
    assert!(active.sim.as_ref().unwrap().has_pose_preview());

    let mut renderer = match VoxletGpuRenderer::new_headless(1) {
        Ok(renderer) => renderer,
        Err(GpuError::NoAdapter) => return,
        Err(error) => panic!("{error}"),
    };
    renderer
        .try_upload_bundle(active.bundle.as_ref().unwrap())
        .unwrap();
    active.renderer = Some(renderer);
    let args = json!({"width":96,"height":96});
    let before = call_render_view(&mut active, &args);
    assert_eq!(before["isError"], false);
    // An impossible RGBA stride fails the upload preflight without allocating it.
    next.cards.push(voxlet_format::PixelCardAsset {
        id: "oversized".into(),
        width: u16::MAX,
        height: u16::MAX,
        pivot_uv: [0.5, 0.0],
        facing: voxlet_format::CardFacing::CameraBillboardYaw,
        frames: Vec::new(),
        rgba_frames: vec![vec![0; 4]],
        card_palette: Vec::new(),
        indexed_delta_frames: Vec::new(),
    });
    let error = active
        .replace_scene(next, Some("replacement.vxc".into()))
        .unwrap_err();
    assert!(error.contains("GPU upload failed"));
    assert_eq!(active.source_path.as_deref(), Some("original.vxc"));
    assert_ne!(active.bundle.as_ref().unwrap().meta.id, "replacement");
    assert!(active.sim.as_ref().unwrap().has_pose_preview());
    assert_eq!(call_render_view(&mut active, &args), before);
}
