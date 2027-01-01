//! Request protocol types and strict JSON parsing for `voxlet rig-edit`.

use serde::Deserialize;
use serde_json::Value;
use voxlet_sim::particle_rig::editing::Layer;
use voxlet_sim::particle_rig::{Intent, ParticleKey};

const MAX_PROJECT_NAME_LEN: usize = 80;
const PROJECT_EXTENSION: &str = ".vxedit";

/// Interactive NDJSON request accepted by `voxlet rig-edit`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Request {
    Describe,
    State,
    Locate {
        xy: [u32; 2],
    },
    Project {
        key: ParticleKey,
    },
    Select {
        key: ParticleKey,
    },
    Pick {
        xy: [u32; 2],
    },
    PickFrame {
        xy: [u32; 2],
        render_id: u64,
    },
    Pose {
        intent: Intent,
    },
    Adjust {
        wind: Option<f32>,
        blink: Option<f32>,
    },
    Step {
        dt: f32,
    },
    Render,
    Apply {
        base: u64,
        layers: Vec<Layer>,
    },
    Remove {
        base: u64,
        key: ParticleKey,
    },
    Clear {
        base: u64,
    },
    Undo {
        base: u64,
    },
    Redo {
        base: u64,
    },
    Save {
        name: String,
    },
    Load {
        name: String,
        base: u64,
    },
    Seek {
        time: f64,
    },
}

impl Request {
    /// Returns the expected edit revision (`base`) for state-mutating requests.
    pub(super) fn base(&self) -> Option<u64> {
        match self {
            Self::Apply { base, .. }
            | Self::Remove { base, .. }
            | Self::Clear { base }
            | Self::Undo { base }
            | Self::Redo { base }
            | Self::Load { base, .. } => Some(*base),
            Self::Describe
            | Self::State
            | Self::Locate { .. }
            | Self::Project { .. }
            | Self::Select { .. }
            | Self::Pick { .. }
            | Self::PickFrame { .. }
            | Self::Pose { .. }
            | Self::Adjust { .. }
            | Self::Step { .. }
            | Self::Render
            | Self::Save { .. }
            | Self::Seek { .. } => None,
        }
    }
}

/// Parses a raw JSON request into a validated [`Request`] and optional output PNG filename.
///
/// Strips and validates the optional top-level `frame` field, rejects unknown fields and
/// unsafe filesystem paths, forbids `frame` on `save`, requires `frame` on `render`, and
/// rejects empty `adjust` requests.
pub(super) fn parse(raw: Value) -> Result<(Request, Option<String>), String> {
    let mut map = match raw {
        Value::Object(map) => map,
        _ => return Err("request must be a JSON object".into()),
    };

    let frame = match map.remove("frame") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => {
            super::super::files::validate_frame_name(&name)?;
            Some(name)
        }
        Some(_) => return Err("invalid 'frame' field: expected filename string".into()),
    };

    let field_count = map.len();
    let request: Request = serde_json::from_value(Value::Object(map))
        .map_err(|err| format!("invalid request: {err}"))?;

    // Guard unit variants against serde's internally-tagged extra-field behavior.
    if matches!(
        request,
        Request::Describe | Request::State | Request::Render
    ) && field_count > 1
    {
        return Err("unknown field in request".into());
    }

    match &request {
        Request::Save { name } => {
            if frame.is_some() {
                return Err("'frame' is not allowed with 'save' request".into());
            }
            validate_project_name(name)?;
        }
        Request::Load { name, .. } => {
            validate_project_name(name)?;
        }
        Request::Render if frame.is_none() => {
            return Err("'render' request requires 'frame'".into());
        }
        Request::Adjust {
            wind: None,
            blink: None,
        } => {
            return Err("'adjust' request requires at least one of 'wind' or 'blink'".into());
        }
        _ => {}
    }

    Ok((request, frame))
}

