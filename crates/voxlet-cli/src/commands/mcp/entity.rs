use super::{encode_base64, tool_error, tool_text_ok};
use crate::commands::entity::operations::dispatch;
use serde_json::{json, Value};
use std::path::Path;

pub(super) const NAMES: [&str; 2] = ["voxlet_entity_query", "voxlet_entity_edit"];

pub(super) fn definitions() -> [Value; 2] {
    [
        json!({"name":NAMES[0],"description":"Find a reusable entity or read source layers, points and neighborhoods, inspect decoded pixels, particle surfaces, actual motion, checks, saved scenes, trials or isolated renderings. See voxlet://schemas/entity-query.",
            "inputSchema":{"type":"object","required":["path","request"],"additionalProperties":false,
            "properties":{"path":{"type":"string","description":"Entity directory, library for find, or source JSON."},
                "draft":{"type":"string","description":"Optional pending operation ID."},
                "request":crate::commands::schema::query_schema()}}}),
        json!({"name":NAMES[1],"description":"Compose a pinned scene, create a local entity project or stage, repair, accept, discard and restore a version. Inspect the draft first. See voxlet://schemas/entity-edit.",
            "inputSchema":{"type":"object","required":["path","request"],"additionalProperties":false,
            "properties":{"path":{"type":"string","description":"Versioned entity directory or library for compose."},
                "request":crate::commands::schema::edit_schema()}}}),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Value {
    let Some(path) = args
        .get("path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return tool_error("missing path");
    };
    let edit = name == NAMES[1];
    let request = &args["request"];
    let draft = args.get("draft").and_then(Value::as_str);
    match dispatch(edit, Path::new(path), request.clone(), draft) {
        Ok(payload) => {
            let preview =
                if !edit && matches!(request["op"].as_str(), Some("render" | "scene_render")) {
                    let root = if Path::new(path).is_dir() {
                        Path::new(path)
                    } else {
                        Path::new(path).parent().unwrap_or(Path::new("."))
                    };
                    payload
                        .pointer("/frames/0/image/path")
                        .or_else(|| payload.pointer("/image/path"))
                        .and_then(Value::as_str)
                        .and_then(|p| voxlet_compiler::media::storage::local_path(root, p).ok())
                        .and_then(|p| std::fs::read(p).ok())
                } else {
                    None
                };
            let mut result = tool_text_ok(payload);
            if let (Some(bytes), Some(items)) = (preview, result["content"].as_array_mut()) {
                items.push(
                    json!({"type":"image","mimeType":"image/png","data":encode_base64(&bytes)}),
                );
            }
            result
        }
        Err(e) => tool_error(e),
    }
}

#[test]
fn fresh_process_reads_the_same_archived_motion_and_rejects_stale_edits() {
    use crate::commands::schema::lookup;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("entity");
    let request = |tool, request| {
        super::handle_mcp_request(
            &mut super::McpSession::default(),
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":tool,"arguments":{"path":root,"request":request}
            }}),
        )
        .unwrap()["result"]
            .clone()
    };
    let example = |name| (lookup(name).unwrap().example)();
    let create = request(
        NAMES[1],
        json!({"mode":"create","source":example("entity-v2")}),
    );
    assert_eq!(create["isError"], false, "{create}");
    let query = example("entity-query");
    let response = request(NAMES[0], query.clone());
    let actual: Value =
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(actual, dispatch(false, &root, query, None).unwrap());
    assert_eq!(actual["evidence"]["samples"].as_array().unwrap().len(), 3);
    let stale = request(NAMES[1], example("entity-edit"));
    assert_eq!(stale["isError"], true);
    assert!(
        dispatch(false, &root, json!({"op":"history"}), None).unwrap()["operations"]
            .as_object()
            .unwrap()
            .is_empty()
    );
}
