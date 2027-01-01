//! CLI parsing and offline `.vxedit` migration tests for `voxlet rig-edit`.

use super::super::{parse_args, run};
use super::*;

fn rename_preset(mut bytes: Vec<u8>, to: &[u8; 4]) -> Vec<u8> {
    let pos = bytes.windows(4).position(|w| w == b"tilt").expect("preset");
    bytes[pos..pos + 4].copy_from_slice(to);
    bytes
}

fn session_from(dir: &Path, bytes: &[u8]) -> Session {
    let digest = format!("{:016x}", voxlet_format::fnv1a_64(bytes));
    Session::new(
        Arc::new(Rig::decode(bytes).unwrap()),
        dir.to_path_buf(),
        digest,
    )
}

fn cli_args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn run_migrate(new: &Path, out: &Path, old: &Path, src: &str, dst: &str) -> Result<(), String> {
    let (n, o, p) = (
        new.to_str().unwrap(),
        out.to_str().unwrap(),
        old.to_str().unwrap(),
    );
    run(&cli_args(&[n, "--out", o, "--migrate", p, src, dst]))
}

#[test]
fn parse_args_covers_interactive_and_migrate_errors() {
    for ok in [
        &["a.vxrig", "--out", "out"][..],
        &["-o", "out", "a.vxrig"],
        &[
            "new.vxrig",
            "--out",
            "out",
            "--migrate",
            "old.vxrig",
            "s.vxedit",
            "d.vxedit",
        ],
    ] {
        assert!(parse_args(&cli_args(ok)).is_ok(), "valid: {ok:?}");
    }
    for bad in [
        &["--out", "out"][..],
        &["new.vxrig"],
        &["new.vxrig", "--out", "a", "-o", "b"],
        &["new.vxrig", "--out", "out", "--unknown"],
        &[
            "new.vxrig",
            "--migrate",
            "old.vxrig",
            "s.vxedit",
            "d.vxedit",
        ],
        &["new.vxrig", "--out", "out", "--migrate"],
        &[
            "new.vxrig",
            "--out",
            "out",
            "--migrate",
            "old.vxrig",
            "s.vxedit",
        ],
        &[
            "new.vxrig",
            "--out",
            "out",
            "--migrate",
            "old.vxrig",
            "s.vxedit",
            "d.vxedit",
            "x",
        ],
        &[
            "new.vxrig",
            "--out",
            "out",
            "--migrate",
            "o.vxrig",
            "a.vxedit",
            "b.vxedit",
            "--migrate",
            "o.vxrig",
            "c.vxedit",
            "d.vxedit",
        ],
        &[
            "new.vxrig",
            "--out",
            "out",
            "--migrate",
            "",
            "s.vxedit",
            "d.vxedit",
        ],
    ] {
        assert!(parse_args(&cli_args(bad)).is_err(), "invalid: {bad:?}");
    }
}

