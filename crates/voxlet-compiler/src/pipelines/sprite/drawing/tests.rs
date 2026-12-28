use super::*;
use image::Rgba;

fn fixture() -> (ScratchDir, Value) {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let mut sheet = RgbaImage::from_fn(6, 2, |x, y| Rgba([10 + x as u8, 20 + y as u8, 30, 128]));
    sheet.put_pixel(1, 1, Rgba([11, 22, 33, 0]));
    storage::save_rgba8(&root.join("private-source.png"), &sheet).unwrap();
    let plan = super::super::regions::plan::PlanOptions {
        grid: Some([3, 1]),
        ..Default::default()
    }
    .analyze(&sheet)
    .unwrap();
    let mut mask = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 255]));
    mask.put_pixel(0, 0, Rgba([255; 4]));
    storage::save_rgba8(&root.join("mask.png"), &mask).unwrap();
    (
        tmp,
        json!({"sheet":"private-source.png","grid":[3,1],"source_id":plan.source_id,"output":"result"}),
    )
}

fn run(root: &Path, mut request: Value, task: Value) -> Result<Value, String> {
    request["task"] = task;
    serde_json::from_value::<Drawing>(request)
        .unwrap()
        .run(root)
}

#[test]
fn guide_and_repair_isolate_the_selected_occurrence() {
    let (tmp, mut req) = fixture();
    let root = tmp.path();
    let original = storage::load_rgba8(&root.join("private-source.png")).unwrap();
    let mark = json!({"slot":0,"mask":"mask.png","rgb":[255,0,1]});
    let bad = json!({"kind":"guide","cells":[1,null,2],"marks":[mark,mark]});
    assert!(run(root, req.clone(), bad).is_err());
    assert!(!root.join("result").exists());
    run(
        root,
        req.clone(),
        json!({"kind":"guide","cells":[1,null,2],"marks":[mark]}),
    )
    .unwrap();
    let guide = storage::load_rgba8(&root.join("result/guide.png")).unwrap();
    assert_eq!(guide[(0, 0)].0, [255, 0, 1, 128]);
    assert_eq!(guide[(2, 0)].0, [0; 4]);
    assert_eq!(guide[(4, 0)], original[(4, 0)]);
    let patch = RgbaImage::from_pixel(2, 2, Rgba([5, 6, 7, 80]));
    storage::save_rgba8(&root.join("patch.png"), &patch).unwrap();
    let repair = json!({"kind":"repair","cell":2,"mask":"mask.png","patch":"patch.png"});
    assert!(run(root, req.clone(), repair.clone()).is_err());
    req["output"] = json!("fixed");
    let report = run(root, req, repair).unwrap();
    assert_eq!(report["changed_pixels"], 1);
    assert_eq!(report["ignored_outside_mask"], 3);
    assert_eq!(
        storage::load_rgba8(&root.join("private-source.png")).unwrap(),
        original
    );
    let mut expected = original;
    expected.put_pixel(4, 0, patch[(0, 0)]);
    assert_eq!(
        storage::load_rgba8(&root.join("fixed/sheet.png")).unwrap(),
        expected
    );
    assert_ne!(report["source_id"], report["candidate_source_id"]);
}

#[test]
fn share_remaps_only_selected_cells_and_keeps_holds_and_events() {
    let (tmp, req) = fixture();
    let root = tmp.path();
    let task = json!({"kind":"share","clips":[
        {"action":"rest</script><img>","cells":[2,0,2],"edges_ms":[0,80,97,211],
        "events":[{"name":"tap","time_ms":80}],"anchors":{"sole":[[5,0],[0,0],[5,0]]},
        "contacts":[{"anchor":"sole","first":0,"last":1,"travel_px":[[0,0],[8,0]]}]},
        {"action":"hold","cells":[0],"looped":true,"edges_ms":[0,150]}
    ]});
    let report = run(root, req, task).unwrap();
    assert_eq!(report["unique_cells"], 2);
    assert_eq!(report["contacts"][0]["drift_px"], json!([0., 3.]));
    let out = root.join("result");
    let atlas = storage::load_rgba8(&out.join("atlas.png")).unwrap();
    assert_eq!(atlas.dimensions(), (4, 2));
    assert_eq!(atlas[(0, 0)].0, [14, 20, 30, 128]);
    assert_eq!(atlas[(3, 1)].0, [0; 4]);
    let manifest: Value = storage::read_json(&out.join("animation.json")).unwrap();
    let clips = &manifest["clips"];
    assert_eq!(clips[0]["cells"], json!([0, 1, 0]));
    assert_eq!(clips[0]["edges_ms"], json!([0, 80, 97, 211]));
    assert_eq!(clips[0]["events"][0]["time_ms"], 80);
    assert_eq!(clips[1]["cells"], json!([1]));
    assert_eq!(clips[1]["looped"], true);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    for term in [
        "private-source",
        "travel_px",
        "rest</script>",
        "{{atlas}}",
        "{{manifest}}",
    ] {
        assert!(!html.contains(term));
    }
    assert!(html.contains("data:image/png;base64,iVBOR"));
    assert!(html.contains(r"rest\u003c/script>"));
}

#[test]
fn guide_and_repair_reject_masks_that_only_round_to_white() {
    let (tmp, req) = fixture();
    let root = tmp.path();
    let mask = image::ImageBuffer::from_pixel(2, 2, Rgba([65534u16, 65534, 65534, 65535]));
    mask.save(root.join("near-white.png")).unwrap();
    for task in [
        json!({"kind":"guide","cells":[1],"marks":[{"slot":0,"mask":"near-white.png","rgb":[255,0,1]}]}),
        json!({"kind":"repair","cell":1,"mask":"near-white.png","patch":"mask.png"}),
    ] {
        let error = run(root, req.clone(), task).unwrap_err();
        assert!(error.contains("RGBA8"), "{error}");
        assert!(!root.join("result").exists());
    }
}

#[test]
fn stale_sources_invalid_masks_and_bad_clocks_publish_nothing() {
    let (tmp, req) = fixture();
    let root = tmp.path();
    let guide = json!({"kind":"guide","cells":[0]});
    for (key, value) in [
        ("source_id", "old"),
        ("output", "../outside"),
        ("sheet", "../other.png"),
    ] {
        let mut bad = req.clone();
        bad[key] = json!(value);
        assert!(run(root, bad, guide.clone()).is_err());
    }
    let gray = RgbaImage::from_pixel(2, 2, Rgba([123; 4]));
    storage::save_rgba8(&root.join("gray.png"), &gray).unwrap();
    for task in [
        json!({"kind":"guide","cells":[]}),
        json!({"kind":"guide","cells":[3]}),
        json!({"kind":"repair","cell":0,"mask":"gray.png","patch":"mask.png"}),
        json!({"kind":"repair","cell":0,"mask":"mask.png","patch":"private-source.png"}),
        json!({"kind":"share","clips":[{"action":"a","cells":[0,1],"edges_ms":[0,20,20]}]}),
        json!({"kind":"share","clips":[{"action":"a","cells":[0],"edges_ms":[0,20],"events":[{"name":"end","time_ms":20}]}]}),
        json!({"kind":"share","clips":[{"action":"a","cells":[0],"edges_ms":[0,20],"anchors":{"p":[]}}]}),
    ] {
        assert!(run(root, req.clone(), task).is_err());
    }
    assert!(!root.join("result").exists());
}
