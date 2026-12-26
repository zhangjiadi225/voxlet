use super::{encode_base64, tool_error, tool_text_ok};
use crate::commands::entity::operations::dispatch;
use serde_json::{json, Value};
use std::path::Path;

pub(super) const NAMES: [&str; 2] = ["voxlet_entity_query", "voxlet_entity_edit"];

pub(super) fn definitions() -> [Value; 2] {
    [
        json!({"name":NAMES[0],"description":"Find a reusable entity or read source layers, points and neighborhoods, inspect decoded pixels, particle surfaces, actual motion, checks, saved scenes, trials or isolated renderings. See voxlet://schemas/entity-query.",
            "inputSchema":{"type":"object","required":["path","request"],"additionalProperties":false,
            "properties":{"path":{"type":"string","description":"Entity directory, library for find, source JSON, or a local image for regions."},
                "draft":{"type":"string","description":"Optional pending operation ID."},
                "request":crate::commands::schema::query_schema()}}}),
        json!({"name":NAMES[1],"description":"Compose a pinned scene with acceptance checks, create or adopt a local project, stage edits with additional goals, repair, accept, approve, discard and restore a version. Inspect the draft first. See voxlet://schemas/entity-edit.",
            "inputSchema":{"type":"object","required":["path","request"],"additionalProperties":false,
            "properties":{"path":{"type":"string","description":"Versioned entity directory or library for compose or adopt."},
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
            let preview = if !edit
                && matches!(
                    request["op"].as_str(),
                    Some("render" | "scene_render" | "regions")
                ) {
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

#[test]
fn numbered_raster_map_and_portable_regions_share_the_same_source_and_confirmation() {
    use image::{Rgba, RgbaImage};
    use voxlet_authoring::portable::Request;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("markers.png");
    let mut image = RgbaImage::new(8, 4);
    image.put_pixel(1, 1, Rgba([30, 44, 253, 255]));
    image.put_pixel(5, 1, Rgba([30, 44, 253, 255]));
    image.save(&path).unwrap();
    let query = json!({"op":"regions","options":{"grid":[2,1]},"map":{"frame":1}});
    let response = call(NAMES[0], &json!({"path":path,"request":query}));
    assert_eq!(response["isError"], false);
    assert_eq!(response["content"][1]["mimeType"], "image/png");
    let native: Value =
        serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
    let hex: String = image.as_raw().iter().map(|b| format!("{b:02x}")).collect();
    let portable = |settings: Value| {
        serde_json::from_value::<Request>(json!({
            "op":"regions","size":[8,4],"rgba_hex":hex,"options":settings
        }))
        .unwrap()
        .run()
        .unwrap()
        .result
    };
    let observed = portable(query["options"].clone());
    assert_eq!(observed["source_id"], native["source_id"]);
    assert_eq!(observed["frames"], native["frames"]);
    let confirm = json!({"grid":[2,1],"confirm":{"source_id":native["source_id"],
        "entity_id":"sample","rep":"side","parts":[{"part":"led","role":"indicator","regions":[[1],[1]]}],
        "clip":{"action":"hold","edges_ms":[0,140,350]}
    }});
    let from_png = dispatch(
        false,
        &path,
        json!({"op":"regions","options":confirm}),
        None,
    )
    .unwrap();
    assert_eq!(from_png, portable(confirm));
    let project = scratch.path().join("sample");
    let policy = json!({"rules":{"light":{"kind":"visible","rep":"side","action":"__rest","part":"led","min_pixels":1}}});
    dispatch(
        true,
        &project,
        json!({"mode":"create","source":from_png["candidate"],"policy":policy}),
        None,
    )
    .unwrap();
    let checks = dispatch(false, &project, json!({"op":"checks"}), None).unwrap();
    assert_eq!(checks["evidence"]["checks"]["light"]["status"], "pass");
    let read = dispatch(
        false,
        &project,
        json!({"op":"source","rep":"side","part":"led"}),
        None,
    )
    .unwrap();
    assert_eq!(
        read["evidence"]["source"]["observed"]["hidden_pixels"],
        "unknown"
    );
}
