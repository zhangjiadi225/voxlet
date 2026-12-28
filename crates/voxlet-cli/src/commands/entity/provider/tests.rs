use super::*;

#[test]
fn model_planes_cannot_escape_or_resize_the_input() {
    let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let base = root.path();
    image::RgbaImage::new(2, 3)
        .save(base.join("mask.png"))
        .unwrap();
    assert!(plane(base, "../mask.png", [2, 3]).is_err());
    assert!(plane(base, "mask.png", [3, 2]).is_err());
    assert!(plane(base, "mask.png", [2, 3]).is_ok());
}

#[cfg(unix)]
#[test]
fn invoke_two_stages_preserves_evidence_and_does_not_publish_on_failure() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = |s: &str| root.path().join(s).to_str().unwrap().to_owned();
    let exe = path("model with spaces");
    let png = path("original.png");
    image::RgbaImage::from_pixel(2, 1, image::Rgba([255; 4]))
        .save(&png)
        .unwrap();
    let mut mask = image::RgbaImage::new(2, 1);
    mask.put_pixel(1, 0, image::Rgba([255; 4]));
    mask.save(path("mask.png")).unwrap();
    fs::write(&exe,r#"#!/bin/sh
set -eu
case "$1" in
 *segment.request.json)
   cp "$(dirname "$0")/mask.png" "$(dirname "$1")/"
   echo '{"protocol":"voxlet.planes/1","parts":[{"id":"road","role":"base","mask":"mask.png","pivot":[0,1]}]}' >"$2";;
 *inpaint.request.json)
   grep -q road "$1"
   test -f "$(dirname "$1")/segment.reply.json"
   cp "$(dirname "$1")/source.png" "$(dirname "$1")/back.png"
   echo '{"protocol":"voxlet.planes/1","fills":{"road":"back.png"}}' >"$2";;
 *) exit 1;;
esac
"#).unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let mut args = vec![
        png,
        "--provider".into(),
        exe.clone(),
        "--inpaint".into(),
        exe.clone(),
        "--id".into(),
        "stage".into(),
        "--out".into(),
        path("project"),
    ];
    let report = segment(&args).unwrap();
    assert_eq!(
        report["source_point_counts"]["road"],
        json!({"ink":1,"inferred":1})
    );
    assert_eq!(report["visual_review"], true);
    args[8] = path("bad");
    args[4] = path("missing");
    assert!(segment(&args).is_err());
    assert!(!Path::new(&args[8]).exists());
}

fn row(path: &Path, alpha: &[u8]) {
    let img = image::RgbaImage::from_fn(alpha.len() as u32, 1, |x, _| {
        image::Rgba([255, 255, 255, alpha[x as usize]])
    });
    img.save(path).unwrap();
}

#[test]
fn plans_reject_unaligned_unknown_empty_or_conflicting_masks() {
    let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let dir = root.path();
    let src = image::RgbaImage::from_pixel(3, 1, image::Rgba([255; 4]));
    row(&dir.join("known.png"), &[255, 0, 0]);
    row(&dir.join("translucent.png"), &[1, 0, 0]);
    row(&dir.join("wrong.png"), &[0, 255]);
    row(&dir.join("empty.png"), &[0; 3]);
    let run = |part: Value, id: &str, target: &str| {
        targets::prepare(
            dir,
            dir,
            &src,
            &mut [part],
            &mut BTreeMap::from([(id.into(), target.into())]),
        )
        .unwrap_err()
    };
    let wall = json!({"id":"wall","role":"background","mask":"known.png"});
    for (id, target, problem) in [
        ("other", "known.png", "unknown inpaint target"),
        ("wall", "known.png", "overlaps known pixel"),
        ("wall", "wrong.png", "expected canvas"),
        ("wall", "../known.png", "escapes media directory"),
        ("wall", "empty.png", "empty target mask"),
    ] {
        assert!(run(wall.clone(), id, target).contains(problem));
    }
    let faint = json!({"id":"wall","role":"background","image":"translucent.png"});
    assert!(run(faint, "wall", "known.png").contains("overlaps known pixel"));
}

