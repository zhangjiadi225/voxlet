use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use voxlet_sim::particle_rig::Rig;

use super::files::{read_rig_file, validate_frame_name};
use super::{load, parse_args, Session};

fn tiny_rig_bytes() -> Vec<u8> {
    let spec = json!({
        "asset": "0000000000000000000000000000000000000000000000000000000000000000",
        "size": [2, 2],
        "local": [0, 0, 2, 2],
        "step": 1,
        "parts": ["", "p0"],
        "channels": {"c0": [-1.0, 1.0]},
        "fields": [],
        "overlays": [],
        "presets": {},
        "visemes": {},
        "springs": []
    });
    let spec_bytes = serde_json::to_vec(&spec).unwrap();
    let mut out = Vec::new();
    out.extend_from_slice(b"VXLRIG01");
    out.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&spec_bytes);
    // 2x2 RGBA8 source pixels
    for _ in 0..4 {
        out.extend_from_slice(&[10, 20, 30, 255]);
    }
    // 2x2 u16 LE owner ids
    for _ in 0..4 {
        out.extend_from_slice(&1u16.to_le_bytes());
    }
    out
}

#[test]
fn load_decodes_valid_vxrig_file() {
    let dir = crate::commands::TempWorkDir::new("rig-live-load").unwrap();
    let path = dir.0.join("tiny.vxrig");
    fs::write(&path, tiny_rig_bytes()).unwrap();

    let rig = load(&path).unwrap();
    assert_eq!(rig.size(), [2, 2]);
}

#[test]
fn frame_name_validation_rejects_paths_and_non_png() {
    assert!(validate_frame_name("0000.png").is_ok());
    assert!(validate_frame_name("frame_01.PNG").is_ok());

    for bad in [
        "",
        ".",
        "..",
        ".png",
        "../0000.png",
        "dir/0000.png",
        "dir\\0000.png",
        "/abs.png",
        "0000.jpg",
        "0000.png\0",
        "0000\n.png",
    ] {
        assert!(
            validate_frame_name(bad).is_err(),
            "expected '{bad}' to be rejected"
        );
    }
}

#[test]
fn parse_args_handles_optional_out() {
    let parsed = parse_args(&["asset.vxrig".into()]).unwrap();
    assert_eq!(parsed.asset_path, PathBuf::from("asset.vxrig"));
    assert!(parsed.out_dir.is_none());

    let parsed = parse_args(&["--out".into(), "out_dir".into(), "asset.vxrig".into()]).unwrap();
    assert_eq!(parsed.asset_path, PathBuf::from("asset.vxrig"));
    assert_eq!(parsed.out_dir, Some(PathBuf::from("out_dir")));

    assert!(parse_args(&[]).is_err());
    assert!(parse_args(&["asset.vxrig".into(), "--out".into()]).is_err());
    assert!(parse_args(&["asset.vxrig".into(), "--unknown".into()]).is_err());
}

