//! Protocol and session tests for `voxlet rig-edit` without GPU initialization.

mod migration;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use voxlet_sim::particle_rig::Rig;

use super::session::Session;

const CANVAS_W: u32 = 64;
const CANVAS_H: u32 = 64;
const ASSET_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ASSET_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PART_A_RGBA: [u8; 4] = [80, 120, 200, 255];
const PART_B_RGBA: [u8; 4] = [200, 160, 90, 255];
const PART_A_CENTER: [u32; 2] = [18, 32];
const PART_A_ALT: [u32; 2] = [12, 24];
const PART_B_CENTER: [u32; 2] = [46, 32];
const PART_B_ALT: [u32; 2] = [46, 42];
const MAX_PROJECT_FILE_BYTES: usize = 16 * 1024 * 1024;

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// Self-cleaning temporary directory under `std::env::temp_dir()`.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "voxlet-rig-edit-{tag}-{}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test directory");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Builds a minimal valid `.vxrig` fixture with two distinct parts, a preset, and a spring.
fn build_fixture_rig_bytes(asset: &str, part_a_rgba: [u8; 4]) -> Vec<u8> {
    let spec = json!({
        "asset": asset,
        "size": [CANVAS_W, CANVAS_H],
        "local": [8, 8, 48, 48],
        "step": 4,
        "parts": ["", "part_a", "part_b"],
        "channels": {
            "pose_x": [-1.0, 1.0],
            "spring_y": [-1.0, 1.0]
        },
        "fields": [],
        "overlays": [],
        "presets": {
            "tilt": { "pose_x": 0.8 }
        },
        "visemes": {},
        "springs": [
            {
                "channel": "spring_y",
                "omega": 8.0,
                "zeta": 0.35,
                "terms": [
                    { "source": "$wind", "order": 0, "absolute": false, "gain": 0.8 },
                    { "source": "pose_x", "order": 1, "absolute": false, "gain": 0.5 }
                ]
            }
        ]
    });
    let spec_bytes = serde_json::to_vec(&spec).expect("serialize fixture spec");
    let pixel_count = (CANVAS_W as usize) * (CANVAS_H as usize);
    let mut rgba = vec![0u8; pixel_count * 4];
    let mut owners = vec![0u16; pixel_count];

    for y in 16..48u32 {
        for x in 8..28u32 {
            let idx = (y as usize) * (CANVAS_W as usize) + (x as usize);
            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&part_a_rgba);
            owners[idx] = 1;
        }
        for x in 36..56u32 {
            let idx = (y as usize) * (CANVAS_W as usize) + (x as usize);
            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&PART_B_RGBA);
            owners[idx] = 2;
        }
    }

    let mut out = Vec::with_capacity(12 + spec_bytes.len() + rgba.len() + owners.len() * 2);
    out.extend_from_slice(b"VXLRIG01");
    out.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&spec_bytes);
    out.extend_from_slice(&rgba);
    for owner in owners {
        out.extend_from_slice(&owner.to_le_bytes());
    }
    out
}

fn make_session(dir: &Path, asset: &str, part_a_rgba: [u8; 4]) -> Session {
    let bytes = build_fixture_rig_bytes(asset, part_a_rgba);
    let digest = format!("{:016x}", voxlet_format::fnv1a_64(&bytes));
    let rig = Arc::new(Rig::decode(&bytes).expect("decode fixture rig"));
    Session::new(rig, dir.to_path_buf(), digest)
}

fn pixel_key(asset: &str, xy: [u32; 2]) -> Value {
    json!({
        "asset": asset,
        "element": {
            "kind": "pixel",
            "x": xy[0],
            "y": xy[1]
        }
    })
}

fn surface_key(asset: &str) -> Value {
    json!({
        "asset": asset,
        "element": {
            "kind": "surface",
            "patch": "p0",
            "point_id": "v0"
        }
    })
}

fn color_layer(key: Value, radius: f32, rgb: [u8; 3], scope: &str) -> Value {
    json!({
        "key": key,
        "radius": radius,
        "color": {
            "rgb": rgb,
            "scope": scope,
            "mix": 1.0,
            "tint": false
        }
    })
}

fn selection_xy(reply: &Value) -> [f64; 2] {
    let xy = reply["selection"]["projection"]["xy"]
        .as_array()
        .expect("selection.projection.xy array");
    assert_eq!(xy.len(), 2);
    [
        xy[0].as_f64().expect("projection x"),
        xy[1].as_f64().expect("projection y"),
    ]
}

fn control_val(reply: &Value, name: &str) -> f64 {
    reply["controls"][name].as_f64().expect("control value")
}

#[test]
fn describe_selection_pick_and_query_ops() {
    let dir = TempDir::new("select-query");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);

    let desc = session
        .handle(json!({"op": "describe"}))
        .expect("describe succeeds");
    assert_eq!(desc["ok"], json!(true));
    assert_eq!(desc["asset"], json!(ASSET_A));
    assert_eq!(desc["base"], json!(0));
    assert_eq!(desc["time"], json!(0.0));
    assert_eq!(desc["can_undo"], json!(false));
    assert_eq!(desc["can_redo"], json!(false));
    assert_eq!(desc["layers"], json!([]));
    assert!(desc["selection"].is_null());
    assert_eq!(desc["size"], json!([CANVAS_W, CANVAS_H]));
    assert!(desc["parts"]["part_a"].is_object());
    assert!(desc["parts"]["part_b"].is_object());
    assert_eq!(desc["channels"]["pose_x"], json!([-1.0, 1.0]));
    assert_eq!(desc["channels"]["spring_y"], json!([-1.0, 1.0]));

    // Locate and project must not alter selection or base.
    let located = session
        .handle(json!({"op": "locate", "xy": PART_A_CENTER}))
        .expect("locate succeeds");
    assert_eq!(located["ok"], json!(true));
    assert_eq!(located["base"], json!(0));
    assert!(located["selection"].is_null());
    assert_eq!(located["hit"]["rgba"], json!(PART_A_RGBA));

    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let projected = session
        .handle(json!({"op": "project", "key": key_a}))
        .expect("project succeeds");
    assert_eq!(projected["ok"], json!(true));
    assert_eq!(projected["base"], json!(0));
    assert!(projected["selection"].is_null());
    assert_eq!(projected["hit"]["visible"], json!(true));

    // Explicit select sets selection without incrementing base.
    let selected = session
        .handle(json!({"op": "select", "key": key_a}))
        .expect("select succeeds");
    assert_eq!(selected["base"], json!(0));
    assert_eq!(selected["selection"]["key"], key_a);
    assert_eq!(selected["selection"]["rgba"], json!(PART_A_RGBA));
    assert_eq!(selected["selection"]["projection"]["visible"], json!(true));

    // Pick updates selection to the picked pixel on part_b.
    let picked = session
        .handle(json!({"op": "pick", "xy": PART_B_CENTER}))
        .expect("pick succeeds");
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);
    assert_eq!(picked["base"], json!(0));
    assert_eq!(picked["selection"]["key"], key_b);
    assert_eq!(picked["selection"]["rgba"], json!(PART_B_RGBA));

    // Invalid select/pick requests must fail without clearing or changing selection.
    assert!(session
        .handle(json!({"op": "select", "key": pixel_key(ASSET_A, [0, 0])}))
        .is_err());
    assert!(session
        .handle(json!({"op": "select", "key": pixel_key(ASSET_A, [999, 999])}))
        .is_err());
    assert!(session
        .handle(json!({"op": "select", "key": pixel_key(ASSET_B, PART_A_CENTER)}))
        .is_err());
    assert!(session
        .handle(json!({"op": "select", "key": surface_key(ASSET_A)}))
        .is_err());
    assert!(session.handle(json!({"op": "pick", "xy": [0, 0]})).is_err());
    assert!(session
        .handle(json!({"op": "pick", "xy": [999, 999]}))
        .is_err());

    let after = session
        .handle(json!({"op": "state"}))
        .expect("state succeeds");
    assert_eq!(after["selection"]["key"], key_b);
    assert_eq!(after["base"], json!(0));
}