#[test]
fn full_frame_outputs_are_clipped_to_the_selected_layer() {
    let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let dir = root.path();
    let src = image::RgbaImage::from_pixel(4, 1, image::Rgba([255; 4]));
    row(&dir.join("layer.png"), &[1, 0, 0, 0]);
    row(&dir.join("hidden.png"), &[0, 255, 255, 0]);
    let mut parts = [json!({"id":"wall","role":"background","image":"layer.png"})];
    let mut regions = BTreeMap::from([("wall".into(), "hidden.png".into())]);
    targets::prepare(dir, dir, &src, &mut parts, &mut regions).unwrap();
    let selected = storage::load_alpha8(&dir.join(parts[0]["mask"].as_str().unwrap())).unwrap();
    assert_eq!(selected.into_raw(), [255, 0, 0, 0]);
    let fill = dir.join("result.png");
    let out = dir.join("filtered.png");
    row(&fill, &[255, 140, 0, 255]);
    let mask = dir.join(&regions["wall"]);
    let counts = targets::restrict(&mask, &fill, &out).unwrap();
    assert_eq!(
        json!(counts),
        json!({"requested":2,"applied":1,"discarded":2})
    );
    let filtered = storage::load_rgba8(&out).unwrap();
    assert_eq!(
        filtered.pixels().map(|p| p[3]).collect::<Vec<_>>(),
        [0, 140, 0, 0]
    );
    row(&fill, &[255, 0, 0, 255]);
    assert!(targets::restrict(&mask, &fill, &out).is_err());
}

#[cfg(unix)]
#[test]
fn standalone_inpaint_uses_private_inputs_and_rejects_unrequested_results() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = |name: &str| root.path().join(name).to_str().unwrap().to_owned();
    row(&root.path().join("photo.png"), &[255; 3]);
    row(&root.path().join("gate.png"), &[0, 255, 0]);
    row(&root.path().join("outside.png"), &[255, 0, 255]);
    let manifest = crate::commands::schema::lookup("planes").unwrap();
    storage::write_json(&root.path().join("planes.json"), &(manifest.example)()).unwrap();
    let exe = path("inpaint");
    fs::write(
        &exe,
        r#"#!/bin/sh
set -eu
grep -q '"stage": "inpaint"' "$1"
grep -q '"targets"' "$1"
cd "$(dirname "$1")"
cp source.png response.png
cp "$(dirname "$0")/outside.png" outside.png
cp known-0.png target-0.png
cp known-1.png source.png
cp known-1.png known-0.png
cp "$(dirname "$0")/reply.json" "$2"
"#,
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let mut args = vec![
        path("photo.png"),
        "--parts".into(),
        path("planes.json"),
        "--inpaint".into(),
        exe,
        "--id".into(),
        "demo".into(),
        "--out".into(),
        path("project"),
    ];
    let reply = |fills: Value| {
        storage::write_json(
            &root.path().join("reply.json"),
            &json!({"protocol":PROTOCOL,"fills":fills}),
        )
        .unwrap()
    };
    for (fills, error) in [
        (json!({}), "missing requested fill"),
        (json!({"gate":"response.png"}), "unrequested fill"),
        (json!({"other":"response.png"}), "unknown fill part"),
        (json!({"wall":"../photo.png"}), "escapes media directory"),
        (json!({"wall":"outside.png"}), "inside the target"),
    ] {
        reply(fills);
        assert!(segment(&args).unwrap_err().contains(error));
        assert!(!Path::new(&args[8]).exists());
    }
    reply(json!({"wall":"response.png"}));
    let report = segment(&args).unwrap();
    assert_eq!(
        report["source_point_counts"],
        json!({"wall":{"ink":2,"inferred":1},"gate":{"ink":1}})
    );
    assert_eq!(
        report["inpaint_counts"]["wall"],
        json!({"requested":1,"applied":1,"discarded":2})
    );
    // Equal project revisions check the actual point colors and positions,
    // including the known source pixels the mock tried to overwrite.
    let reviewed: LayerInput = serde_json::from_value(json!({"kind":"segments","parts":[
        {"id":"wall","role":"background","image":"photo.png","mask":"outside.png","fill":"gate.png"},
        {"id":"gate","role":"door","image":"photo.png","mask":"gate.png"}
    ]})).unwrap();
    let control = reviewed
        .import("demo".into(), String::new(), |name| {
            storage::load_rgba8(&root.path().join(name)).map_err(|e| e.to_string())
        })
        .unwrap();
    assert_eq!(report["revision"], control.candidate.revision().unwrap());
    args.extend(["--provider".into(), path("inpaint")]);
    assert!(segment(&args).unwrap_err().contains("exactly one"));
}
