use super::*;
use crate::commands::TempWorkDir;
use std::fs;
use voxlet_authoring::repository::Index;

fn payload(value: Value) -> Value {
    assert_eq!(value["isError"], false, "{value}");
    serde_json::from_str(value["content"][0]["text"].as_str().unwrap()).unwrap()
}

// One triangle on one rest joint, entirely inline. No external model or GPU.
fn triangle(material: Option<&str>) -> Vec<u8> {
    let mut bin = Vec::new();
    for p in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
        bin.extend(p.to_le_bytes());
    }
    bin.extend([0u8; 12]);
    for _ in 0..3 {
        for w in [1f32, 0., 0., 0.] {
            bin.extend(w.to_le_bytes());
        }
    }
    let mut body = json!({
        "asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
        "nodes":[{"mesh":0,"skin":0},{"name":"root"}],"skins":[{"joints":[1]}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2}}]}],
        "buffers":[{"byteLength":96}],
        "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},
            {"buffer":0,"byteOffset":36,"byteLength":12},{"buffer":0,"byteOffset":48,"byteLength":48}],
        "accessors":[{"bufferView":0,"count":3,"componentType":5126,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
            {"bufferView":1,"count":3,"componentType":5121,"type":"VEC4"},
            {"bufferView":2,"count":3,"componentType":5126,"type":"VEC4"}]
    });
    if let Some(name) = material {
        body["materials"] = json!([{"name":name}]);
        body["meshes"][0]["primitives"][0]["material"] = json!(0);
    }
    let mut body = body.to_string().into_bytes();
    body.resize(body.len().next_multiple_of(4), b' ');
    let mut file = b"glTF".to_vec();
    file.extend(2u32.to_le_bytes());
    file.extend(((28 + body.len() + bin.len()) as u32).to_le_bytes());
    file.extend((body.len() as u32).to_le_bytes());
    file.extend(b"JSON");
    file.extend(body);
    file.extend((bin.len() as u32).to_le_bytes());
    file.extend(b"BIN\0");
    file.extend(bin);
    file
}

#[test]
fn inspect_then_reopen_mesh_and_preserve_prior_project() {
    let tmp = TempWorkDir::new("editable-mesh").unwrap();
    let input = tmp.0.join("flag.glb");
    let output = tmp.0.join("flag.vxc");
    let dir = tmp.0.join("source");
    fs::write(&input, triangle(None)).unwrap();
    let mut session = McpSession::default();
    let probe = json!({"input_path":input,"inspect_editable":true,"resolution":24});
    let inspected = payload(call_convert_asset(&mut session, &probe));
    assert_eq!(inspected["editable"]["editable"], true);
    assert!(inspected["editable"].get("out").is_none());
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    assert!(session.sim.is_none());
    let mut request = json!({"input_path":input,"out_vxc_path":output,"editable_out":dir,
        "resolution":24,"representation":"surfel"});
    let first = payload(call_convert_asset(&mut session, &request));
    assert!(output.is_file());
    assert_eq!(first["editable"]["out"], json!(dir));
    assert_eq!(
        first["editable"]["revision"],
        inspected["editable"]["revision"]
    );
    let reopened = Index::open(&dir)
        .unwrap()
        .current(&dir)
        .unwrap()
        .source(&dir)
        .unwrap();
    assert_eq!(first["editable"]["revision"], reopened.revision().unwrap());
    let prior = fs::read(dir.join("entity-build.json")).unwrap();
    request["out_vxc_path"] = json!(tmp.0.join("second.vxc"));
    let again = payload(call_convert_asset(&mut session, &request));
    assert_eq!(again["editable"]["existing_project_preserved"], true);
    assert_eq!(again["editable"]["same_source"], true);
    assert_eq!(again["editable"]["same_point_addresses"], true);
    assert_eq!(
        again["editable"]["existing_revision"],
        first["editable"]["revision"]
    );
    assert_eq!(prior, fs::read(dir.join("entity-build.json")).unwrap());

    // The skeleton, triangles and sampled positions can all be identical
    // while the patch and hence the address of every saved stroke changes.
    fs::write(&input, triangle(Some("canvas"))).unwrap();
    request["out_vxc_path"] = json!(tmp.0.join("third.vxc"));
    let revised = payload(call_convert_asset(&mut session, &request));
    assert_eq!(revised["editable"]["topology"]["same_topology"], true);
    assert_eq!(revised["editable"]["same_source"], false);
    assert_eq!(revised["editable"]["same_point_addresses"], false);
    assert_eq!(revised["editable"]["existing_project_preserved"], true);
    assert_eq!(prior, fs::read(dir.join("entity-build.json")).unwrap());
}

#[test]
fn static_mesh_reports_playback_only_without_creating_source_or_loading_scene() {
    let tmp = TempWorkDir::new("mesh-static").unwrap();
    let input = tmp.0.join("flag.obj");
    fs::write(&input, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    let mut session = McpSession::default();
    let dir = tmp.0.join("source");
    let out = tmp.0.join("flag.vxc");
    let mut args = json!({"input_path":input,"inspect_editable":true,"out_vxc_path":out});
    assert_eq!(call_convert_asset(&mut session, &args)["isError"], true);
    assert!(!out.exists());
    args = json!({"input_path":input,"out_vxc_path":out,"resolution":24});
    assert!(payload(call_convert_asset(&mut session, &args))
        .get("editable")
        .is_none());
    args["out_vxc_path"] = json!(tmp.0.join("next.vxc"));
    args["editable_out"] = json!(dir);
    let result = payload(call_convert_asset(&mut session, &args));
    assert_eq!(result["editable"]["reasons"][0]["kind"], "missing_joints");
    assert_eq!(result["editable"]["editable"], false);
    assert!(!dir.exists());
    assert!(session.sim.is_none());
}