#[test]
fn apply_batch_upsert_revision_guard_remove_and_clear() {
    let dir = TempDir::new("apply-batch");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);

    // Batch apply updates both parts in one commit and selects the last updated key.
    let batch_reply = session
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [
                color_layer(key_a.clone(), 24.0, [240, 50, 90], "part"),
                {
                    "key": key_b,
                    "radius": 24.0,
                    "color": { "rgb": [20, 210, 40], "scope": "point", "mix": 1.0, "tint": false },
                    "shape": { "offset": [4.0, -2.0], "scale": [1.05, 1.0], "angle": 5.0 }
                }
            ]
        }))
        .expect("batch apply succeeds");

    assert_eq!(batch_reply["ok"], json!(true));
    assert_eq!(batch_reply["base"], json!(1));
    assert_eq!(batch_reply["can_undo"], json!(true));
    assert_eq!(batch_reply["can_redo"], json!(false));
    assert_eq!(batch_reply["layers"].as_array().unwrap().len(), 2);
    assert_eq!(batch_reply["selection"]["key"], key_b);
    assert_eq!(batch_reply["selection"]["rgba"], json!([20, 210, 40, 255]));

    // Shape offset should move the projected position of key_b away from its rest pixel.
    let moved_xy = selection_xy(&batch_reply);
    let shift = (moved_xy[0] - f64::from(PART_B_CENTER[0]))
        .hypot(moved_xy[1] - f64::from(PART_B_CENTER[1]));
    assert!(
        shift > 1.0,
        "expected shape offset to displace projected key_b, got shift {shift}"
    );

    // Part-scoped color on part_a affects other pixels in part_a, while point-scoped color on
    // part_b leaves adjacent part_b pixels untouched.
    let loc_a_alt = session
        .handle(json!({"op": "locate", "xy": PART_A_ALT}))
        .expect("locate part_a alt");
    assert_eq!(loc_a_alt["hit"]["rgba"], json!([240, 50, 90, 255]));

    let loc_b_alt = session
        .handle(json!({"op": "locate", "xy": PART_B_ALT}))
        .expect("locate part_b alt");
    assert_eq!(loc_b_alt["hit"]["rgba"], json!(PART_B_RGBA));

    // Stale or future revisions must be rejected on every revision-guarded op.
    let state_before_guard = session.handle(json!({"op": "state"})).expect("state");
    for bad_req in [
        json!({"op": "apply", "base": 0, "layers": [color_layer(key_a.clone(), 24.0, [10, 20, 30], "part")]}),
        json!({"op": "apply", "base": 99, "layers": [color_layer(key_a.clone(), 24.0, [10, 20, 30], "part")]}),
        json!({"op": "remove", "base": 0, "key": key_b}),
        json!({"op": "clear", "base": 0}),
        json!({"op": "undo", "base": 0}),
        json!({"op": "redo", "base": 0}),
        json!({"op": "load", "name": "missing.vxedit", "base": 0}),
    ] {
        assert!(
            session.handle(bad_req).is_err(),
            "stale/future base must be rejected"
        );
    }
    assert_eq!(
        session.handle(json!({"op": "state"})).expect("state"),
        state_before_guard
    );

    // Upserting an existing key replaces it in place without growing the layer count.
    let upsert_reply = session
        .handle(json!({
            "op": "apply",
            "base": 1,
            "layers": [color_layer(key_a.clone(), 24.0, [15, 30, 45], "part")]
        }))
        .expect("upsert succeeds");
    assert_eq!(upsert_reply["base"], json!(2));
    assert_eq!(upsert_reply["layers"].as_array().unwrap().len(), 2);
    assert_eq!(upsert_reply["selection"]["key"], key_a);
    assert_eq!(upsert_reply["selection"]["rgba"], json!([15, 30, 45, 255]));

    // Remove deletes an existing key and rejects removing an absent key.
    let removed = session
        .handle(json!({"op": "remove", "base": 2, "key": key_b}))
        .expect("remove existing key succeeds");
    assert_eq!(removed["base"], json!(3));
    assert_eq!(removed["layers"].as_array().unwrap().len(), 1);
    assert!(session
        .handle(json!({"op": "remove", "base": 3, "key": key_b}))
        .is_err());

    // Clear removes remaining layers and rejects clearing an already-empty stack.
    let cleared = session
        .handle(json!({"op": "clear", "base": 3}))
        .expect("clear succeeds");
    assert_eq!(cleared["base"], json!(4));
    assert_eq!(cleared["layers"], json!([]));
    assert!(session.handle(json!({"op": "clear", "base": 4})).is_err());
}

