use super::*;

mod mesh;

#[test]
fn mcp_initialize_and_tools_list() {
    let mut session = McpSession::default();

    let init_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": MCP_PROTOCOL_VERSION }
        }),
    )
    .expect("initialize should return a response");
    assert_eq!(init_resp["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
    assert!(init_resp["result"]["capabilities"]["tools"].is_object());

    let notif_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    );
    assert!(notif_resp.is_none());

    let ping_resp = handle_mcp_request(
        &mut session,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
    )
    .expect("ping should return a response");
    assert_eq!(ping_resp["id"], 2);

    let list_resp = handle_mcp_request(
        &mut session,
        &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    )
    .expect("tools/list should return a response");
    let tools = list_resp["result"]["tools"]
        .as_array()
        .expect("tools must be array");
    assert_eq!(tools.len(), 32);
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for name in entity::NAMES {
        assert!(names.contains(&name));
    }
    for name in loop_tools::NAMES {
        assert!(names.contains(&name), "missing MCP loop tool '{name}'");
    }
    for name in video::NAMES {
        assert!(names.contains(&name), "missing MCP tool '{name}'");
    }
    for expected in [
        "voxlet_load_scene",
        "voxlet_world_edit",
        "voxlet_observe_sites",
        "voxlet_performance",
        "voxlet_scene_graph",
        "voxlet_validate",
        "voxlet_actor_place",
        "voxlet_actor_update",
        "voxlet_camera_frame",
        "voxlet_camera_frame_object",
        "voxlet_render_view",
        "voxlet_convert_asset",
        "voxlet_craft_pixel",
        "voxlet_effects",
    ] {
        assert!(names.contains(&expected), "missing MCP tool '{expected}'");
    }
}

#[test]
fn mcp_craft_pixel_compiles_loads_and_passes_sprite_qa() {
    let mut session = McpSession::default();
    let resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 31,
            "method": "tools/call",
            "params": {
                "name": "voxlet_craft_pixel",
                "arguments": {
                    "id": "spark_crown",
                    "mirror_x": true,
                    "auto_outline": "#18202c",
                    "palette": { "G": "#fbbf24", "C": "#5eead4" },
                    "frames": [
                        [".G..", "GGGG", "GGCG", "GGGG"],
                        ["G...", "GGGG", "GGCG", "GGGG"]
                    ]
                }
            }
        }),
    )
    .expect("craft_pixel response");
    assert_eq!(resp["result"]["isError"], false);
    let payload: Value =
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(payload["frame_count"], 2);
    assert_eq!(payload["loaded"], true);
    assert_eq!(payload["sprite_qa"]["passed"], true);
    assert!(session.bundle.is_some());
}