#[test]
fn migrate_restores_selection_history_time_and_preserves_originals() {
    let (rigs, out) = (TempDir::new("migrate-rigs"), TempDir::new("migrate-out"));
    let old_bytes = build_fixture_rig_bytes(ASSET_A, PART_A_RGBA);
    let new_bytes = rename_preset(old_bytes.clone(), b"lean");
    let (old_rig, new_rig) = (rigs.path().join("old.vxrig"), rigs.path().join("new.vxrig"));
    fs::write(&old_rig, &old_bytes).unwrap();
    fs::write(&new_rig, &new_bytes).unwrap();

    let (key_a, key_b) = (
        pixel_key(ASSET_A, PART_A_CENTER),
        pixel_key(ASSET_A, PART_B_CENTER),
    );
    let mut old_s = make_session(out.path(), ASSET_A, PART_A_RGBA);
    old_s.handle(json!({"op": "pose", "intent": {"weights": {"tilt": 1.0}, "wind": 0.6, "transition": 1.0}})).unwrap();
    old_s.handle(json!({"op": "step", "dt": 0.25})).unwrap();
    old_s.handle(json!({"op": "apply", "base": 0, "layers": [{
        "key": key_a, "radius": 24.0,
        "color": {"rgb": [230, 70, 120], "scope": "part", "mix": 1.0, "tint": false},
        "motion": {"amplitude": [5.0, 2.0], "hz": 1.25, "phase": 15.0, "kind": "orbit", "channel": null}
    }]})).unwrap();
    old_s.handle(json!({"op": "apply", "base": 1, "layers": [color_layer(key_b, 24.0, [40, 200, 180], "part")]})).unwrap();
    old_s.handle(json!({"op": "undo", "base": 2})).unwrap();
    old_s.handle(json!({"op": "select", "key": key_a})).unwrap();
    let saved = old_s
        .handle(json!({"op": "save", "name": "src.vxedit"}))
        .unwrap();
    let src_bytes = fs::read(out.path().join("src.vxedit")).unwrap();
    let ref_step = old_s.handle(json!({"op": "step", "dt": 0.15})).unwrap();

    let mut new_s = session_from(out.path(), &new_bytes);
    assert!(new_s
        .handle(json!({"op": "load", "name": "src.vxedit", "base": 0}))
        .is_err());

    run_migrate(&new_rig, out.path(), &old_rig, "src.vxedit", "dst.vxedit").unwrap();
    assert_eq!(fs::read(out.path().join("src.vxedit")).unwrap(), src_bytes);
    assert_eq!(fs::read(&old_rig).unwrap(), old_bytes);
    assert_eq!(fs::read(&new_rig).unwrap(), new_bytes);

    let mut check_old = make_session(out.path(), ASSET_A, PART_A_RGBA);
    assert!(check_old
        .handle(json!({"op": "load", "name": "dst.vxedit", "base": 0}))
        .is_err());

    let loaded = new_s
        .handle(json!({"op": "load", "name": "dst.vxedit", "base": 0}))
        .unwrap();
    assert_eq!(
        (&loaded["can_undo"], &loaded["can_redo"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(loaded["layers"], saved["layers"]);
    assert_eq!(loaded["selection"]["key"], key_a);
    assert_eq!(loaded["selection"]["rgba"], json!([230, 70, 120, 255]));
    assert!((f64_field(&loaded, "time") - f64_field(&saved, "time")).abs() < 1e-6);
    assert!(
        (control_val(&loaded, "pose_x") - control_val(&saved, "pose_x")).abs() < 1e-5
            && (control_val(&loaded, "spring_y") - control_val(&saved, "spring_y")).abs() < 1e-5
    );

    let new_step = new_s.handle(json!({"op": "step", "dt": 0.15})).unwrap();
    assert!((f64_field(&new_step, "time") - f64_field(&ref_step, "time")).abs() < 1e-6);
    let (exp_xy, act_xy) = (selection_xy(&ref_step), selection_xy(&new_step));
    assert!((act_xy[0] - exp_xy[0]).abs() < 1e-3 && (act_xy[1] - exp_xy[1]).abs() < 1e-3);

    let redone = new_s.handle(json!({"op": "redo", "base": 1})).unwrap();
    assert_eq!(redone["can_redo"], json!(false));
    assert_eq!(redone["layers"].as_array().unwrap().len(), 2);
    let loc_b = new_s
        .handle(json!({"op": "locate", "xy": PART_B_CENTER}))
        .unwrap();
    assert_eq!(loc_b["hit"]["rgba"], json!([40, 200, 180, 255]));
}

#[test]
fn migrate_rejects_mismatch_traversal_existing_and_symlinks() {
    let root = TempDir::new("migrate-reject");
    let out = root.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let old_bytes = build_fixture_rig_bytes(ASSET_A, PART_A_RGBA);
    let (old_rig, new_rig) = (root.path().join("old.vxrig"), root.path().join("new.vxrig"));
    let (forged_old, other_asset) = (
        root.path().join("forged.vxrig"),
        root.path().join("other.vxrig"),
    );
    fs::write(&old_rig, &old_bytes).unwrap();
    fs::write(&new_rig, rename_preset(old_bytes.clone(), b"lean")).unwrap();
    fs::write(&forged_old, rename_preset(old_bytes, b"fake")).unwrap();
    fs::write(&other_asset, build_fixture_rig_bytes(ASSET_B, PART_A_RGBA)).unwrap();

    let mut old_s = make_session(&out, ASSET_A, PART_A_RGBA);
    old_s
        .handle(json!({"op": "save", "name": "src.vxedit"}))
        .unwrap();
    let src_bytes = fs::read(out.join("src.vxedit")).unwrap();
    let mut bad_proj: Value = serde_json::from_slice(&src_bytes).unwrap();
    bad_proj["digest"] = json!("0000000000000000");
    fs::write(
        out.join("bad_digest.vxedit"),
        serde_json::to_vec(&bad_proj).unwrap(),
    )
    .unwrap();
    fs::write(out.join("existing.vxedit"), b"keep").unwrap();

    let reject =
        |new: &Path, dir: &Path, old: &Path, src: &str, dst: &str, absent: Option<PathBuf>| {
            assert!(
                run_migrate(new, dir, old, src, dst).is_err(),
                "{src} -> {dst}"
            );
            if let Some(path) = absent {
                assert!(
                    fs::symlink_metadata(&path).is_err(),
                    "unexpected {}",
                    path.display()
                );
            }
        };
    for (new, old, src, dst, absent) in [
        (
            &other_asset,
            &old_rig,
            "src.vxedit",
            "cross.vxedit",
            Some(out.join("cross.vxedit")),
        ),
        (
            &new_rig,
            &forged_old,
            "src.vxedit",
            "forged.vxedit",
            Some(out.join("forged.vxedit")),
        ),
        (
            &new_rig,
            &old_rig,
            "bad_digest.vxedit",
            "bad.vxedit",
            Some(out.join("bad.vxedit")),
        ),
        (
            &new_rig,
            &old_rig,
            "../escape.vxedit",
            "esc_s.vxedit",
            Some(out.join("esc_s.vxedit")),
        ),
        (
            &new_rig,
            &old_rig,
            "src.vxedit",
            "../escape.vxedit",
            Some(root.path().join("escape.vxedit")),
        ),
        (&new_rig, &old_rig, "src.vxedit", "existing.vxedit", None),
        (&new_rig, &old_rig, "src.vxedit", "src.vxedit", None),
    ] {
        reject(new, &out, old, src, dst, absent);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let (outside, dir_link) = (
            root.path().join("outside.txt"),
            root.path().join("out_link"),
        );
        fs::write(&outside, b"keep").unwrap();
        symlink(out.join("src.vxedit"), out.join("link_src.vxedit")).unwrap();
        symlink(&outside, out.join("link_dst.vxedit")).unwrap();
        symlink(&out, &dir_link).unwrap();
        reject(
            &new_rig,
            &out,
            &old_rig,
            "link_src.vxedit",
            "from_link.vxedit",
            Some(out.join("from_link.vxedit")),
        );
        reject(
            &new_rig,
            &out,
            &old_rig,
            "src.vxedit",
            "link_dst.vxedit",
            None,
        );
        let link = dir_link.to_str().unwrap();
        for (suffix, dst) in [
            ("", "via_link.vxedit"),
            ("/", "via_link_slash.vxedit"),
            ("/.", "via_link_dot.vxedit"),
        ] {
            let link_dir = PathBuf::from(format!("{link}{suffix}"));
            reject(
                &new_rig,
                &link_dir,
                &old_rig,
                "src.vxedit",
                dst,
                Some(out.join(dst)),
            );
        }
        assert_eq!(fs::read(&outside).unwrap(), b"keep");
    }
    assert_eq!(fs::read(out.join("existing.vxedit")).unwrap(), b"keep");
    assert_eq!(fs::read(out.join("src.vxedit")).unwrap(), src_bytes);
}
