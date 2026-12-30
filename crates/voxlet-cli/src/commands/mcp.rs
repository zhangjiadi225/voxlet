//! Native stdio JSON-RPC 2.0 MCP Server for Voxlet (`voxlet mcp`).
//!
//! Protocol version `"2024-11-05"`. Pure Rust `std` + existing workspace crates
//! (zero external crates.io dependencies).

mod convert;
mod definitions;
mod effects;
mod entity;
mod loop_tools;
mod placement;
mod recipe;
mod render;
mod spatial;
#[cfg(test)]
mod tests;
mod video;
mod world;

use std::io::{self, BufRead, Write};
use std::path::Path;

use serde_json::{json, Value};
use voxlet_compiler::{inspect_world_bundle, validate_world_bundle, validate_world_spatial};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::VoxletSimulation;

use super::load_or_compile_world;
use convert::{call_convert_asset, call_craft_pixel};
use definitions::tool_definitions;
use spatial::{
    call_actor_place, call_actor_update, call_camera_frame, call_camera_frame_object,
    rebuild_sim_preserving_state,
};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const SCENE_GRAPH_URI: &str = "voxlet://scene/graph";

#[derive(Default)]
pub struct McpSession {
    pub bundle: Option<VoxletWorldBundle>,
    pub sim: Option<VoxletSimulation>,
    pub renderer: Option<VoxletGpuRenderer>,
    pub source_path: Option<String>,
    media_jobs: video::Jobs,
    generation: u64,
    jobs: world::Queue,
    world: Option<world::Loaded>,
}

impl McpSession {
    // CPU-only tools stay usable without a device. If a renderer already
    // exists, its upload preflight must succeed before switching worlds.
    fn upload_if_active(&mut self, bundle: &VoxletWorldBundle) -> Result<(), String> {
        if let Some(renderer) = &mut self.renderer {
            renderer
                .try_upload_bundle(bundle)
                .map_err(|e| format!("GPU upload failed. The active scene is unchanged. {e}"))?;
        }
        Ok(())
    }

    fn replace_scene(
        &mut self,
        bundle: VoxletWorldBundle,
        source_path: Option<String>,
    ) -> Result<(), String> {
        self.upload_if_active(&bundle)?;
        self.generation = self.generation.wrapping_add(1);
        self.jobs.invalidate();
        self.world = None;
        self.sim = Some(VoxletSimulation::new(bundle.clone()));
        self.bundle = Some(bundle);
        self.source_path = source_path;
        Ok(())
    }

    fn load_converted(&mut self, bytes: &[u8], path: &Path) -> Result<(), String> {
        VoxletWorldBundle::decode_vxc(bytes, &VoxletLimits::default())
            .map_err(|e| format!("failed decoding compiled .vxc: {e}"))
            .and_then(|bundle| self.replace_scene(bundle, Some(path.display().to_string())))
            .map_err(|e| format!("saved '{}' but could not load it. {e}", path.display()))
    }
}

pub fn run(_args: &[String]) -> Result<(), String> {
    let mut session = McpSession::default();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("failed reading stdin: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => handle_mcp_request(&mut session, &req),
            Err(err) => Some(jsonrpc_error(
                Value::Null,
                -32700,
                format!("parse error: {err}"),
            )),
        };
        if let Some(payload) = resp {
            let encoded = serde_json::to_string(&payload)
                .map_err(|e| format!("failed serializing response: {e}"))?;
            writeln!(out, "{encoded}").map_err(|e| format!("failed writing stdout: {e}"))?;
            out.flush()
                .map_err(|e| format!("failed flushing stdout: {e}"))?;
        }
    }
    Ok(())
}