#[test]
fn session_handles_protocol_without_gpu_init_or_corruption() {
    let rig = Arc::new(Rig::decode(&tiny_rig_bytes()).unwrap());
    let mut session = Session::new(rig, None);

    let desc = session.handle_line(r#"{"op":"describe"}"#);
    assert_eq!(desc["ok"], json!(true));
    assert_eq!(desc["size"], json!([2, 2]));
    assert!(desc["asset"].is_string());
    assert!(desc["channels"]["c0"].is_array());
    assert!(session.output.is_none());

    let ok_direct = session.handle_line(r#"{"op":"direct","controls":{"c0":0.5}}"#);
    assert_eq!(ok_direct["ok"], json!(true));
    assert_eq!(ok_direct["controls"]["c0"], json!(0.5));

    // Invalid frame without --out must fail before mutating state.
    let bad_frame =
        session.handle_line(r#"{"op":"direct","controls":{"c0":-0.5},"frame":"0000.png"}"#);
    assert_eq!(bad_frame["ok"], json!(false));
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));

    // Invalid control must fail without mutating state or blocking subsequent requests.
    let bad_ctrl = session.handle_line(r#"{"op":"direct","controls":{"unknown":1.0}}"#);
    assert_eq!(bad_ctrl["ok"], json!(false));
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));

    // Invalid JSON does not block subsequent requests.
    let bad_json = session.handle_line("{not json");
    assert_eq!(bad_json["ok"], json!(false));

    let located = session.handle_line(r#"{"op":"locate","xy":[0,0]}"#);
    assert_eq!(located["ok"], json!(true));
    assert!(located["hit"].is_object());

    let reset = session.handle_line(r#"{"op":"reset"}"#);
    assert_eq!(reset["ok"], json!(true));
    assert_eq!(reset["controls"]["c0"], json!(0.0));
    assert!(session.output.is_none());
}

#[test]
fn read_rig_file_enforces_size_limit() {
    let dir = crate::commands::TempWorkDir::new("rig-live-size").unwrap();
    let path = dir.0.join("sample.vxrig");
    fs::write(&path, vec![0u8; 64]).unwrap();

    assert_eq!(read_rig_file(&path, 64).unwrap().len(), 64);
    assert!(read_rig_file(&path, 63).is_err());
}

#[test]
fn save_frame_overwrites_regular_and_rejects_non_regular() {
    let dir = crate::commands::TempWorkDir::new("rig-live-out").unwrap();
    let rig = Arc::new(Rig::decode(&tiny_rig_bytes()).unwrap());
    let session = Session::new(rig, Some(dir.0.clone()));

    let first = [10, 20, 30, 255].repeat(4);
    let second = [200, 150, 100, 255].repeat(4);

    session.save_frame("panel.png", first).unwrap();
    let path = dir.0.join("panel.png");
    let bytes_first = fs::read(&path).unwrap();

    // Overwriting an existing regular file must succeed atomically.
    session.save_frame("panel.png", second.clone()).unwrap();
    let bytes_second = fs::read(&path).unwrap();
    assert_ne!(bytes_first, bytes_second);

    // Directory at target path must be rejected.
    let bad_dir = dir.0.join("dir.png");
    fs::create_dir(&bad_dir).unwrap();
    assert!(session.save_frame("dir.png", second.clone()).is_err());
    assert!(bad_dir.is_dir());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = dir.0.join("outside.txt");
        fs::write(&outside, b"keep-me").unwrap();
        let link = dir.0.join("link.png");
        symlink(&outside, &link).unwrap();

        assert!(session.save_frame("link.png", second).is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"keep-me");
    }
}

#[test]
fn session_rolls_back_state_on_render_or_save_failure() {
    let dir = crate::commands::TempWorkDir::new("rig-live-rollback").unwrap();
    let rig = Arc::new(Rig::decode(&tiny_rig_bytes()).unwrap());
    let mut session = Session::new(rig, Some(dir.0.clone()));

    // Establish a known non-zero control and painted pixel state.
    assert_eq!(
        session.handle_line(r#"{"op":"pose","controls":{"c0":0.5}}"#)["ok"],
        json!(true)
    );
    assert_eq!(
        session.handle_line(
            r#"{"op":"paint","key":{"asset":"0000000000000000000000000000000000000000000000000000000000000000","element":{"kind":"pixel","x":0,"y":0}},"rgb":[100,110,120]}"#
        )["ok"],
        json!(true)
    );

    // Simulate GPU render failure: every mutating op with draw must roll back.
    session.mock_render = Some(Err("simulated gpu failure".into()));

    assert_eq!(
        session.handle_line(r#"{"op":"pose","controls":{"c0":-0.5},"draw":true}"#)["ok"],
        json!(false)
    );
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));
    assert_eq!(session.driver.values().get("c0").copied(), Some(0.5));

    assert_eq!(
        session.handle_line(r#"{"op":"step","dt":0.1,"draw":true}"#)["ok"],
        json!(false)
    );
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));
    assert_eq!(session.driver.values().get("c0").copied(), Some(0.5));

    assert_eq!(
        session.handle_line(r#"{"op":"direct","controls":{"c0":-0.25},"draw":true}"#)["ok"],
        json!(false)
    );
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));

    assert_eq!(
        session.handle_line(
            r#"{"op":"paint","key":{"asset":"0000000000000000000000000000000000000000000000000000000000000000","element":{"kind":"pixel","x":0,"y":0}},"rgb":[1,2,3],"draw":true}"#
        )["ok"],
        json!(false)
    );
    assert_eq!(&session.actor.rgba()[0..3], &[100, 110, 120]);

    assert_eq!(
        session.handle_line(r#"{"op":"reset","draw":true}"#)["ok"],
        json!(false)
    );
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));
    assert_eq!(&session.actor.rgba()[0..3], &[100, 110, 120]);

    // Simulate successful render + failing frame save (target is a directory).
    let blocked = dir.0.join("blocked.png");
    fs::create_dir(&blocked).unwrap();
    session.mock_render = Some(Ok([10, 20, 30, 255].repeat(4)));

    assert_eq!(
        session.handle_line(r#"{"op":"direct","controls":{"c0":-0.75},"frame":"blocked.png"}"#)
            ["ok"],
        json!(false)
    );
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));

    assert_eq!(
        session.handle_line(r#"{"op":"reset","frame":"blocked.png"}"#)["ok"],
        json!(false)
    );
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.5));

    // Reset with draw commits when render succeeds.
    let ok_reset = session.handle_line(r#"{"op":"reset","draw":true}"#);
    assert_eq!(ok_reset["ok"], json!(true));
    assert_eq!(ok_reset["controls"]["c0"], json!(0.0));
    assert_eq!(session.actor.controls().get("c0").copied(), Some(0.0));
    assert_eq!(&session.actor.rgba()[0..3], &[10, 20, 30]);
}