#[test]
fn rollback_preserves_state_on_invalid_requests() {
    let dir = TempDir::new("rollback");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);

    session
        .handle(json!({"op": "pose", "intent": {"controls": {"pose_x": 0.4}, "wind": 0.3}}))
        .expect("pose baseline");
    session
        .handle(json!({"op": "step", "dt": 0.1}))
        .expect("step baseline");
    session
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [color_layer(key_a.clone(), 24.0, [210, 40, 80], "part")]
        }))
        .expect("apply baseline");

    let token_before = Arc::clone(session.editor.actor().token());
    let state_before = session.handle(json!({"op": "state"})).expect("state");

    let invalid_requests = [
        // Empty layer batch.
        json!({"op": "apply", "base": 1, "layers": []}),
        // Duplicate keys in one batch.
        json!({
            "op": "apply",
            "base": 1,
            "layers": [
                color_layer(key_a.clone(), 24.0, [10, 20, 30], "part"),
                color_layer(key_a.clone(), 24.0, [40, 50, 60], "part")
            ]
        }),
        // Empty layer (all components omitted/null).
        json!({"op": "apply", "base": 1, "layers": [{"key": key_a, "radius": 24.0}]}),
        // Radius out of [12, 400].
        json!({"op": "apply", "base": 1, "layers": [color_layer(key_a.clone(), 4.0, [1, 2, 3], "part")]}),
        json!({"op": "apply", "base": 1, "layers": [color_layer(key_a.clone(), 500.0, [1, 2, 3], "part")]}),
        // Shape offset + motion amplitude exceeding radius * 0.35.
        json!({
            "op": "apply",
            "base": 1,
            "layers": [{
                "key": key_a,
                "radius": 20.0,
                "shape": {"offset": [6.0, 0.0], "scale": [1.0, 1.0], "angle": 0.0},
                "motion": {"amplitude": [3.0, 0.0], "hz": 1.0, "phase": 0.0, "kind": "sine", "channel": null}
            }]
        }),
        // Background pixel (alpha == 0, owner == 0), OOB, wrong asset, and surface key.
        json!({"op": "apply", "base": 1, "layers": [color_layer(pixel_key(ASSET_A, [0, 0]), 24.0, [1, 2, 3], "point")]}),
        json!({"op": "apply", "base": 1, "layers": [color_layer(pixel_key(ASSET_A, [999, 999]), 24.0, [1, 2, 3], "point")]}),
        json!({"op": "apply", "base": 1, "layers": [color_layer(pixel_key(ASSET_B, PART_A_CENTER), 24.0, [1, 2, 3], "point")]}),
        json!({"op": "apply", "base": 1, "layers": [color_layer(surface_key(ASSET_A), 24.0, [1, 2, 3], "point")]}),
        // Invalid pose, step, and seek values.
        json!({"op": "pose", "intent": {"controls": {"no_such_channel": 0.5}}}),
        json!({"op": "pose", "intent": {"controls": {"pose_x": 5.0}}}),
        json!({"op": "pose", "intent": {"transition": -0.5}}),
        json!({"op": "step", "dt": 0.0}),
        json!({"op": "step", "dt": -0.2}),
        json!({"op": "step", "dt": 120.0}),
        json!({"op": "seek", "time": -1.0}),
        json!({"op": "seek", "time": 2e9}),
        // Protocol framing rules: render requires frame; save forbids frame; unknown fields/ops rejected.
        json!({"op": "render"}),
        json!({"op": "save", "name": "forbidden.vxedit", "frame": "0000.png"}),
        json!({"op": "apply", "base": 1, "frame": "../escape.png", "layers": [color_layer(key_a.clone(), 24.0, [1, 2, 3], "part")]}),
        json!({"op": "state", "unexpected_field": 123}),
        json!({"op": "no_such_op"}),
    ];

    for req in invalid_requests {
        assert!(
            session.handle(req.clone()).is_err(),
            "expected invalid request to fail: {req}"
        );
    }

    assert!(Arc::ptr_eq(&token_before, session.editor.actor().token()));
    assert_eq!(
        session.handle(json!({"op": "state"})).expect("state"),
        state_before
    );
}

#[test]
fn step_seek_and_motion_clock_separation() {
    let dir = TempDir::new("step-seek");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);

    let applied = session
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [{
                "key": key_a,
                "radius": 24.0,
                "motion": {
                    "amplitude": [6.0, 0.0],
                    "hz": 1.0,
                    "phase": 0.0,
                    "kind": "sine",
                    "channel": null
                }
            }]
        }))
        .expect("apply motion layer");
    assert_eq!(applied["base"], json!(1));
    let xy_t0 = selection_xy(&applied);

    // Pose starts a smoothstep transition and wind without advancing time or base.
    let posed = session
        .handle(json!({
            "op": "pose",
            "intent": {
                "weights": { "tilt": 1.0 },
                "wind": 0.5,
                "transition": 1.0
            }
        }))
        .expect("pose transition");
    assert_eq!(posed["base"], json!(1));
    assert_eq!(posed["time"], json!(0.0));
    assert!(control_val(&posed, "pose_x").abs() < 1e-6);

    // Step advances both driver dynamics/transition and procedural time.
    let stepped = session
        .handle(json!({"op": "step", "dt": 0.25}))
        .expect("step forward");
    assert_eq!(stepped["base"], json!(1));
    assert!((stepped["time"].as_f64().unwrap() - 0.25).abs() < 1e-6);
    assert!(control_val(&stepped, "pose_x") > 0.0);
    assert!(control_val(&stepped, "spring_y").abs() > 0.0);
    let controls_after_step = stepped["controls"].clone();
    let xy_quarter = selection_xy(&stepped);
    assert!(
        (xy_quarter[0] - xy_t0[0]).abs() > 1.0,
        "expected sine motion at t=0.25 to displace key_a: t0={xy_t0:?}, t0.25={xy_quarter:?}"
    );

    // Seek updates only the absolute procedural clock, leaving controls unchanged.
    let sought_zero = session
        .handle(json!({"op": "seek", "time": 0.0}))
        .expect("seek to 0");
    assert_eq!(sought_zero["base"], json!(1));
    assert_eq!(sought_zero["time"], json!(0.0));
    assert_eq!(sought_zero["controls"], controls_after_step);
    let xy_back_zero = selection_xy(&sought_zero);
    assert!((xy_back_zero[0] - xy_t0[0]).abs() < 1e-3);
    assert!((xy_back_zero[1] - xy_t0[1]).abs() < 1e-3);

    // Full period (1.0s at 1.0 Hz) returns to the t=0 displacement while keeping controls intact.
    let sought_period = session
        .handle(json!({"op": "seek", "time": 1.0}))
        .expect("seek to 1.0");
    assert_eq!(sought_period["controls"], controls_after_step);
    let xy_period = selection_xy(&sought_period);
    assert!((xy_period[0] - xy_t0[0]).abs() < 1e-3);
    assert!((xy_period[1] - xy_t0[1]).abs() < 1e-3);
}

