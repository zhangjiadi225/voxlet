//! GPU-free MCP tool for authoring, combining, transforming, checking, and saving EffectCommand JSON arrays.

use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{tool_error, tool_text_ok, McpSession};
use crate::commands::{effects, load_or_compile_world};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Request {
    scene_path: Option<String>,
    read_paths: Vec<String>,
    commands: Option<Value>,
    example: bool,
    drop_ids: Vec<String>,
    replace_clips: bool,
    shift_ms: Option<i64>,
    out_path: Option<String>,
}

pub(super) fn definition() -> Value {
    json!({
        "name": "voxlet_effects",
        "description": "Author, combine, modify, inspect, and check an independent JSON array of EffectCommand objects against the active scene or scene_path without initializing a GPU. Pass out_path (.json) to save valid output via write-once policy.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "scene_path": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Optional .vxc or scene.json path to validate pose bindings against (defaults to the active MCP session scene)."
                },
                "read_paths": {
                    "type": "array",
                    "items": { "type": "string", "minLength": 1 },
                    "description": "Optional EffectCommand JSON array files to load and combine in order."
                },
                "commands": {
                    "type": "array",
                    "items": { "type": "object" },
                    "description": "Optional inline array of EffectCommand objects appended after read_paths (see voxlet://schemas/effects)."
                },
                "example": {
                    "type": "boolean",
                    "description": "When true, append a valid example glow command bound to the scene's first actor (or world space)."
                },
                "drop_ids": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional clip IDs whose play/cancel commands should be removed."
                },
                "replace_clips": {
                    "type": "boolean",
                    "description": "When true, deduplicate repeated play commands for the same clip ID within each clear/cancel epoch while preserving blend order."
                },
                "shift_ms": {
                    "type": "integer",
                    "description": "Optional signed millisecond offset applied to play.startMs and clock.timeMs."
                },
                "out_path": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Optional destination .json file path written only when checks pass (write-once; exact retries succeed)."
                }
            },
            "additionalProperties": false
        }
    })
}