/// Validates that a `.vxedit` project filename is a single safe basename with no path separators.
fn validate_project_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("invalid 'name': project filename must not be empty".into());
    }
    if name.len() > MAX_PROJECT_NAME_LEN {
        return Err(format!(
            "invalid 'name' '{name}': project filename exceeds {MAX_PROJECT_NAME_LEN} bytes"
        ));
    }
    let Some(stem) = name.strip_suffix(PROJECT_EXTENSION) else {
        return Err(format!(
            "invalid 'name' '{name}': project filename must end with {PROJECT_EXTENSION}"
        ));
    };
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "invalid 'name' '{name}': stem must be non-empty ASCII alphanumerics, '_' or '-'"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample_key() -> Value {
        json!({
            "asset": "0123456789abcdef",
            "element": {
                "kind": "pixel",
                "x": 12,
                "y": 34
            }
        })
    }

    fn sample_layer() -> Value {
        json!({
            "key": sample_key(),
            "radius": 64.0,
            "color": {
                "scope": "part",
                "tint": true,
                "rgb": [250, 60, 110],
                "mix": 0.9
            },
            "shape": {
                "offset": [-12.0, -4.0],
                "scale": [1.08, 1.0],
                "angle": 0.0
            },
            "motion": {
                "kind": "orbit",
                "amplitude": [10.0, 8.0],
                "hz": 0.6,
                "phase": 0.0,
                "channel": null
            }
        })
    }

    #[test]
    fn parses_all_request_variants_and_reports_base() {
        let (req, frame) = parse(json!({"op": "describe"})).expect("describe");
        assert!(matches!(req, Request::Describe));
        assert_eq!(req.base(), None);
        assert_eq!(frame, None);

        let (req, frame) =
            parse(json!({"op": "state", "frame": "0001.png"})).expect("state with frame");
        assert!(matches!(req, Request::State));
        assert_eq!(req.base(), None);
        assert_eq!(frame.as_deref(), Some("0001.png"));

        let (req, frame) = parse(json!({"op": "locate", "xy": [10, 20]})).expect("locate");
        assert!(matches!(req, Request::Locate { xy: [10, 20] }));
        assert_eq!(req.base(), None);
        assert_eq!(frame, None);

        let (req, _) = parse(json!({"op": "project", "key": sample_key()})).expect("project");
        assert!(matches!(req, Request::Project { .. }));
        assert_eq!(req.base(), None);

        let (req, _) = parse(json!({"op": "select", "key": sample_key()})).expect("select");
        assert!(matches!(req, Request::Select { .. }));
        assert_eq!(req.base(), None);

        let (req, frame) = parse(json!({"op": "pick", "xy": [3, 4]})).expect("pick");
        assert!(matches!(req, Request::Pick { xy: [3, 4] }));
        assert_eq!(req.base(), None);
        assert_eq!(frame, None);

        let (req, frame) =
            parse(json!({"op": "pick", "xy": [3, 4], "frame": "pick.png"})).expect("pick frame");
        assert!(matches!(req, Request::Pick { xy: [3, 4] }));
        assert_eq!(req.base(), None);
        assert_eq!(frame.as_deref(), Some("pick.png"));

        let (req, frame) = parse(json!({
            "op": "pick_frame",
            "xy": [5, 6],
            "render_id": 42,
            "frame": "picked.png"
        }))
        .expect("pick_frame");
        assert!(matches!(
            req,
            Request::PickFrame {
                xy: [5, 6],
                render_id: 42
            }
        ));
        assert_eq!(req.base(), None);
        assert_eq!(frame.as_deref(), Some("picked.png"));

        let (req, _) = parse(json!({
            "op": "pose",
            "intent": {
                "weights": {"joy": 0.5},
                "controls": {"yaw": 0.4},
                "transition": 0.3
            }
        }))
        .expect("pose");
        assert!(matches!(req, Request::Pose { .. }));
        assert_eq!(req.base(), None);

        let (req, frame) = parse(json!({
            "op": "adjust",
            "wind": -0.25,
            "blink": 0.8,
            "frame": "adjust.png"
        }))
        .expect("adjust both");
        assert_eq!(req.base(), None);
        assert_eq!(frame.as_deref(), Some("adjust.png"));
        match req {
            Request::Adjust {
                wind: Some(wind),
                blink: Some(blink),
            } => {
                assert!((wind + 0.25).abs() < 1e-6);
                assert!((blink - 0.8).abs() < 1e-6);
            }
            other => panic!("unexpected request: {other:?}"),
        }

        let (req, frame) = parse(json!({"op": "adjust", "wind": 0.0})).expect("adjust wind only");
        assert_eq!(req.base(), None);
        assert_eq!(frame, None);
        match req {
            Request::Adjust {
                wind: Some(wind),
                blink: None,
            } => assert!(wind.abs() < 1e-6),
            other => panic!("unexpected request: {other:?}"),
        }

        let (req, frame) = parse(json!({"op": "adjust", "blink": 0.0})).expect("adjust blink only");
        assert_eq!(req.base(), None);
        assert_eq!(frame, None);
        match req {
            Request::Adjust {
                wind: None,
                blink: Some(blink),
            } => assert!(blink.abs() < 1e-6),
            other => panic!("unexpected request: {other:?}"),
        }

        let (req, frame) =
            parse(json!({"op": "step", "dt": 0.03333, "frame": "0000.png"})).expect("step");
        assert_eq!(req.base(), None);
        match req {
            Request::Step { dt } => assert!((dt - 0.03333).abs() < 1e-6),
            other => panic!("unexpected request: {other:?}"),
        }
        assert_eq!(frame.as_deref(), Some("0000.png"));

        let (req, frame) = parse(json!({"op": "render", "frame": "frame.png"})).expect("render");
        assert!(matches!(req, Request::Render));
        assert_eq!(req.base(), None);
        assert_eq!(frame.as_deref(), Some("frame.png"));

        let (req, frame) = parse(json!({
            "op": "apply",
            "base": 7,
            "layers": [sample_layer()],
            "frame": null
        }))
        .expect("apply");
        assert_eq!(req.base(), Some(7));
        assert_eq!(frame, None);
        match req {
            Request::Apply { base, layers } => {
                assert_eq!(base, 7);
                assert_eq!(layers.len(), 1);
                assert!((layers[0].radius - 64.0).abs() < 1e-6);
            }
            other => panic!("unexpected request: {other:?}"),
        }

        let (req, _) =
            parse(json!({"op": "remove", "base": 2, "key": sample_key()})).expect("remove");
        assert!(matches!(req, Request::Remove { base: 2, .. }));
        assert_eq!(req.base(), Some(2));

        let (req, _) = parse(json!({"op": "clear", "base": 3})).expect("clear");
        assert!(matches!(req, Request::Clear { base: 3 }));
        assert_eq!(req.base(), Some(3));

        let (req, _) = parse(json!({"op": "undo", "base": 4})).expect("undo");
        assert!(matches!(req, Request::Undo { base: 4 }));
        assert_eq!(req.base(), Some(4));

        let (req, _) = parse(json!({"op": "redo", "base": 5})).expect("redo");
        assert!(matches!(req, Request::Redo { base: 5 }));
        assert_eq!(req.base(), Some(5));

        let (req, frame) = parse(json!({"op": "save", "name": "scene_01-a.vxedit"})).expect("save");
        assert_eq!(req.base(), None);
        assert_eq!(frame, None);
        match req {
            Request::Save { name } => assert_eq!(name, "scene_01-a.vxedit"),
            other => panic!("unexpected request: {other:?}"),
        }

        let (req, frame) = parse(json!({
            "op": "load",
            "name": "scene_01-a.vxedit",
            "base": 6,
            "frame": "loaded.png"
        }))
        .expect("load");
        assert_eq!(req.base(), Some(6));
        assert_eq!(frame.as_deref(), Some("loaded.png"));
        match req {
            Request::Load { name, base } => {
                assert_eq!(name, "scene_01-a.vxedit");
                assert_eq!(base, 6);
            }
            other => panic!("unexpected request: {other:?}"),
        }

        let (req, _) = parse(json!({"op": "seek", "time": 12.5})).expect("seek");
        assert_eq!(req.base(), None);
        match req {
            Request::Seek { time } => assert!((time - 12.5).abs() < 1e-9),
            other => panic!("unexpected request: {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_fields_and_malformed_envelopes() {
        let cases = [
            json!(null),
            json!(42),
            json!("state"),
            json!([]),
            json!({}),
            json!({"op": "unknown"}),
            json!({"op": "describe", "extra": true}),
            json!({"op": "state", "extra": 1}),
            json!({"op": "render", "frame": "ok.png", "draw": true}),
            json!({"op": "locate", "xy": [1, 2], "extra": 1}),
            json!({"op": "pick", "xy": [1, 2], "extra": 1}),
            json!({"op": "pick_frame", "xy": [1, 2], "render_id": 1, "extra": 1}),
            json!({"op": "pick_frame", "xy": [1, 2]}),
            json!({"op": "pick_frame", "render_id": 1}),
            json!({"op": "pick_frame", "xy": [1, 2], "render_id": -1}),
            json!({"op": "pick_frame", "xy": [1, 2], "render_id": "1"}),
            json!({"op": "adjust", "wind": 0.2, "extra": 1}),
            json!({"op": "adjust", "wind": "fast"}),
            json!({"op": "adjust", "blink": true}),
            json!({"op": "step", "dt": 0.1, "extra": 1}),
            json!({"op": "seek", "time": 1.0, "extra": 1}),
            json!({"op": "undo", "base": 0, "extra": 1}),
            json!({"op": "save", "name": "ok.vxedit", "extra": 1}),
            json!({"op": "load", "name": "ok.vxedit", "base": 0, "extra": 1}),
            json!({"op": "pose", "intent": {"bogus": 1}}),
            json!({
                "op": "select",
                "key": {
                    "asset": "0123456789abcdef",
                    "element": {"kind": "pixel", "x": 1, "y": 2, "z": 3}
                }
            }),
            json!({
                "op": "apply",
                "base": 0,
                "layers": [{
                    "key": sample_key(),
                    "radius": 32.0,
                    "color": {"scope": "point", "rgb": [1, 2, 3], "extra": 1}
                }]
            }),
        ];

        for case in cases {
            assert!(parse(case.clone()).is_err(), "expected error for {case}");
        }
    }

    #[test]
    fn enforces_frame_rules_and_rejects_bad_paths() {
        assert!(parse(json!({"op": "render"})).is_err());
        assert!(parse(json!({"op": "render", "frame": null})).is_err());
        assert!(parse(json!({"op": "save", "name": "ok.vxedit", "frame": "ok.png"})).is_err());
        assert!(parse(json!({"op": "state", "frame": 123})).is_err());
        assert!(parse(json!({"op": "state", "frame": true})).is_err());

        let bad_frames = [
            "",
            ".png",
            "frame.jpg",
            "../frame.png",
            "/tmp/frame.png",
            "sub/frame.png",
            "sub\\frame.png",
            "frame\0.png",
            "frame\n.png",
        ];
        for bad in bad_frames {
            assert!(
                parse(json!({"op": "render", "frame": bad})).is_err(),
                "expected frame rejection for {bad:?}"
            );
        }

        let too_long = format!("{}.vxedit", "a".repeat(74));
        let max_valid = format!("{}.vxedit", "a".repeat(73));
        assert!(parse(json!({"op": "save", "name": max_valid})).is_ok());

        let bad_project_names = [
            "",
            ".vxedit",
            "../a.vxedit",
            "/tmp/a.vxedit",
            "sub/a.vxedit",
            "sub\\a.vxedit",
            "a.b.vxedit",
            "a b.vxedit",
            "a.json",
            "a.VXEDIT",
            "a\0.vxedit",
            too_long.as_str(),
        ];
        for bad in bad_project_names {
            assert!(
                parse(json!({"op": "save", "name": bad})).is_err(),
                "expected save rejection for {bad:?}"
            );
            assert!(
                parse(json!({"op": "load", "name": bad, "base": 0})).is_err(),
                "expected load rejection for {bad:?}"
            );
        }
    }

    #[test]
    fn rejects_illegal_base_values() {
        let missing_base = [
            json!({"op": "apply", "layers": [sample_layer()]}),
            json!({"op": "remove", "key": sample_key()}),
            json!({"op": "clear"}),
            json!({"op": "undo"}),
            json!({"op": "redo"}),
            json!({"op": "load", "name": "ok.vxedit"}),
        ];
        for case in missing_base {
            assert!(
                parse(case.clone()).is_err(),
                "expected missing base error for {case}"
            );
        }

        let invalid_base = [
            json!({"op": "undo", "base": -1}),
            json!({"op": "undo", "base": 1.5}),
            json!({"op": "undo", "base": 0.0}),
            json!({"op": "undo", "base": "0"}),
            json!({"op": "undo", "base": null}),
            json!({"op": "undo", "base": true}),
            serde_json::from_str::<Value>(r#"{"op":"undo","base":18446744073709551616}"#)
                .expect("parse overflow json"),
        ];
        for case in invalid_base {
            assert!(
                parse(case.clone()).is_err(),
                "expected invalid base error for {case}"
            );
        }

        let unexpected_base = [
            json!({"op": "describe", "base": 0}),
            json!({"op": "state", "base": 0}),
            json!({"op": "pick", "xy": [1, 2], "base": 0}),
            json!({"op": "pick_frame", "xy": [1, 2], "render_id": 1, "base": 0}),
            json!({"op": "adjust", "wind": 0.2, "base": 0}),
            json!({"op": "render", "frame": "ok.png", "base": 0}),
            json!({"op": "save", "name": "ok.vxedit", "base": 0}),
            json!({"op": "seek", "time": 0.0, "base": 0}),
        ];
        for case in unexpected_base {
            assert!(
                parse(case.clone()).is_err(),
                "expected unexpected base error for {case}"
            );
        }
    }

    #[test]
    fn rejects_empty_adjust_requests() {
        let cases = [
            json!({"op": "adjust"}),
            json!({"op": "adjust", "wind": null}),
            json!({"op": "adjust", "blink": null}),
            json!({"op": "adjust", "wind": null, "blink": null}),
            json!({"op": "adjust", "frame": "0001.png"}),
            json!({"op": "adjust", "wind": null, "blink": null, "frame": "0001.png"}),
        ];

        for case in cases {
            assert!(
                parse(case.clone()).is_err(),
                "expected empty adjust rejection for {case}"
            );
        }
    }
}