#[test]
fn history_undo_redo_and_branch_drop() {
    let dir = TempDir::new("history");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);

    session
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [color_layer(key_a.clone(), 24.0, [250, 40, 60], "part")]
        }))
        .expect("commit 1");
    session
        .handle(json!({
            "op": "apply",
            "base": 1,
            "layers": [color_layer(key_b.clone(), 24.0, [30, 220, 90], "part")]
        }))
        .expect("commit 2");

    // Select key_a explicitly; undo/redo must preserve current selection.
    session
        .handle(json!({"op": "select", "key": key_a}))
        .expect("select key_a");

    let undo1 = session
        .handle(json!({"op": "undo", "base": 2}))
        .expect("undo commit 2");
    assert_eq!(undo1["base"], json!(3));
    assert_eq!(undo1["layers"].as_array().unwrap().len(), 1);
    assert_eq!(undo1["can_undo"], json!(true));
    assert_eq!(undo1["can_redo"], json!(true));
    assert_eq!(undo1["selection"]["key"], key_a);
    assert_eq!(undo1["selection"]["rgba"], json!([250, 40, 60, 255]));

    let undo2 = session
        .handle(json!({"op": "undo", "base": 3}))
        .expect("undo commit 1");
    assert_eq!(undo2["base"], json!(4));
    assert_eq!(undo2["layers"], json!([]));
    assert_eq!(undo2["can_undo"], json!(false));
    assert_eq!(undo2["can_redo"], json!(true));
    assert_eq!(undo2["selection"]["key"], key_a);
    assert_eq!(undo2["selection"]["rgba"], json!(PART_A_RGBA));

    // Cannot undo past the empty initial state.
    assert!(session.handle(json!({"op": "undo", "base": 4})).is_err());

    let redo1 = session
        .handle(json!({"op": "redo", "base": 4}))
        .expect("redo commit 1");
    assert_eq!(redo1["base"], json!(5));
    assert_eq!(redo1["layers"].as_array().unwrap().len(), 1);
    assert_eq!(redo1["can_undo"], json!(true));
    assert_eq!(redo1["can_redo"], json!(true));
    assert_eq!(redo1["selection"]["key"], key_a);
    assert_eq!(redo1["selection"]["rgba"], json!([250, 40, 60, 255]));

    // Committing a new edit while redo is available drops the redo branch.
    let branched = session
        .handle(json!({
            "op": "apply",
            "base": 5,
            "layers": [color_layer(key_b, 24.0, [90, 90, 240], "part")]
        }))
        .expect("branch commit");
    assert_eq!(branched["base"], json!(6));
    assert_eq!(branched["can_undo"], json!(true));
    assert_eq!(branched["can_redo"], json!(false));
    assert!(session.handle(json!({"op": "redo", "base": 6})).is_err());
}

#[test]
fn save_load_across_sessions_restores_redo_and_continues_animation() {
    let dir = TempDir::new("save-load");
    let mut session_a = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);

    // Put driver into mid-transition with active wind-driven spring dynamics.
    session_a
        .handle(json!({
            "op": "pose",
            "intent": {
                "weights": { "tilt": 1.0 },
                "wind": 0.6,
                "transition": 1.0
            }
        }))
        .expect("start pose transition");
    session_a
        .handle(json!({"op": "step", "dt": 0.2}))
        .expect("step 1");
    session_a
        .handle(json!({"op": "step", "dt": 0.1}))
        .expect("step 2");

    // Build two commits and undo once so both undo and redo stacks are non-empty.
    session_a
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [{
                "key": key_a,
                "radius": 24.0,
                "color": { "rgb": [230, 70, 120], "scope": "part", "mix": 1.0, "tint": false },
                "motion": { "amplitude": [5.0, 2.0], "hz": 1.25, "phase": 15.0, "kind": "orbit", "channel": null }
            }]
        }))
        .expect("commit 1");
    session_a
        .handle(json!({
            "op": "apply",
            "base": 1,
            "layers": [color_layer(key_b.clone(), 24.0, [40, 200, 180], "part")]
        }))
        .expect("commit 2");
    session_a
        .handle(json!({"op": "undo", "base": 2}))
        .expect("undo before save");
    session_a
        .handle(json!({"op": "select", "key": key_a}))
        .expect("select key_a before save");

    let saved = session_a
        .handle(json!({"op": "save", "name": "checkpoint.vxedit"}))
        .expect("save project");
    assert_eq!(saved["base"], json!(3));
    assert!(dir.path().join("checkpoint.vxedit").is_file());

    // Advance session_a to establish reference continuation for driver + procedural motion.
    let a_step1 = session_a
        .handle(json!({"op": "step", "dt": 0.15}))
        .expect("session_a continue 1");
    let a_step2 = session_a
        .handle(json!({"op": "step", "dt": 0.2}))
        .expect("session_a continue 2");

    // Load the saved project into a brand-new session.
    let mut session_b = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let token_b = Arc::clone(session_b.editor.actor().token());

    let loaded = session_b
        .handle(json!({"op": "load", "name": "checkpoint.vxedit", "base": 0}))
        .expect("load project in fresh session");
    assert!(Arc::ptr_eq(&token_b, session_b.editor.actor().token()));
    assert_eq!(loaded["base"], json!(1));
    assert_eq!(loaded["can_undo"], json!(true));
    assert_eq!(loaded["can_redo"], json!(true));
    assert_eq!(loaded["layers"], saved["layers"]);
    assert_eq!(loaded["selection"]["key"], key_a);
    assert_eq!(loaded["selection"]["rgba"], json!([230, 70, 120, 255]));
    assert!((loaded["time"].as_f64().unwrap() - saved["time"].as_f64().unwrap()).abs() < 1e-6);
    assert!((control_val(&loaded, "pose_x") - control_val(&saved, "pose_x")).abs() < 1e-5);
    assert!((control_val(&loaded, "spring_y") - control_val(&saved, "spring_y")).abs() < 1e-5);

    // Stepping session_b must continue the exact same transition, spring, and orbital motion.
    let b_step1 = session_b
        .handle(json!({"op": "step", "dt": 0.15}))
        .expect("session_b continue 1");
    let b_step2 = session_b
        .handle(json!({"op": "step", "dt": 0.2}))
        .expect("session_b continue 2");

    for (expected, actual) in [(&a_step1, &b_step1), (&a_step2, &b_step2)] {
        assert!(
            (actual["time"].as_f64().unwrap() - expected["time"].as_f64().unwrap()).abs() < 1e-6
        );
        assert!((control_val(actual, "pose_x") - control_val(expected, "pose_x")).abs() < 1e-5);
        assert!((control_val(actual, "spring_y") - control_val(expected, "spring_y")).abs() < 1e-5);
        let exp_xy = selection_xy(expected);
        let act_xy = selection_xy(actual);
        assert!((act_xy[0] - exp_xy[0]).abs() < 1e-3);
        assert!((act_xy[1] - exp_xy[1]).abs() < 1e-3);
    }

    // Restored redo branch must replay commit 2.
    let redone = session_b
        .handle(json!({"op": "redo", "base": 1}))
        .expect("redo after load");
    assert_eq!(redone["base"], json!(2));
    assert_eq!(redone["can_redo"], json!(false));
    assert_eq!(redone["layers"].as_array().unwrap().len(), 2);
    let loc_b = session_b
        .handle(json!({"op": "locate", "xy": PART_B_CENTER}))
        .expect("locate part_b after redo");
    assert_eq!(loc_b["hit"]["rgba"], json!([40, 200, 180, 255]));

    // Loading again increments base monotonically rather than resetting it.
    let reloaded = session_b
        .handle(json!({"op": "load", "name": "checkpoint.vxedit", "base": 2}))
        .expect("reload project");
    assert_eq!(reloaded["base"], json!(3));
    assert_eq!(reloaded["can_redo"], json!(true));
}