pub(super) fn call(session: &McpSession, args: &Value) -> Value {
    if args
        .as_object()
        .is_some_and(|fields| fields.values().any(Value::is_null))
    {
        return tool_error("omit unused voxlet_effects arguments instead of passing null");
    }
    let req: Request = match serde_json::from_value(args.clone()) {
        Ok(req) => req,
        Err(e) => return tool_error(format!("invalid voxlet_effects arguments: {e}")),
    };

    let owned_bundle;
    let bundle = if let Some(path) = req.scene_path.as_deref() {
        if path.trim().is_empty() {
            return tool_error("scene_path must be a non-empty string");
        }
        match load_or_compile_world(path) {
            Ok(b) => {
                owned_bundle = b;
                &owned_bundle
            }
            Err(e) => return tool_error(format!("failed loading scene '{path}': {e}")),
        }
    } else if let Some(active) = session.bundle.as_ref() {
        active
    } else {
        return tool_error(
            "no active scene loaded (pass 'scene_path' or call voxlet_load_scene first)",
        );
    };

    let mut commands = Vec::new();
    for path in &req.read_paths {
        match effects::load_effects_file(Path::new(path)) {
            Ok(loaded) => commands.extend(loaded),
            Err(e) => return tool_error(e),
        }
    }
    if let Some(inline) = &req.commands {
        match effects::parse_effects_value(inline) {
            Ok(parsed) => commands.extend(parsed),
            Err(e) => return tool_error(e),
        }
    }
    if req.example {
        commands.extend(effects::example_commands(Some(bundle)));
    }

    let opts = effects::TransformOptions {
        drop_ids: req.drop_ids,
        replace_clips: req.replace_clips,
        shift_ms: req.shift_ms,
    };
    let commands = match effects::transform_commands(commands, &opts) {
        Ok(c) => c,
        Err(e) => return tool_error(e),
    };

    let report = effects::check_commands(Some(bundle), &commands);
    if let Some(out_path) = req.out_path.as_deref() {
        if !report.ok {
            return tool_error(format!(
                "effects check failed ({} error(s)); '{}' was not written: {}",
                report.errors.len(),
                out_path,
                report.errors.join("; ")
            ));
        }
        let path = Path::new(out_path);
        let bytes = match effects::save_effects_file(path, &commands) {
            Ok(n) => n,
            Err(e) => return tool_error(e),
        };
        return tool_text_ok(effects::report_json(
            &report,
            &commands,
            Some((path, bytes)),
        ));
    }

    tool_text_ok(effects::report_json(&report, &commands, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use voxlet_compiler::media::storage::ScratchDir;
    use voxlet_format::{VoxletLimits, VoxletWorldBundle};

    fn session_with_scene() -> (McpSession, VoxletWorldBundle) {
        let recipe = crate::commands::schema::lookup("pixel-grid").unwrap();
        let grid = serde_json::from_value((recipe.example)()).unwrap();
        let (bytes, _) = voxlet_compiler::craft_pixel_grid_to_vxc(&grid).unwrap();
        let bundle = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
        let session = McpSession {
            bundle: Some(bundle.clone()),
            ..Default::default()
        };
        (session, bundle)
    }

    fn payload(resp: &Value) -> Value {
        serde_json::from_str(resp["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn requires_scene_and_returns_example_with_bindings_without_gpu() {
        let empty = McpSession::default();
        let missing = call(&empty, &json!({ "example": true }));
        assert_eq!(missing["isError"], true);
        assert!(missing["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no active scene"));

        let (session, bundle) = session_with_scene();
        let resp = call(&session, &json!({ "example": true }));
        assert_eq!(resp["isError"], false);
        assert!(session.renderer.is_none());
        let body = payload(&resp);
        assert_eq!(body["ok"], true);
        assert_eq!(body["scene_id"], bundle.meta.id);
        assert_eq!(body["stats"]["commands"], 1);
        assert_eq!(body["stats"]["kinds"]["glow"], 1);
        assert_eq!(
            body["scene_bindings"]["actors"][0]["id"],
            bundle.actors[0].id
        );
        assert_eq!(body["commands"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn combines_transforms_saves_write_once_and_refuses_invalid_write() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let (session, bundle) = session_with_scene();
        let actor_id = bundle.actors[0].id.clone();

        let seed_path = dir.path().join("seed.json");
        fs::write(
            &seed_path,
            serde_json::to_vec_pretty(&json!([
                {
                    "op": "play",
                    "id": "glow_a",
                    "startMs": 100,
                    "tracks": [{
                        "durationMs": 400,
                        "at": { "actor": actor_id },
                        "color": 0xffaa00u32,
                        "effect": { "kind": "glow", "radius": 8.0 }
                    }]
                },
                {
                    "op": "play",
                    "id": "drop_me",
                    "startMs": 100,
                    "tracks": [{
                        "durationMs": 200,
                        "at": { "world": [0.0, 0.0, 0.0] },
                        "color": 0x112233u32,
                        "effect": { "kind": "glow", "radius": 5.0 }
                    }]
                }
            ]))
            .unwrap(),
        )
        .unwrap();

        let out_path = dir.path().join("combined.json");
        let args = json!({
            "read_paths": [seed_path.display().to_string()],
            "commands": [{
                "op": "play",
                "id": "glow_a",
                "startMs": 200,
                "tracks": [{
                    "durationMs": 600,
                    "at": { "actor": actor_id },
                    "color": 0x00ffffu32,
                    "effect": { "kind": "glow", "radius": 14.0 }
                }]
            }],
            "drop_ids": ["drop_me"],
            "replace_clips": true,
            "shift_ms": 50,
            "out_path": out_path.display().to_string()
        });

        let saved = call(&session, &args);
        assert_eq!(saved["isError"], false, "{saved}");
        let body = payload(&saved);
        assert_eq!(body["ok"], true);
        assert_eq!(body["commands"].as_array().unwrap().len(), 1);
        assert_eq!(body["commands"][0]["id"], "glow_a");
        assert_eq!(body["commands"][0]["startMs"], 250);
        assert_eq!(body["commands"][0]["tracks"][0]["color"], 0x00ffffu32);
        assert!(out_path.exists());

        // Exact retry succeeds.
        let retry = call(&session, &args);
        assert_eq!(retry["isError"], false);

        // Overwriting with different content is rejected.
        let conflict = call(
            &session,
            &json!({
                "example": true,
                "out_path": out_path.display().to_string()
            }),
        );
        assert_eq!(conflict["isError"], true);

        // Invalid binding reports errors and refuses to write out_path.
        let bad_out = dir.path().join("bad_out.json");
        let invalid_cmd = json!([{
            "op": "play",
            "id": "broken",
            "startMs": 0,
            "tracks": [{
                "durationMs": 300,
                "at": { "actor": "missing_actor" },
                "color": 0xff0000u32,
                "effect": { "kind": "glow", "radius": 9.0 }
            }]
        }]);
        let check_only = call(&session, &json!({ "commands": &invalid_cmd }));
        assert_eq!(check_only["isError"], false);
        let check_body = payload(&check_only);
        assert_eq!(check_body["ok"], false);
        assert!(check_body["errors"][0]
            .as_str()
            .unwrap()
            .contains("missing_actor"));

        let refused = call(
            &session,
            &json!({
                "commands": &invalid_cmd,
                "out_path": bad_out.display().to_string()
            }),
        );
        assert_eq!(refused["isError"], true);
        assert!(!bad_out.exists());
    }
}