#[test]
fn mcp_actor_place_and_camera_frame_object() {
    let scene_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../showcase/scenes/deepseek-whale-stage/scene.json");
    if !scene_path.exists() {
        return;
    }

    let mut session = McpSession::default();
    let load_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "tools/call",
            "params": {
                "name": "voxlet_load_scene",
                "arguments": { "path": scene_path.display().to_string() }
            }
        }),
    )
    .expect("load response");
    assert_eq!(load_resp["result"]["isError"], false);

    let rig_id = session.bundle.as_ref().unwrap().rigs[0].id.clone();

    // Reject duplicate actor_id
    let dup_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {
                "name": "voxlet_actor_place",
                "arguments": { "actor_id": "hero_sprite", "rig_id": rig_id }
            }
        }),
    )
    .expect("dup response");
    assert_eq!(dup_resp["result"]["isError"], true);

    // Reject missing rig_id
    let bad_rig_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": {
                "name": "voxlet_actor_place",
                "arguments": { "actor_id": "ghost", "rig_id": "nonexistent_rig" }
            }
        }),
    )
    .expect("bad rig response");
    assert_eq!(bad_rig_resp["result"]["isError"], true);

    // Place actor relative to hero_sprite, facing anchor, snapped to ground
    let place_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 23,
            "method": "tools/call",
            "params": {
                "name": "voxlet_actor_place",
                "arguments": {
                    "actor_id": "companion_whale",
                    "rig_id": rig_id,
                    "scale": 0.75,
                    "place_on_ground": true,
                    "relative_to": {
                        "anchor_actor_id": "hero_sprite",
                        "offset": [16.0, 0.0, 10.0],
                        "face_anchor": true
                    }
                }
            }
        }),
    )
    .expect("place response");
    assert_eq!(place_resp["result"]["isError"], false);
    let placed: Value =
        serde_json::from_str(place_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let pos = placed["position"].as_array().unwrap();
    let ground_z = session.bundle.as_ref().unwrap().environment.base_ground_z as f64;
    assert!((pos[0].as_f64().unwrap() - 16.0).abs() < 1e-3);
    assert!((pos[2].as_f64().unwrap() - ground_z).abs() < 1e-3);
    let yaw = placed["yaw_rad"].as_f64().unwrap();
    assert!((yaw.abs() - std::f64::consts::PI).abs() < 1e-3);
    assert!(placed["aabb"]["min"].as_array().is_some());
    assert!(placed["aabb"]["max"].as_array().is_some());

    // Frame only the newly placed companion actor
    let frame_one = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 24,
            "method": "tools/call",
            "params": {
                "name": "voxlet_camera_frame_object",
                "arguments": {
                    "actor_ids": ["companion_whale"],
                    "yaw_rad": 0.25,
                    "pitch_rad": 0.35,
                    "fill_ratio": 0.72
                }
            }
        }),
    )
    .expect("frame_one response");
    assert_eq!(frame_one["result"]["isError"], false);
    let f1: Value =
        serde_json::from_str(frame_one["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let target1 = f1["target"].as_array().unwrap();
    assert!((target1[0].as_f64().unwrap() - 16.0).abs() < 1.0);
    assert!((f1["yaw_rad"].as_f64().unwrap() - 0.25).abs() < 1e-4);
    let h_single = f1["ortho_height_voxels"].as_f64().unwrap();
    assert!(h_single >= 16.0);

    // Frame all actors (omitting actor_ids)
    let frame_all = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 25,
            "method": "tools/call",
            "params": {
                "name": "voxlet_camera_frame_object",
                "arguments": {}
            }
        }),
    )
    .expect("frame_all response");
    assert_eq!(frame_all["result"]["isError"], false);
    let f_all: Value =
        serde_json::from_str(frame_all["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(f_all["actor_ids"].as_array().unwrap().len(), 2);
    let target_all = f_all["target"].as_array().unwrap();
    assert!(
        target_all[0].as_f64().unwrap() > 1.0 && target_all[0].as_f64().unwrap() < 15.0,
        "union target X should be centered between hero_sprite and companion_whale: {target_all:?}"
    );

    // Unknown actor_id returns error
    let frame_bad = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 26,
            "method": "tools/call",
            "params": {
                "name": "voxlet_camera_frame_object",
                "arguments": { "actor_ids": ["no_such_actor"] }
            }
        }),
    )
    .expect("frame_bad response");
    assert_eq!(frame_bad["result"]["isError"], true);
}

#[test]
fn mcp_load_graph_update_and_validate() {
    let scene_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../showcase/scenes/deepseek-whale-stage/scene.json");
    if !scene_path.exists() {
        return;
    }

    let mut session = McpSession::default();
    let load_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "voxlet_load_scene",
                "arguments": { "path": scene_path.display().to_string() }
            }
        }),
    )
    .expect("load response");
    assert_eq!(load_resp["result"]["isError"], false);

    let res_list = handle_mcp_request(
        &mut session,
        &json!({ "jsonrpc": "2.0", "id": 11, "method": "resources/list" }),
    )
    .expect("resources/list response");
    assert_eq!(res_list["result"]["resources"][0]["uri"], SCENE_GRAPH_URI);

    let update_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "voxlet_actor_update",
                "arguments": { "actor_id": "hero_sprite", "yaw_rad": 0.45 }
            }
        }),
    )
    .expect("actor update response");
    assert_eq!(update_resp["result"]["isError"], false);

    let validate_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": {
                "name": "voxlet_validate",
                "arguments": { "strict_spatial": false }
            }
        }),
    )
    .expect("validate response");
    assert_eq!(validate_resp["result"]["isError"], false);
    let val_text = validate_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    let val_json: Value = serde_json::from_str(val_text).unwrap();
    assert_eq!(val_json["valid"], true);

    let graph_resp = handle_mcp_request(
        &mut session,
        &json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "name": "voxlet_scene_graph",
                "arguments": {}
            }
        }),
    )
    .expect("scene graph response");
    assert_eq!(graph_resp["result"]["isError"], false);
    let graph_text = graph_resp["result"]["content"][0]["text"].as_str().unwrap();
    let graph_json: Value = serde_json::from_str(graph_text).unwrap();
    assert!(graph_json["scene_graph"]["nodes"].as_array().is_some());
    assert!(graph_json["scene_graph"]["edges"].as_array().is_some());
    assert!(graph_json["camera_framing"].as_array().is_some());
    let actor_node = graph_json["scene_graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "hero_sprite")
        .expect("hero_sprite node in scene graph");
    let yaw = actor_node["yaw_rad"].as_f64().unwrap();
    assert!(
        (yaw - 0.45).abs() < 1e-4,
        "expected updated yaw 0.45, got {yaw}"
    );
}