#[test]
fn load_rejects_corrupt_cross_asset_digest_mismatch_and_oversized_without_mutation() {
    let dir = TempDir::new("load-errors");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);

    // Create non-trivial state with active pose, clock, undo, and redo.
    session
        .handle(json!({"op": "pose", "intent": {"controls": {"pose_x": 0.35}, "wind": 0.2}}))
        .expect("pose");
    session
        .handle(json!({"op": "step", "dt": 0.1}))
        .expect("step");
    session
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [color_layer(key_a.clone(), 24.0, [190, 55, 75], "part")]
        }))
        .expect("commit 1");
    session
        .handle(json!({
            "op": "apply",
            "base": 1,
            "layers": [color_layer(key_b, 24.0, [55, 190, 75], "part")]
        }))
        .expect("commit 2");
    session
        .handle(json!({"op": "undo", "base": 2}))
        .expect("undo");
    session
        .handle(json!({"op": "select", "key": key_a}))
        .expect("select");
    session
        .handle(json!({"op": "save", "name": "valid.vxedit"}))
        .expect("save valid baseline");

    // 1. Corrupt non-JSON file.
    fs::write(dir.path().join("corrupt.vxedit"), b"{not valid json").expect("write corrupt");

    // 2. Truncated valid project file.
    let valid_bytes = fs::read(dir.path().join("valid.vxedit")).expect("read valid project");
    fs::write(
        dir.path().join("truncated.vxedit"),
        &valid_bytes[..valid_bytes.len() / 2],
    )
    .expect("write truncated");

    // 3. Valid project saved for a different asset ID.
    let mut other_asset = make_session(dir.path(), ASSET_B, PART_A_RGBA);
    other_asset
        .handle(json!({"op": "save", "name": "other_asset.vxedit"}))
        .expect("save other asset");

    // 4. Valid project saved for the same asset ID but different rig bytes (digest mismatch).
    let mut diff_digest = make_session(dir.path(), ASSET_A, [81, 120, 200, 255]);
    diff_digest
        .handle(json!({"op": "save", "name": "diff_digest.vxedit"}))
        .expect("save diff digest");

    // 5. Oversized file (> 16 MiB).
    fs::write(
        dir.path().join("oversized.vxedit"),
        vec![b' '; MAX_PROJECT_FILE_BYTES + 1],
    )
    .expect("write oversized");

    let state_before = session
        .handle(json!({"op": "state"}))
        .expect("state before");
    let token_before = Arc::clone(session.editor.actor().token());

    for bad_name in [
        "missing.vxedit",
        "corrupt.vxedit",
        "truncated.vxedit",
        "other_asset.vxedit",
        "diff_digest.vxedit",
        "oversized.vxedit",
    ] {
        assert!(
            session
                .handle(json!({"op": "load", "name": bad_name, "base": 3}))
                .is_err(),
            "expected load of '{bad_name}' to fail"
        );
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let target = dir.path().join("valid.vxedit");
        let link = dir.path().join("link.vxedit");
        symlink(&target, &link).expect("create symlink");

        assert!(session
            .handle(json!({"op": "load", "name": "link.vxedit", "base": 3}))
            .is_err());
        assert!(session
            .handle(json!({"op": "save", "name": "link.vxedit"}))
            .is_err());
        assert_eq!(fs::read(&target).expect("read symlink target"), valid_bytes);
    }

    // All rejected loads must leave session state, actor token, and redo branch intact.
    assert!(Arc::ptr_eq(&token_before, session.editor.actor().token()));
    assert_eq!(
        session.handle(json!({"op": "state"})).expect("state after"),
        state_before
    );

    let redone = session
        .handle(json!({"op": "redo", "base": 3}))
        .expect("redo still works after failed loads");
    assert_eq!(redone["base"], json!(4));
    assert_eq!(redone["layers"].as_array().unwrap().len(), 2);
}

#[test]
fn rejects_illegal_project_and_frame_paths() {
    let dir = TempDir::new("illegal-paths");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);

    let too_long = format!("{}.vxedit", "a".repeat(74));
    let exact_limit = format!("{}.vxedit", "a".repeat(73));
    assert_eq!(too_long.len(), 81);
    assert_eq!(exact_limit.len(), 80);

    let bad_project_names = [
        "",
        ".vxedit",
        "../escape.vxedit",
        "sub/file.vxedit",
        "sub\\file.vxedit",
        "/abs.vxedit",
        "file.json",
        "file.vxedit.bak",
        "bad space.vxedit",
        "bad.dot.vxedit",
        "bad\0name.vxedit",
        "bad\nname.vxedit",
        too_long.as_str(),
    ];

    for name in bad_project_names {
        assert!(
            session.handle(json!({"op": "save", "name": name})).is_err(),
            "expected save to reject '{name}'"
        );
        assert!(
            session
                .handle(json!({"op": "load", "name": name, "base": 0}))
                .is_err(),
            "expected load to reject '{name}'"
        );
    }

    // Exact 80-byte safe basename must be accepted for save and load.
    session
        .handle(json!({"op": "save", "name": exact_limit}))
        .expect("80-char safe project name saves");
    let loaded = session
        .handle(json!({"op": "load", "name": exact_limit, "base": 0}))
        .expect("80-char safe project name loads");
    assert_eq!(loaded["base"], json!(1));

    // Illegal frame names must be rejected before mutating state or initializing GPU.
    let bad_frame_names = [
        "",
        ".png",
        "../out.png",
        "sub/out.png",
        "sub\\out.png",
        "/abs.png",
        "out.jpg",
        "out\0.png",
        "out\n.png",
    ];
    for frame in bad_frame_names {
        assert!(
            session
                .handle(json!({"op": "state", "frame": frame}))
                .is_err(),
            "expected state to reject frame '{frame}'"
        );
        assert!(
            session
                .handle(json!({
                    "op": "apply",
                    "base": 1,
                    "frame": frame,
                    "layers": [color_layer(key_a.clone(), 24.0, [10, 20, 30], "part")]
                }))
                .is_err(),
            "expected apply to reject frame '{frame}'"
        );
    }

    let state = session.handle(json!({"op": "state"})).expect("state");
    assert_eq!(state["base"], json!(1));
    assert_eq!(state["layers"], json!([]));
}

