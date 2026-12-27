use super::*;
use crate::commands::mcp::encode_base64;

fn frame(root: &Path, time: u32, red: u8) -> Value {
    let image = RgbaImage::from_pixel(16, 16, Rgba([red, 10, 20, 255]));
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(image.as_raw(), 16, 16, ExtendedColorType::Rgba8)
        .unwrap();
    let image_id = format!("{:016x}", fnv1a_64(&png));
    let path = ImageProof::file_path("asset", &image_id, None).unwrap();
    let file = root.join(&path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, png).unwrap();
    json!({"actor":"unit","rep":"side","time_ms":time,"yaw":0.3,"pitch":0.1,"actual_clip":"turn",
        "image":{"artifact":"asset","image_id":image_id,"path":path}})
}

fn attach(root: &Path, payload: &Value, args: Value) -> Result<Value, String> {
    Selection::parse(&args, "render", false)?
        .unwrap()
        .attach(root, "render", payload.clone())
}

fn metadata(reply: &Value) -> Value {
    serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()
        ["attachment"]
        .clone()
}

#[test]
fn identical_endpoints_do_not_hide_middle_frame_or_allow_stale_evidence() {
    let scratch = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    let baseline =
        json!({"revision":"a","frames":[frame(root,200,10),frame(root,300,10),frame(root,400,10)]});
    let mut candidate = baseline.clone();
    candidate["revision"] = json!("b");
    candidate["frames"][1] = frame(root, 300, 230);
    let before = attach(root, &baseline, json!({})).unwrap();
    let after = attach(root, &candidate, json!({})).unwrap();
    let sheet = metadata(&after);
    assert_eq!(sheet["kind"], "contact_sheet");
    assert_eq!(sheet["tiles"][1]["time_ms"], 300);
    assert_eq!(sheet["tiles"][1]["actual_clip"], "turn");
    assert_eq!(sheet["tiles"][1]["view_rad"], json!([0.3, 0.1]));
    assert_eq!(sheet["omitted"], 0);
    assert_ne!(before["content"][1]["data"], after["content"][1]["data"]);
    let proof = &candidate["frames"][1]["image"];
    let args = json!({"image_index":1,"expected_revision":"b","expected_artifact":"asset","expected_image_id":proof["image_id"]});
    let single = attach(root, &candidate, args.clone()).unwrap();
    assert_eq!(metadata(&single)["index"], 1);
    assert_eq!(
        single["content"][1]["data"],
        encode_base64(&read_proof(root, proof).unwrap())
    );
    for (arg, value) in [
        ("image_index", json!(3)),
        ("expected_revision", json!("c")),
        ("expected_artifact", json!("old")),
        (
            "expected_image_id",
            baseline["frames"][1]["image"]["image_id"].clone(),
        ),
    ] {
        let mut bad = args.clone();
        bad[arg] = value;
        assert!(attach(root, &candidate, bad).is_err());
    }
    std::fs::write(root.join(proof["path"].as_str().unwrap()), b"changed").unwrap();
    let partial = metadata(&attach(root, &candidate, json!({})).unwrap());
    assert_eq!(partial["missing"], 1);
    assert_eq!(partial["tiles"][1]["status"], "missing");
    assert!(attach(root, &candidate, args)
        .unwrap_err()
        .contains("missing image"));
}

#[test]
fn sample_budget_keeps_endpoints_and_original_paths_explicit() {
    let scratch = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path();
    let first = frame(root, 0, 20);
    let last = frame(root, 900, 180);
    let mut frames = vec![first.clone(); 10];
    frames[9] = last.clone();
    let payload = json!({"frames":frames});
    let sheet = metadata(&attach(root, &payload, json!({})).unwrap());
    assert_eq!(sheet["count"], 10);
    assert_eq!(sheet["omitted"], 2);
    assert_eq!(sheet["tiles"][7]["index"], 9);
    let scene = json!({"image":first["image"],"reference":last["image"]});
    for (args, expected) in [(json!({}), &first), (json!({"image_index":1}), &last)] {
        let reply = Selection::parse(&args, "scene_render", false)
            .unwrap()
            .unwrap()
            .attach(root, "scene_render", scene.clone())
            .unwrap();
        assert_eq!(metadata(&reply)["image_id"], expected["image"]["image_id"]);
    }
    for invalid in [
        json!({"image_index":-1}),
        json!({"image_index":"1"}),
        json!({"expected_image_id":null}),
    ] {
        assert!(Selection::parse(&invalid, "render", false).is_err());
    }
    assert!(Selection::parse(&json!({"image_index":1}), "", true).is_err());
}