pub fn handle_mcp_request(session: &mut McpSession, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = match req.get("method").and_then(Value::as_str) {
        Some(m) => m,
        None => {
            return id.map(|req_id| jsonrpc_error(req_id, -32600, "missing 'method' string"));
        }
    };
    let params = req.get("params").unwrap_or(&Value::Null);

    match method {
        "initialize" => id.map(|req_id| {
            jsonrpc_ok(
                req_id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": "voxlet-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
        }),
        "notifications/initialized" => None,
        m if m.starts_with("notifications/") => None,
        "ping" => id.map(|req_id| jsonrpc_ok(req_id, json!({}))),
        "tools/list" => id.map(|req_id| jsonrpc_ok(req_id, json!({ "tools": tool_definitions() }))),
        "tools/call" => id.map(|req_id| handle_tools_call(session, req_id, params)),
        "resources/list" => id.map(|req_id| {
            let mut resources = vec![
                json!({
                    "uri": SCENE_GRAPH_URI,
                    "name": "Active Voxlet Scene Graph",
                    "description": "Spatial relations, issues and preset framing for the authored scene. For live actor positions, use voxlet_send_packet with observe.",
                    "mimeType": "application/json"
                }),
            ];
            resources.extend(loop_tools::extra_resources());
            jsonrpc_ok(req_id, json!({ "resources": resources }))
        }),
        "resources/templates/list" => id.map(|req_id| {
            jsonrpc_ok(req_id, json!({ "resourceTemplates": [] }))
        }),
        "resources/read" => id.map(|req_id| handle_resources_read(session, req_id, params)),
        "prompts/list" => id.map(|req_id| {
            jsonrpc_ok(
                req_id,
                json!({ "prompts": loop_tools::prompt_definitions() }),
            )
        }),
        "prompts/get" => id.map(|req_id| {
            let name = match params.get("name").and_then(Value::as_str) {
                Some(n) => n,
                None => return jsonrpc_error(req_id, -32602, "missing prompt 'name'"),
            };
            let empty = json!({});
            let p_args = params.get("arguments").unwrap_or(&empty);
            match loop_tools::get_prompt(name, p_args) {
                Ok(res) => jsonrpc_ok(req_id, res),
                Err(msg) => jsonrpc_error(req_id, -32602, msg),
            }
        }),
        other => id.map(|req_id| {
            jsonrpc_error(req_id, -32601, format!("method not found: '{other}'"))
        }),
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

fn tool_text_ok(payload: Value) -> Value {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    json!({
        "content": [
            {
                "type": "text",
                "text": text
            }
        ],
        "isError": false
    })
}

fn tool_png_ok(payload: Value, png: &[u8]) -> Value {
    let mut result = tool_text_ok(payload);
    if let Some(items) = result["content"].as_array_mut() {
        items.push(json!({"type":"image","mimeType":"image/png","data":encode_base64(png)}));
    }
    result
}

fn tool_error(message: impl Into<String>) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": message.into()
            }
        ],
        "isError": true
    })
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn handle_resources_read(session: &McpSession, req_id: Value, params: &Value) -> Value {
    let uri = match params.get("uri").and_then(Value::as_str) {
        Some(u) => u,
        None => return jsonrpc_error(req_id, -32602, "missing 'uri' parameter"),
    };
    if uri != SCENE_GRAPH_URI {
        match loop_tools::read_extra_resource(session, uri) {
            Ok(Some(text)) => {
                return jsonrpc_ok(
                    req_id,
                    json!({
                        "contents": [
                            {
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": text
                            }
                        ]
                    }),
                );
            }
            Ok(None) => {
                return jsonrpc_error(req_id, -32002, format!("unknown resource URI: '{uri}'"))
            }
            Err(msg) => return jsonrpc_error(req_id, -32002, msg),
        }
    }
    let Some(bundle) = session.bundle.as_ref() else {
        return jsonrpc_error(
            req_id,
            -32002,
            "no active scene loaded (call voxlet_load_scene first)",
        );
    };
    let report = inspect_world_bundle(bundle);
    let text = match serde_json::to_string_pretty(&report) {
        Ok(s) => s,
        Err(e) => return jsonrpc_error(req_id, -32603, format!("serialize failed: {e}")),
    };
    jsonrpc_ok(
        req_id,
        json!({
            "contents": [
                {
                    "uri": SCENE_GRAPH_URI,
                    "mimeType": "application/json",
                    "text": text
                }
            ]
        }),
    )
}