/// Builds a `.vxrig` fixture with blink channels, multiple presets, and a wind-driven spring.
fn build_adjust_fixture_rig_bytes(asset: &str, part_a_rgba: [u8; 4]) -> Vec<u8> {
    let spec = json!({
        "asset": asset,
        "size": [CANVAS_W, CANVAS_H],
        "local": [8, 8, 48, 48],
        "step": 4,
        "parts": ["", "part_a", "part_b"],
        "channels": {
            "pose_x": [-1.0, 1.0],
            "spring_y": [-1.0, 1.0],
            "blink_l": [0.0, 1.0],
            "blink_r": [0.0, 1.0]
        },
        "fields": [],
        "overlays": [],
        "presets": {
            "tilt": { "pose_x": 0.8 },
            "squint": { "pose_x": 0.4, "blink_l": 0.3, "blink_r": 0.3 }
        },
        "visemes": {},
        "springs": [
            {
                "channel": "spring_y",
                "omega": 8.0,
                "zeta": 0.35,
                "terms": [
                    { "source": "$wind", "order": 0, "absolute": false, "gain": 0.8 },
                    { "source": "pose_x", "order": 1, "absolute": false, "gain": 0.5 }
                ]
            }
        ]
    });
    let spec_bytes = serde_json::to_vec(&spec).expect("serialize adjust fixture spec");
    let pixel_count = (CANVAS_W as usize) * (CANVAS_H as usize);
    let mut rgba = vec![0u8; pixel_count * 4];
    let mut owners = vec![0u16; pixel_count];

    for y in 16..48u32 {
        for x in 8..28u32 {
            let idx = (y as usize) * (CANVAS_W as usize) + (x as usize);
            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&part_a_rgba);
            owners[idx] = 1;
        }
        for x in 36..56u32 {
            let idx = (y as usize) * (CANVAS_W as usize) + (x as usize);
            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&PART_B_RGBA);
            owners[idx] = 2;
        }
    }

    let mut out = Vec::with_capacity(12 + spec_bytes.len() + rgba.len() + owners.len() * 2);
    out.extend_from_slice(b"VXLRIG01");
    out.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&spec_bytes);
    out.extend_from_slice(&rgba);
    for owner in owners {
        out.extend_from_slice(&owner.to_le_bytes());
    }
    out
}

fn make_adjust_session(dir: &Path, asset: &str, part_a_rgba: [u8; 4]) -> Session {
    let bytes = build_adjust_fixture_rig_bytes(asset, part_a_rgba);
    let digest = format!("{:016x}", voxlet_format::fnv1a_64(&bytes));
    let rig = Arc::new(Rig::decode(&bytes).expect("decode adjust fixture rig"));
    Session::new(rig, dir.to_path_buf(), digest)
}

fn f64_field(reply: &Value, key: &str) -> f64 {
    reply[key].as_f64().expect("numeric reply field")
}

#[test]
fn adjust_persists_wind_and_blink_without_disrupting_pose_or_transition() {
    let dir = TempDir::new("adjust-wind-blink");
    let mut session = make_adjust_session(dir.path(), ASSET_A, PART_A_RGBA);

    let desc = session
        .handle(json!({"op": "describe"}))
        .expect("describe succeeds");
    assert!(f64_field(&desc, "wind").abs() < 1e-6);
    assert!(f64_field(&desc, "blink").abs() < 1e-6);
    assert_eq!(desc["mood"], json!(""));
    assert_eq!(desc["presets"], json!(["squint", "tilt"]));

    // Start a smoothstep transition to the "tilt" preset without wind.
    let posed = session
        .handle(json!({
            "op": "pose",
            "intent": {
                "weights": { "tilt": 1.0 },
                "transition": 1.0
            }
        }))
        .expect("pose transition");
    assert_eq!(posed["mood"], json!("tilt"));
    assert!(f64_field(&posed, "wind").abs() < 1e-6);
    assert!(f64_field(&posed, "blink").abs() < 1e-6);

    let step1 = session
        .handle(json!({"op": "step", "dt": 0.25}))
        .expect("step 1");
    let pose_x_t1 = control_val(&step1, "pose_x");
    assert!(pose_x_t1 > 0.0 && pose_x_t1 < 0.8);

    // Adjusting wind preserves current pose, active transition, time, and mood.
    let adj_wind = session
        .handle(json!({"op": "adjust", "wind": 0.65}))
        .expect("adjust wind");
    assert_eq!(adj_wind["base"], json!(0));
    assert!((f64_field(&adj_wind, "time") - 0.25).abs() < 1e-6);
    assert!((f64_field(&adj_wind, "wind") - 0.65).abs() < 1e-6);
    assert!(f64_field(&adj_wind, "blink").abs() < 1e-6);
    assert_eq!(adj_wind["mood"], json!("tilt"));
    assert!((control_val(&adj_wind, "pose_x") - pose_x_t1).abs() < 1e-6);

    // Wind persists across subsequent steps while the pose transition continues.
    let step2 = session
        .handle(json!({"op": "step", "dt": 0.25}))
        .expect("step 2");
    let pose_x_t2 = control_val(&step2, "pose_x");
    assert!((f64_field(&step2, "wind") - 0.65).abs() < 1e-6);
    assert_eq!(step2["mood"], json!("tilt"));
    assert!(pose_x_t2 > pose_x_t1);
    assert!(control_val(&step2, "spring_y").abs() > 0.0);

    let step3 = session
        .handle(json!({"op": "step", "dt": 0.25}))
        .expect("step 3");
    assert!((f64_field(&step3, "wind") - 0.65).abs() < 1e-6);
    assert!(control_val(&step3, "pose_x") > pose_x_t2);

    // Switch to "squint" (non-zero baseline blink_l/r) and verify temporary blink override.
    let squint = session
        .handle(json!({
            "op": "pose",
            "intent": { "weights": { "squint": 1.0 } }
        }))
        .expect("pose squint");
    assert_eq!(squint["mood"], json!("squint"));
    assert!(f64_field(&squint, "blink").abs() < 1e-6);
    assert!((control_val(&squint, "blink_l") - 0.3).abs() < 1e-6);
    assert!((control_val(&squint, "blink_r") - 0.3).abs() < 1e-6);

    let blink_on = session
        .handle(json!({"op": "adjust", "blink": 1.0}))
        .expect("adjust blink on");
    assert!((f64_field(&blink_on, "blink") - 1.0).abs() < 1e-6);
    assert!((control_val(&blink_on, "blink_l") - 1.0).abs() < 1e-6);
    assert!((control_val(&blink_on, "blink_r") - 1.0).abs() < 1e-6);
    assert!((control_val(&blink_on, "pose_x") - 0.4).abs() < 1e-6);
    assert_eq!(blink_on["mood"], json!("squint"));

    // Stepping keeps the blink override active.
    let blink_step = session
        .handle(json!({"op": "step", "dt": 0.1}))
        .expect("step while blinking");
    assert!((f64_field(&blink_step, "blink") - 1.0).abs() < 1e-6);
    assert!((control_val(&blink_step, "blink_l") - 1.0).abs() < 1e-6);
    assert!((control_val(&blink_step, "blink_r") - 1.0).abs() < 1e-6);
    assert_eq!(blink_step["mood"], json!("squint"));

    // Adjusting wind while blinking keeps blink intact.
    let wind_while_blink = session
        .handle(json!({"op": "adjust", "wind": -0.5}))
        .expect("adjust wind while blinking");
    assert!((f64_field(&wind_while_blink, "wind") - (-0.5)).abs() < 1e-6);
    assert!((f64_field(&wind_while_blink, "blink") - 1.0).abs() < 1e-6);
    assert!((control_val(&wind_while_blink, "blink_l") - 1.0).abs() < 1e-6);
    assert!((control_val(&wind_while_blink, "blink_r") - 1.0).abs() < 1e-6);

    // Releasing blink (0.0) restores underlying pose blink_l/r while keeping wind and mood.
    let blink_off = session
        .handle(json!({"op": "adjust", "blink": 0.0}))
        .expect("release blink");
    assert!(f64_field(&blink_off, "blink").abs() < 1e-6);
    assert!((f64_field(&blink_off, "wind") - (-0.5)).abs() < 1e-6);
    assert!((control_val(&blink_off, "blink_l") - 0.3).abs() < 1e-6);
    assert!((control_val(&blink_off, "blink_r") - 0.3).abs() < 1e-6);
    assert_eq!(blink_off["mood"], json!("squint"));

    // Combined wind + blink adjust updates both fields together.
    let combined = session
        .handle(json!({"op": "adjust", "wind": 0.4, "blink": 0.8}))
        .expect("combined adjust");
    assert!((f64_field(&combined, "wind") - 0.4).abs() < 1e-6);
    assert!((f64_field(&combined, "blink") - 0.8).abs() < 1e-6);
    assert!((control_val(&combined, "blink_l") - 0.8).abs() < 1e-6);
    assert!((control_val(&combined, "blink_r") - 0.8).abs() < 1e-6);
    assert_eq!(combined["mood"], json!("squint"));

    // Mixed non-preset pose reports null mood; neutral all-zero pose reports "".
    let mixed = session
        .handle(json!({"op": "pose", "intent": {"controls": {"pose_x": 0.25}}}))
        .expect("mixed pose");
    assert!(mixed["mood"].is_null());

    let neutral = session
        .handle(json!({"op": "pose", "intent": {}}))
        .expect("neutral pose");
    assert_eq!(neutral["mood"], json!(""));
}

#[test]
fn adjust_failure_is_atomic_and_playback_continues() {
    let dir = TempDir::new("adjust-atomic");
    let mut session = make_adjust_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);

    session
        .handle(json!({
            "op": "pose",
            "intent": { "weights": { "tilt": 1.0 }, "transition": 1.0 }
        }))
        .expect("start pose transition");
    session
        .handle(json!({"op": "step", "dt": 0.2}))
        .expect("step baseline");
    session
        .handle(json!({"op": "adjust", "wind": 0.5, "blink": 0.75}))
        .expect("adjust baseline");
    session
        .handle(json!({"op": "select", "key": key_a}))
        .expect("select key_a");

    let token_before = Arc::clone(session.editor.actor().token());
    let state_before = session.handle(json!({"op": "state"})).expect("state");
    let pose_x_before = control_val(&state_before, "pose_x");

    let invalid_adjusts = [
        json!({"op": "adjust", "wind": 1.5}),
        json!({"op": "adjust", "wind": -1.5}),
        json!({"op": "adjust", "blink": -0.1}),
        json!({"op": "adjust", "blink": 1.5}),
        // Partial validity must fail atomically without mutating the valid field.
        json!({"op": "adjust", "wind": -0.8, "blink": 2.0}),
        json!({"op": "adjust", "wind": 2.0, "blink": 0.2}),
        // Protocol framing errors on adjust.
        json!({"op": "adjust", "wind": 0.2, "base": 0}),
        json!({"op": "adjust", "wind": 0.2, "extra": true}),
        json!({"op": "adjust", "wind": 0.2, "frame": "../escape.png"}),
    ];

    for req in invalid_adjusts {
        assert!(
            session.handle(req.clone()).is_err(),
            "expected invalid adjust to fail: {req}"
        );
    }

    assert!(Arc::ptr_eq(&token_before, session.editor.actor().token()));
    assert_eq!(
        session.handle(json!({"op": "state"})).expect("state after"),
        state_before
    );

    // Playback continues seamlessly after failed adjust requests.
    let continued = session
        .handle(json!({"op": "step", "dt": 0.15}))
        .expect("step after failed adjust");
    assert!((f64_field(&continued, "time") - 0.35).abs() < 1e-6);
    assert!((f64_field(&continued, "wind") - 0.5).abs() < 1e-6);
    assert!((f64_field(&continued, "blink") - 0.75).abs() < 1e-6);
    assert!((control_val(&continued, "blink_l") - 0.75).abs() < 1e-6);
    assert!((control_val(&continued, "blink_r") - 0.75).abs() < 1e-6);
    assert!(control_val(&continued, "pose_x") > pose_x_before);
    assert_eq!(continued["mood"], json!("tilt"));
    assert_eq!(continued["selection"]["key"], key_a);
}