fn handle_tools_call(session: &mut McpSession, req_id: Value, params: &Value) -> Value {
    let name = match params.get("name").and_then(Value::as_str) {
        Some(n) => n,
        None => return jsonrpc_error(req_id, -32602, "missing tool 'name'"),
    };
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);

    let detached = matches!(
        name,
        "voxlet_actor_place"
            | "voxlet_actor_update"
            | "voxlet_actor_remove"
            | "voxlet_import_pack"
            | "voxlet_save_scene"
    );
    if detached && session.world.as_ref().is_some_and(world::Loaded::dirty) {
        return jsonrpc_ok(req_id,tool_error("undo the live preview or reload the published world before detached edits or saves"));
    }
    let result = match name {
        "voxlet_observe_sites" => world::observe_sites(session, args)
            .map(tool_text_ok)
            .unwrap_or_else(tool_error),
        "voxlet_world_edit" => world::edit(session, args)
            .map(tool_text_ok)
            .unwrap_or_else(tool_error),
        "voxlet_load_scene" => call_load_scene(session, args),
        "voxlet_performance" => call_performance(session),
        "voxlet_scene_graph" => call_scene_graph(session),
        "voxlet_validate" => call_validate(session, args),
        "voxlet_actor_place" => call_actor_place(session, args),
        "voxlet_actor_update" => call_actor_update(session, args),
        "voxlet_camera_frame" => call_camera_frame(session, args),
        "voxlet_camera_frame_object" => call_camera_frame_object(session, args),
        "voxlet_render_view" => render::call_render_view(session, args),
        "voxlet_convert_asset" => call_convert_asset(session, args),
        "voxlet_craft_pixel" => call_craft_pixel(session, args),
        "voxlet_effects" => effects::call(session, args),
        name if entity::NAMES.contains(&name) => entity::call(name, args),
        name if loop_tools::NAMES.contains(&name) => loop_tools::call(session, name, args),
        name if video::NAMES.contains(&name) => video::call(&mut session.media_jobs, name, args)
            .unwrap_or_else(|e| tool_error(e.to_string())),
        other => {
            return jsonrpc_error(req_id, -32602, format!("unknown tool: '{other}'"));
        }
    };
    if detached && result["isError"] == false && session.world.take().is_some() {
        session.jobs.invalidate();
        session.generation = session.generation.wrapping_add(1);
    }
    jsonrpc_ok(req_id, result)
}

fn call_load_scene(session: &mut McpSession, args: &Value) -> Value {
    let path = match args.get("path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => p,
        _ => return tool_error("missing required string argument 'path'"),
    };
    if Path::new(path).is_dir() {
        return world::load(session, path, args).unwrap_or_else(tool_error);
    }
    if ["base_scene_id", "delta", "region"]
        .iter()
        .any(|key| args.get(*key).is_some())
    {
        return tool_error("base_scene_id, delta and region require a composed scene directory");
    }
    let bundle = match load_or_compile_world(path) {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed to load scene '{path}': {e}")),
    };

    let summary = json!({
        "id": bundle.meta.id,
        "title": bundle.meta.title,
        "source_path": path,
        "chunks": bundle.chunks.len(),
        "bricks": bundle.bricks.len(),
        "cards": bundle.cards.len(),
        "surfels": bundle.surfels.len(),
        "surfel_points": bundle.surfels.iter().map(|s| s.point_count()).sum::<usize>(),
        "actors": bundle.actors.len(),
        "camera_presets": bundle.camera_presets.iter().map(|p| &p.id).collect::<Vec<_>>(),
        "summary_resource": "voxlet://scene/summary"
    });

    if let Err(error) = session.replace_scene(bundle, Some(path.to_string())) {
        return tool_error(error);
    }
    tool_text_ok(summary)
}

fn call_performance(session: &McpSession) -> Value {
    let Some(bundle) = &session.bundle else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let gpu = session.renderer.as_ref();
    let last = gpu.and_then(VoxletGpuRenderer::last_render_stats);
    tool_text_ok(json!({
        "host": "native_mcp", "generation": session.generation,
        "scene": bundle.meta.id,
        "resident_surfels": bundle.surfels.iter().map(|s| s.point_count()).sum::<usize>(),
        "estimated_gpu_bytes": gpu.map(VoxletGpuRenderer::estimated_scene_bytes),
        "last_submission": last.map(|stats| json!({
            "submitted_surfels": stats.active_surfels,
            "render_readback_ms": stats.render_readback_ms,
            "virtual_width": stats.virtual_width,
            "virtual_height": stats.virtual_height,
        })),
        "fps": null,
    }))
}

fn call_scene_graph(session: &McpSession) -> Value {
    let Some(bundle) = session.bundle.as_ref() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let report = inspect_world_bundle(bundle);
    match serde_json::to_value(report) {
        Ok(val) => tool_text_ok(val),
        Err(e) => tool_error(format!("failed to serialize scene graph report: {e}")),
    }
}

fn call_validate(session: &McpSession, args: &Value) -> Value {
    let Some(bundle) = session.bundle.as_ref() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let strict_spatial = args
        .get("strict_spatial")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut report = validate_world_bundle(bundle, &VoxletLimits::default());
    let spatial = validate_world_spatial(bundle, strict_spatial);
    report.errors.extend(spatial.errors);
    report.warnings.extend(spatial.warnings);

    tool_text_ok(json!({
        "valid": report.is_valid(),
        "strict_spatial": strict_spatial,
        "errors": report.errors,
        "warnings": report.warnings
    }))
}