#[test]
fn pick_frame_rejects_invalid_and_expired_without_gpu() {
    let dir = TempDir::new("pick-frame-no-gpu");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);

    session
        .handle(json!({
            "op": "pose",
            "intent": { "weights": { "tilt": 1.0 }, "wind": 0.4, "transition": 1.0 }
        }))
        .expect("pose baseline");
    session
        .handle(json!({"op": "step", "dt": 0.2}))
        .expect("step baseline");
    session
        .handle(json!({"op": "select", "key": key_a}))
        .expect("select key_a");

    let token_before = Arc::clone(session.editor.actor().token());
    let state_before = session.handle(json!({"op": "state"})).expect("state");
    assert!(state_before["render_id"].is_null());

    let invalid_pick_frames = [
        // Non-positive or unrendered/expired frame IDs.
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": 0}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": 1}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": 42}),
        json!({"op": "pick_frame", "xy": [999, 999], "render_id": 1}),
        // Malformed protocol envelopes for pick_frame.
        json!({"op": "pick_frame", "xy": PART_A_CENTER}),
        json!({"op": "pick_frame", "render_id": 1}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": 1, "base": 0}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": -1}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": 1.5}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": "1"}),
        json!({"op": "pick_frame", "xy": PART_A_CENTER, "render_id": 1, "extra": true}),
    ];

    for req in invalid_pick_frames {
        assert!(
            session.handle(req.clone()).is_err(),
            "expected invalid pick_frame to fail: {req}"
        );
    }

    assert!(Arc::ptr_eq(&token_before, session.editor.actor().token()));
    assert_eq!(
        session.handle(json!({"op": "state"})).expect("state after"),
        state_before
    );

    // Legacy pick and playback continue to work normally after rejected pick_frame calls.
    let legacy_pick = session
        .handle(json!({"op": "pick", "xy": PART_B_CENTER}))
        .expect("legacy pick succeeds");
    assert_eq!(legacy_pick["selection"]["key"], key_b);

    let stepped = session
        .handle(json!({"op": "step", "dt": 0.1}))
        .expect("step after pick_frame failures");
    assert!((f64_field(&stepped, "time") - 0.3).abs() < 1e-6);
    assert_eq!(stepped["selection"]["key"], key_b);
}

#[test]
fn pick_frame_resolves_historical_frame_address_when_gpu_available() {
    if voxlet_gpu::VoxletGpuRenderer::new_headless(1).is_err() {
        return;
    }

    let dir = TempDir::new("pick-frame-gpu");
    let mut session = make_session(dir.path(), ASSET_A, PART_A_RGBA);
    let key_a = pixel_key(ASSET_A, PART_A_CENTER);
    let key_b = pixel_key(ASSET_A, PART_B_CENTER);

    // Apply sine motion on part_a so its screen position shifts significantly across frames.
    session
        .handle(json!({
            "op": "apply",
            "base": 0,
            "layers": [{
                "key": key_a,
                "radius": 24.0,
                "motion": {
                    "amplitude": [6.0, 0.0],
                    "hz": 1.0,
                    "phase": 0.0,
                    "kind": "sine",
                    "channel": null
                }
            }]
        }))
        .expect("apply motion layer");
    session
        .handle(json!({
            "op": "pose",
            "intent": { "weights": { "tilt": 1.0 }, "wind": 0.5, "transition": 1.0 }
        }))
        .expect("start pose transition");
    session
        .handle(json!({"op": "step", "dt": 0.25}))
        .expect("step to positive peak");

    let frame1 = session
        .handle(json!({"op": "render", "frame": "f1.png"}))
        .expect("render frame 1");
    let id1 = frame1["render_id"]
        .as_u64()
        .expect("frame 1 returns positive render_id");
    assert!(id1 > 0);
    assert!(dir.path().join("f1.png").is_file());

    // Record the rendered position and exact source particle key for frame 1.
    let xy_f1 = selection_xy(&frame1);
    let pick_xy = [xy_f1[0].round() as u32, xy_f1[1].round() as u32];
    let picked_at_f1 = session
        .handle(json!({"op": "pick", "xy": pick_xy}))
        .expect("pick at frame 1 position");
    let expected_key = picked_at_f1["selection"]["key"].clone();

    // Advance to the opposite phase (t = 0.75) so part_a moves away and controls change.
    let at_t075 = session
        .handle(json!({"op": "step", "dt": 0.5}))
        .expect("step to negative peak");
    let time_t075 = f64_field(&at_t075, "time");
    let controls_t075 = at_t075["controls"].clone();

    // Verify the current frame at pick_xy no longer points to expected_key.
    let loc_now = session
        .handle(json!({"op": "locate", "xy": pick_xy}))
        .expect("locate at current frame");
    let top_now = loc_now["hit"]["sources"]
        .as_array()
        .and_then(|arr| arr.first())
        .map(|entry| &entry["key"]);
    assert_ne!(
        top_now,
        Some(&expected_key),
        "expected motion to shift source particle away from pick_xy at t=0.75"
    );

    // Select key_b, then pick_frame against frame 1: must recover expected_key while
    // preserving current time and controls.
    session
        .handle(json!({"op": "select", "key": key_b}))
        .expect("select key_b");
    let picked_old = session
        .handle(json!({"op": "pick_frame", "xy": pick_xy, "render_id": id1}))
        .expect("pick_frame resolves historical frame 1");
    assert_eq!(picked_old["selection"]["key"], expected_key);
    assert_eq!(picked_old["base"], json!(1));
    assert!((f64_field(&picked_old, "time") - time_t075).abs() < 1e-6);
    assert_eq!(picked_old["controls"], controls_t075);

    // Render 4 more frames to verify monotonic render_id and the 4-frame retention window.
    let mut ids = vec![id1];
    for idx in 2..=5u32 {
        let reply = session
            .handle(json!({
                "op": "step",
                "dt": 0.05,
                "frame": format!("f{idx}.png")
            }))
            .expect("render subsequent frame");
        let id = reply["render_id"]
            .as_u64()
            .expect("subsequent frame returns render_id");
        assert!(id > *ids.last().expect("previous render_id"));
        ids.push(id);
    }

    // Frame 1 has been evicted from the 4-frame window, while frame 2 is still valid.
    assert!(session
        .handle(json!({"op": "pick_frame", "xy": pick_xy, "render_id": ids[0]}))
        .is_err());
    let picked_f2 = session
        .handle(json!({"op": "pick_frame", "xy": PART_B_CENTER, "render_id": ids[1]}))
        .expect("fourth-most-recent frame remains pickable");
    assert_eq!(picked_f2["selection"]["key"], key_b);

    // Crossing an edit base invalidates prior render_ids without mutating session state.
    let edited = session
        .handle(json!({
            "op": "apply",
            "base": 1,
            "layers": [color_layer(key_b.clone(), 24.0, [30, 180, 90], "part")]
        }))
        .expect("apply edit advancing base");
    assert_eq!(edited["base"], json!(2));

    let state_after_edit = session
        .handle(json!({"op": "state"}))
        .expect("state after edit");
    assert!(session
        .handle(json!({"op": "pick_frame", "xy": PART_B_CENTER, "render_id": ids[4]}))
        .is_err());
    assert_eq!(
        session.handle(json!({"op": "state"})).expect("state"),
        state_after_edit
    );
}
