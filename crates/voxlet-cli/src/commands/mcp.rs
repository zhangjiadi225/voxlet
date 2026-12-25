//! Native stdio JSON-RPC 2.0 MCP Server for Voxlet (`voxlet mcp`).
//!
//! Protocol version `"2024-11-05"`. Pure Rust `std` + existing workspace crates
//! (zero external crates.io dependencies).

mod loop_tools;
mod video;

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use serde_json::{json, Value};
use voxlet_compiler::{
    bake_mesh_file_with_anim_options, convert_glb_bytes_to_vxc_with_representation,
    convert_image_bytes_to_vxc, craft_pixel_grid_to_vxc, dissect_spritesheet_to_pack,
    estimate_actor_aabb, inspect_world_bundle, parse_clip_specs, resolve_recipe_spatial_rules,
    validate_world_bundle, validate_world_spatial, ActorPlacementSpec, BakeAnimOptions,
    DissectSpriteOptions, ImageConvertOptions, MeshRepresentation, PixelDownscaleMode,
    PixelGridRecipe, PixelizeConfig, SpatialPlacementRule,
};
use voxlet_format::{
    ActorBehavior, SceneActorSpec, SurfaceMode, VoxletLimits, VoxletWorldBundle, WorldAabb,
};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;
use voxlet_sim::VoxletSimulation;

use super::load_or_compile_world;
use super::render_qa::{
    draw_badge_label, draw_world_overlay_on_view, evaluate_sprite_qa, render_diag_6views_image,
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
                    "description": "Semantic 3D scene graph, spatial relations, issues, and camera framing report (available once a scene is loaded).",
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
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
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

fn tool_definitions() -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "voxlet_load_scene",
            "description": "Load a compiled .vxc bundle or compile a scene.json recipe into the active MCP session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .vxc bundle or scene.json file." }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_scene_graph",
            "description": "Inspect the active bundle's semantic 3D scene graph, spatial edges, issues, and camera framing.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_validate",
            "description": "Run schema, reference, limit, and spatial checks on the active scene bundle.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "strict_spatial": {
                        "type": "boolean",
                        "description": "When true, promote spatial warnings into validation errors."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_actor_place",
            "description": "Place a new actor into the active scene bundle using an existing rig, with optional ground snapping or relative anchor placement.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actor_id": { "type": "string", "description": "Unique actor ID for the new actor." },
                    "rig_id": { "type": "string", "description": "Rig template ID that exists in the active bundle." },
                    "position": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional initial world position [x, y, z]."
                    },
                    "yaw_rad": { "type": "number", "description": "Optional initial yaw angle in radians." },
                    "scale": { "type": "number", "description": "Optional uniform actor scale multiplier (default 1.0)." },
                    "clip_id": { "type": "string", "description": "Optional animation clip ID to activate." },
                    "place_on_ground": { "type": "boolean", "description": "When true, snap Z onto terrain ground height." },
                    "relative_to": {
                        "type": "object",
                        "properties": {
                            "anchor_actor_id": { "type": "string", "description": "Existing actor ID to anchor relative to." },
                            "offset": {
                                "type": "array",
                                "items": { "type": "number" },
                                "minItems": 3,
                                "maxItems": 3,
                                "description": "World offset [dx, dy, dz] from the anchor actor."
                            },
                            "face_anchor": { "type": "boolean", "description": "When true, orient yaw to face the anchor actor." }
                        },
                        "required": ["anchor_actor_id", "offset"],
                        "additionalProperties": false
                    }
                },
                "required": ["actor_id", "rig_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_actor_update",
            "description": "Update an actor's position, yaw, scale, or active clip in the active scene bundle and simulation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actor_id": { "type": "string", "description": "Target actor ID." },
                    "position": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "World position [x, y, z]."
                    },
                    "yaw_rad": { "type": "number", "description": "Actor yaw angle in radians." },
                    "scale": { "type": "number", "description": "Uniform actor scale multiplier." },
                    "clip_id": { "type": "string", "description": "Animation clip ID to activate." }
                },
                "required": ["actor_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_camera_frame",
            "description": "Frame the active simulation camera by preset ID and/or explicit target, yaw, pitch, and ortho height.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset_id": { "type": "string", "description": "Named camera preset from the scene bundle." },
                    "target": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Camera look target [x, y, z]."
                    },
                    "yaw_rad": { "type": "number", "description": "Horizontal view azimuth in radians." },
                    "pitch_rad": { "type": "number", "description": "Oblique elevation angle in radians." },
                    "ortho_height_voxels": { "type": "number", "description": "Visible vertical world span in voxels." }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_camera_frame_object",
            "description": "Auto-frame the active simulation camera tightly around one or more actors (or all actors if omitted).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actor_ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional list of actor IDs to frame (defaults to all actors)."
                    },
                    "yaw_rad": { "type": "number", "description": "Optional horizontal view azimuth in radians." },
                    "pitch_rad": { "type": "number", "description": "Optional oblique elevation angle in radians." },
                    "fill_ratio": {
                        "type": "number",
                        "minimum": 0.1,
                        "maximum": 0.98,
                        "description": "Fraction of viewport height/width filled by the target bounding box (default 0.72)."
                    },
                    "aspect": {
                        "description": "Target viewport aspect ratio as a positive number (e.g. 1.777) or string ('16:9', '9:16', '1:1'; default '16:9')."
                    },
                    "headroom_ratio": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 0.5,
                        "description": "Extra top headroom fraction above the target AABB for speech bubbles & particles (default 0.10)."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_render_view",
            "description": "Render the active scene headlessly on GPU (single view, optional world grid/AABB overlay, or 6-view diagnostic sheet) and return stats plus an inline base64 PNG image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "minimum": 16, "maximum": 4096, "description": "Output width in pixels (or per-tile width when timestamps_ms is set, clamped to 512)." },
                    "height": { "type": "integer", "minimum": 16, "maximum": 4096, "description": "Output height in pixels (or per-tile height when timestamps_ms is set, clamped to 512)." },
                    "upscale": { "type": "integer", "minimum": 1, "maximum": 8, "description": "Pixel-art integer upscale factor." },
                    "night_blend": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Day/night blend override." },
                    "time_ms": { "type": "integer", "minimum": 0, "description": "Deterministic simulation timestamp in ms." },
                    "diag_views": { "type": "boolean", "description": "When true, render the 6-view diagnostic sheet with 3D world grid, Z ticks, and AABB wireframes." },
                    "overlay_grid": { "type": "boolean", "description": "When true, overlay the 3D world coordinate grid, Z ticks, and color-coded actor AABB wireframes on the single rendered view." },
                    "timestamps_ms": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 0 },
                        "minItems": 2,
                        "maxItems": 8,
                        "description": "Optional list of timestamps in ms to stitch a horizontal multi-moment contact strip PNG in one call."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_convert_asset",
            "description": "Convert a PNG/WebP/JPEG image, multi-frame spritesheet (with grid/auto_slice), or .glb/.vrm/.obj 3D mesh into a compressed .vxc v5 bundle, optionally loading it straight into the active MCP session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input_path": { "type": "string", "description": "Source image, spritesheet, or .glb/.vrm/.obj path." },
                    "out_vxc_path": { "type": "string", "description": "Destination .vxc output path." },
                    "id": { "type": "string", "description": "Optional asset identifier." },
                    "grid": { "type": "string", "description": "Optional spritesheet grid 'COLSxROWS' (e.g. '4x2') to slice a multi-frame sprite sheet." },
                    "auto_slice": { "type": "boolean", "description": "When true on an image, auto-slice disconnected sprite frames via connected components." },
                    "clips": { "type": "string", "description": "Optional spritesheet clip ranges (e.g. 'idle:0-3,walk:4-7')." },
                    "fps": { "type": "number", "minimum": 0.5, "description": "Spritesheet animation FPS (default 6.0)." },
                    "target_height": { "type": "integer", "minimum": 8, "description": "Optional downscale target height (images/spritesheets)." },
                    "mode": { "type": "string", "enum": ["contrast", "lanczos", "nearest", "center"], "description": "Downscale mode (images)." },
                    "outline_expand": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Contrast-aware outline expansion strength." },
                    "palette_colors": { "type": "integer", "minimum": 2, "maximum": 256, "description": "Optional Oklab palette quantization color count." },
                    "dither_strength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Bayer 4x4 dithering strength." },
                    "bg_tolerance": { "type": "number", "minimum": 0.0, "description": "Flood-fill background removal tolerance." },
                    "resolution": { "type": "integer", "minimum": 16, "maximum": 384, "description": "Voxel shell or surfel density resolution for .glb/.vrm/.obj meshes." },
                    "representation": { "type": "string", "enum": ["sparse_voxel", "surfel"], "description": "3D mesh representation: 8x8x8 sparse voxel shell or hollow 4-bone skinned PBR surfel shell (default sparse_voxel)." },
                    "surfel_outline": { "type": "boolean", "description": "Enable optional 1px silhouette outline on 3D surfel shells (default false)." },
                    "retarget_presets": { "type": "boolean", "description": "Auto-retarget humanoid idle/walk/wave presets when converting rigged .glb/.vrm meshes (default false)." },
                    "attach_modular_sockets": { "type": "boolean", "description": "Attach procedural head_top/hand_r/back sockets when converting rigged 3D meshes (default false)." },
                    "load_into_session": { "type": "boolean", "description": "When true, immediately load the converted .vxc into the active MCP session for voxlet_render_view (default false)." }
                },
                "required": ["input_path", "out_vxc_path"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_craft_pixel",
            "description": "Zero-image L0 pixel sprite compiler: craft an animated 2D pixel sprite, Socket accessory, icon, or VFX prop directly from a declarative palette + ASCII pixel-grid recipe, return Sprite QA metrics, optionally save .vxc, and load into the active MCP session for immediate voxlet_render_view inspection.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Asset identifier (default 'pixel_sprite')." },
                    "world_height_voxels": { "type": "number", "minimum": 4.0, "description": "World height in voxels (default 20.0)." },
                    "fps": { "type": "number", "minimum": 0.5, "description": "Default clip FPS (default 6.0)." },
                    "mirror_x": { "type": "boolean", "description": "Mirror each half-width row horizontally for crisp symmetric sprites." },
                    "mirror_center_overlap": { "type": "boolean", "description": "With mirror_x, do not duplicate the center column (odd-width symmetry)." },
                    "auto_outline": { "type": "string", "description": "Optional hex color (e.g. '#18202c') to wrap 4-connected opaque pixels in a 1px outline." },
                    "padding": { "type": "integer", "minimum": 0, "maximum": 16, "description": "Transparent border padding in pixels (default 1)." },
                    "indexed_delta": { "type": "boolean", "description": "Use v3 256-color Indexed-Delta encoding (default true)." },
                    "palette": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Single-character key -> #RGB/#RRGGBB/#RRGGBBAA hex color map ('.' and space are transparent)."
                    },
                    "frames": {
                        "type": "array",
                        "items": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "description": "Animation frames as arrays of ASCII palette-key rows."
                    },
                    "clips": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "start_frame": { "type": "integer", "minimum": 0 },
                                "end_frame_incl": { "type": "integer", "minimum": 0 },
                                "fps": { "type": "number", "minimum": 0.5 }
                            },
                            "required": ["id", "start_frame", "end_frame_incl"]
                        }
                    },
                    "out_vxc_path": { "type": "string", "description": "Optional destination path to save the compiled .vxc bundle." },
                    "load_into_session": { "type": "boolean", "description": "Load the compiled scene into the active MCP session for voxlet_render_view (default true)." }
                },
                "required": ["palette", "frames"],
                "additionalProperties": false
            }
        }),
    ];
    tools.extend(loop_tools::definitions());
    tools.extend(video::definitions());
    tools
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
            Ok(None) => return jsonrpc_error(req_id, -32002, format!("unknown resource URI: '{uri}'")),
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

    let result = match name {
        "voxlet_load_scene" => call_load_scene(session, args),
        "voxlet_scene_graph" => call_scene_graph(session),
        "voxlet_validate" => call_validate(session, args),
        "voxlet_actor_place" => call_actor_place(session, args),
        "voxlet_actor_update" => call_actor_update(session, args),
        "voxlet_camera_frame" => call_camera_frame(session, args),
        "voxlet_camera_frame_object" => call_camera_frame_object(session, args),
        "voxlet_render_view" => call_render_view(session, args),
        "voxlet_convert_asset" => call_convert_asset(session, args),
        "voxlet_craft_pixel" => call_craft_pixel(session, args),
        name if loop_tools::NAMES.contains(&name) => loop_tools::call(session, name, args),
        name if video::NAMES.contains(&name) => {
            video::call(&mut session.media_jobs, name, args)
                .unwrap_or_else(|e| tool_error(e.to_string()))
        }
        other => {
            return jsonrpc_error(req_id, -32602, format!("unknown tool: '{other}'"));
        }
    };
    jsonrpc_ok(req_id, result)
}

fn call_load_scene(session: &mut McpSession, args: &Value) -> Value {
    let path = match args.get("path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => p,
        _ => return tool_error("missing required string argument 'path'"),
    };
    let bundle = match load_or_compile_world(path) {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed to load scene '{path}': {e}")),
    };

    if let Some(renderer) = session.renderer.as_mut() {
        renderer.upload_bundle(&bundle);
    }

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

    session.sim = Some(VoxletSimulation::new(bundle.clone()));
    session.bundle = Some(bundle);
    session.source_path = Some(path.to_string());
    tool_text_ok(summary)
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

fn parse_vec3(val: &Value, field: &str) -> Result<[f32; 3], String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{field}' must be an array of 3 numbers"))?;
    if arr.len() != 3 {
        return Err(format!("'{field}' must contain exactly 3 numbers"));
    }
    let x = arr[0]
        .as_f64()
        .ok_or_else(|| format!("'{field}[0]' must be a number"))? as f32;
    let y = arr[1]
        .as_f64()
        .ok_or_else(|| format!("'{field}[1]' must be a number"))? as f32;
    let z = arr[2]
        .as_f64()
        .ok_or_else(|| format!("'{field}[2]' must be a number"))? as f32;
    Ok([x, y, z])
}

fn rebuild_sim_preserving_state(
    bundle: &VoxletWorldBundle,
    prev_sim: Option<&VoxletSimulation>,
) -> VoxletSimulation {
    let mut next_sim = VoxletSimulation::new(bundle.clone());
    if let Some(prev) = prev_sim {
        next_sim.camera = prev.camera;
        next_sim.night_blend = prev.night_blend;
        next_sim.paused = prev.paused;
        next_sim.time_scale = prev.time_scale;
        next_sim.tour_playing = prev.tour_playing;
        next_sim.pixel_upscale_override = prev.pixel_upscale_override;
        next_sim.transparent_bg = prev.transparent_bg;
        next_sim.parallax_strength = prev.parallax_strength;
        next_sim.dof_strength = prev.dof_strength;
        next_sim.sprite_lighting = prev.sprite_lighting;
        if prev.time_ms > 0 {
            next_sim.reset_and_seek(prev.time_ms);
        }
        // Preserve equipped sockets & active speech bubbles for surviving actors.
        for actor in &bundle.actors {
            for sock in prev.actor_sockets(&actor.id) {
                if sock.active_part_id.is_some() {
                    next_sim.apply_packet(HostPacket::SetSocketPart {
                        actor_id: actor.id.clone(),
                        socket_id: sock.id,
                        part_id: sock.active_part_id,
                    });
                }
            }
        }
        for b in prev.active_speech_bubbles() {
            if bundle.actors.iter().any(|a| a.id == b.actor_id) {
                next_sim.apply_packet(HostPacket::SetSpeechBubble {
                    actor_id: b.actor_id.clone(),
                    text: b.text.clone(),
                    emoji: b.emoji.clone(),
                    duration_ms: b.remaining_ms,
                });
            }
        }
    }
    next_sim
}

fn call_actor_place(session: &mut McpSession, args: &Value) -> Value {
    let actor_id = match args.get("actor_id").and_then(Value::as_str) {
        Some(id) if !id.trim().is_empty() => id.to_string(),
        _ => return tool_error("missing required string argument 'actor_id'"),
    };
    let rig_id = match args.get("rig_id").and_then(Value::as_str) {
        Some(id) if !id.trim().is_empty() => id.to_string(),
        _ => return tool_error("missing required string argument 'rig_id'"),
    };

    let Some(bundle) = session.bundle.as_mut() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    let limits = VoxletLimits::default();
    if bundle.actors.len() >= limits.max_actors {
        return tool_error(format!(
            "cannot place actor '{actor_id}': max_actors limit ({}) reached",
            limits.max_actors
        ));
    }
    if bundle.actors.iter().any(|a| a.id == actor_id) {
        return tool_error(format!(
            "actor '{actor_id}' already exists in active scene"
        ));
    }
    let Some(rig) = bundle.rigs.iter().find(|r| r.id == rig_id) else {
        return tool_error(format!("rig '{rig_id}' not found in active scene bundle"));
    };

    let position = match args.get("position") {
        Some(v) => match parse_vec3(v, "position") {
            Ok(p) => p,
            Err(e) => return tool_error(e),
        },
        None => [0.0, 0.0, bundle.environment.base_ground_z],
    };
    let yaw_rad = args
        .get("yaw_rad")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(0.0);
    let scale = args
        .get("scale")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).max(0.01))
        .unwrap_or(1.0);
    let clip_id = args
        .get("clip_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            rig.clips
                .first()
                .map(|c| c.id.clone())
                .unwrap_or_else(|| "idle".to_string())
        });
    let place_on_ground = args
        .get("place_on_ground")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut rules: Vec<SpatialPlacementRule> = Vec::new();
    if let Some(rel) = args.get("relative_to") {
        let Some(obj) = rel.as_object() else {
            return tool_error("'relative_to' must be an object");
        };
        let anchor_actor_id = match obj.get("anchor_actor_id").and_then(Value::as_str) {
            Some(id) if !id.trim().is_empty() => id.to_string(),
            _ => return tool_error("'relative_to.anchor_actor_id' must be a non-empty string"),
        };
        if !bundle.actors.iter().any(|a| a.id == anchor_actor_id) {
            return tool_error(format!(
                "anchor actor '{anchor_actor_id}' not found in active scene"
            ));
        }
        let offset = match obj.get("offset") {
            Some(v) => match parse_vec3(v, "relative_to.offset") {
                Ok(o) => o,
                Err(e) => return tool_error(e),
            },
            None => return tool_error("missing required 'relative_to.offset' [x, y, z]"),
        };
        let face_anchor = obj
            .get("face_anchor")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        rules.push(SpatialPlacementRule::RelativeTo {
            anchor_actor_id,
            offset,
            face_anchor,
        });
    }
    if place_on_ground {
        rules.push(SpatialPlacementRule::PlaceOnGround);
    }

    let outline_group = bundle
        .actors
        .iter()
        .map(|a| a.outline_group)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let surface_mode = if place_on_ground {
        SurfaceMode::Ground
    } else {
        SurfaceMode::Free3D
    };

    bundle.actors.push(SceneActorSpec {
        id: actor_id.clone(),
        role_tag: "placed_actor".to_string(),
        rig_id: rig_id.clone(),
        initial_position: position,
        initial_yaw: yaw_rad,
        scale,
        surface_mode,
        outline_group,
        palette_remap: Vec::new(),
        visual_overrides: Vec::new(),
        behavior: ActorBehavior::Stationary {
            clip_id: clip_id.clone(),
            phase_offset_ms: 0,
        },
    });

    if !rules.is_empty() {
        resolve_recipe_spatial_rules(
            bundle,
            &[ActorPlacementSpec {
                actor_id: actor_id.clone(),
                rules,
            }],
            &[],
        );
    }

    let placed = bundle
        .actors
        .last()
        .expect("just-pushed actor must exist");
    let final_pos = placed.initial_position;
    let final_yaw = placed.initial_yaw;
    let final_scale = placed.scale;
    let aabb = estimate_actor_aabb(bundle, placed);

    let next_sim = rebuild_sim_preserving_state(bundle, session.sim.as_ref());
    session.sim = Some(next_sim);

    tool_text_ok(json!({
        "actor_id": actor_id,
        "rig_id": rig_id,
        "position": final_pos,
        "yaw_rad": final_yaw,
        "scale": final_scale,
        "clip_id": clip_id,
        "aabb": aabb
    }))
}

fn call_actor_update(session: &mut McpSession, args: &Value) -> Value {
    let actor_id = match args.get("actor_id").and_then(Value::as_str) {
        Some(id) if !id.trim().is_empty() => id.to_string(),
        _ => return tool_error("missing required string argument 'actor_id'"),
    };
    let Some(bundle) = session.bundle.as_mut() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    let new_pos = match args.get("position") {
        Some(v) => match parse_vec3(v, "position") {
            Ok(p) => Some(p),
            Err(e) => return tool_error(e),
        },
        None => None,
    };
    let new_yaw = args.get("yaw_rad").and_then(Value::as_f64).map(|v| v as f32);
    let new_scale = args.get("scale").and_then(Value::as_f64).map(|v| v as f32);
    let new_clip = args.get("clip_id").and_then(Value::as_str).map(str::to_string);

    let Some(actor) = bundle.actors.iter_mut().find(|a| a.id == actor_id) else {
        return tool_error(format!("actor '{actor_id}' not found in active scene"));
    };

    if let Some(pos) = new_pos {
        actor.initial_position = pos;
    }
    if let Some(yaw) = new_yaw {
        actor.initial_yaw = yaw;
    }
    if let Some(scale) = new_scale {
        actor.scale = scale.max(0.01);
    }
    let mut warnings: Vec<String> = Vec::new();
    if let Some(ref cid) = new_clip {
        match &mut actor.behavior {
            ActorBehavior::Stationary { clip_id, .. } => {
                *clip_id = cid.clone();
            }
            ActorBehavior::SplinePatrol { walk_clip_id, .. } => {
                *walk_clip_id = cid.clone();
            }
            _ => {
                warnings.push(format!(
                    "actor '{}' uses non-stationary behavior; clip_id '{}' applied to runtime playback only",
                    actor.id, cid
                ));
            }
        }
    }

    let updated_json = json!({
        "actor_id": actor.id,
        "position": actor.initial_position,
        "yaw_rad": actor.initial_yaw,
        "scale": actor.scale,
        "clip_id": new_clip,
        "warnings": warnings
    });

    let mut next_sim = rebuild_sim_preserving_state(bundle, session.sim.as_ref());
    if let Some(cid) = new_clip {
        next_sim.apply_packet(HostPacket::PlayActorClip {
            actor_id,
            clip_id: cid,
        });
    }
    session.sim = Some(next_sim);
    tool_text_ok(updated_json)
}

fn call_camera_frame(session: &mut McpSession, args: &Value) -> Value {
    let (Some(bundle), Some(sim)) = (session.bundle.as_ref(), session.sim.as_mut()) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    if let Some(preset_id) = args.get("preset_id").and_then(Value::as_str) {
        let Some(preset) = bundle.camera_presets.iter().find(|p| p.id == preset_id) else {
            return tool_error(format!("camera preset '{preset_id}' not found"));
        };
        sim.camera = preset.into();
        sim.tour_playing = false;
    }

    if let Some(v) = args.get("target") {
        match parse_vec3(v, "target") {
            Ok(t) => {
                sim.camera.target.x = t[0];
                sim.camera.target.y = t[1];
                sim.camera.target.z = t[2];
            }
            Err(e) => return tool_error(e),
        }
        sim.tour_playing = false;
    }
    if let Some(yaw) = args.get("yaw_rad").and_then(Value::as_f64) {
        sim.camera.yaw_rad = yaw as f32;
        sim.tour_playing = false;
    }
    if let Some(pitch) = args.get("pitch_rad").and_then(Value::as_f64) {
        sim.camera.pitch_rad = (pitch as f32).clamp(-1.45, 1.45);
        sim.tour_playing = false;
    }
    if let Some(h) = args.get("ortho_height_voxels").and_then(Value::as_f64) {
        sim.camera.ortho_height_voxels = (h as f32).clamp(4.0, 2000.0);
        sim.tour_playing = false;
    }

    tool_text_ok(json!({
        "target": sim.camera.target.to_array(),
        "yaw_rad": sim.camera.yaw_rad,
        "pitch_rad": sim.camera.pitch_rad,
        "ortho_height_voxels": sim.camera.ortho_height_voxels
    }))
}

fn call_camera_frame_object(session: &mut McpSession, args: &Value) -> Value {
    let (Some(bundle), Some(sim)) = (session.bundle.as_ref(), session.sim.as_mut()) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    let requested_ids: Option<Vec<String>> = match args.get("actor_ids") {
        Some(v) => {
            let Some(arr) = v.as_array() else {
                return tool_error("'actor_ids' must be an array of actor ID strings");
            };
            let mut ids = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return tool_error("each entry in 'actor_ids' must be a string");
                };
                ids.push(s.to_string());
            }
            if ids.is_empty() { None } else { Some(ids) }
        }
        None => None,
    };

    let mut framed_ids: Vec<String> = Vec::new();
    let mut union_aabb: Option<WorldAabb> = None;
    if let Some(ids) = requested_ids {
        for id in &ids {
            let Some(actor) = bundle.actors.iter().find(|a| a.id == *id) else {
                return tool_error(format!("actor '{id}' not found in active scene"));
            };
            let b = estimate_actor_aabb(bundle, actor);
            union_aabb = Some(match union_aabb {
                Some(acc) => acc.union(&b),
                None => b,
            });
            framed_ids.push(actor.id.clone());
        }
    } else {
        for actor in &bundle.actors {
            let b = estimate_actor_aabb(bundle, actor);
            union_aabb = Some(match union_aabb {
                Some(acc) => acc.union(&b),
                None => b,
            });
            framed_ids.push(actor.id.clone());
        }
    }

    let target_box = union_aabb.unwrap_or(WorldAabb {
        min: bundle.environment.world_min,
        max: bundle.environment.world_max,
    });
    let yaw = args
        .get("yaw_rad")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(sim.camera.yaw_rad);
    let pitch = args
        .get("pitch_rad")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).clamp(-1.45, 1.45))
        .unwrap_or(sim.camera.pitch_rad);
    let fill_ratio = args
        .get("fill_ratio")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).clamp(0.1, 0.98))
        .unwrap_or(0.72);
    let aspect = match args.get("aspect") {
        Some(Value::Number(n)) => n
            .as_f64()
            .map(|v| (v as f32).clamp(0.25, 4.0))
            .unwrap_or(16.0 / 9.0),
        Some(Value::String(s)) => match s.trim() {
            "16:9" => 16.0 / 9.0,
            "9:16" => 9.0 / 16.0,
            "1:1" => 1.0,
            "4:3" => 4.0 / 3.0,
            other => {
                if let Some((a, b)) = other.split_once(':') {
                    match (a.parse::<f32>(), b.parse::<f32>()) {
                        (Ok(w), Ok(h)) if w > 0.0 && h > 0.0 => (w / h).clamp(0.25, 4.0),
                        _ => return tool_error(format!("invalid aspect '{other}'")),
                    }
                } else {
                    return tool_error(format!("invalid aspect '{other}'"));
                }
            }
        },
        _ => 16.0 / 9.0,
    };
    let headroom_ratio = args
        .get("headroom_ratio")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).clamp(0.0, 0.5))
        .unwrap_or(0.10);

    let (sin_y, cos_y) = yaw.sin_cos();
    let (sin_p, cos_p) = pitch.sin_cos();
    let right = [cos_y, sin_y, 0.0f32];
    let fwd = [-sin_y * cos_p, cos_y * cos_p, -sin_p];
    let up = [
        right[1] * fwd[2] - right[2] * fwd[1],
        right[2] * fwd[0] - right[0] * fwd[2],
        right[0] * fwd[1] - right[1] * fwd[0],
    ];
    let mut center = target_box.center();
    let mut max_u = 0.0f32;
    let mut max_v = 0.0f32;
    for &x in &[target_box.min[0], target_box.max[0]] {
        for &y in &[target_box.min[1], target_box.max[1]] {
            for &z in &[target_box.min[2], target_box.max[2]] {
                let dx = x - center[0];
                let dy = y - center[1];
                let dz = z - center[2];
                let u = (dx * right[0] + dy * right[1] + dz * right[2]).abs();
                let v = (dx * up[0] + dy * up[1] + dz * up[2]).abs();
                max_u = max_u.max(u);
                max_v = max_v.max(v);
            }
        }
    }
    let need_h = ((max_v * 2.0) * (1.0 + headroom_ratio)).max(1.0) / fill_ratio;
    let need_w = (max_u * 2.0) / (fill_ratio * aspect);
    let ortho_h = need_h.max(need_w).clamp(16.0, 1600.0);
    // Shift camera target gently upward when headroom is requested so bubbles/particles sit inside the top edge.
    let headroom_shift = max_v * headroom_ratio * 0.65;
    center[0] += up[0] * headroom_shift;
    center[1] += up[1] * headroom_shift;
    center[2] += up[2] * headroom_shift;

    sim.camera.target = center.into();
    sim.camera.yaw_rad = yaw;
    sim.camera.pitch_rad = pitch;
    sim.camera.ortho_height_voxels = ortho_h;
    sim.tour_playing = false;

    tool_text_ok(json!({
        "target": sim.camera.target.to_array(),
        "yaw_rad": sim.camera.yaw_rad,
        "pitch_rad": sim.camera.pitch_rad,
        "ortho_height_voxels": sim.camera.ortho_height_voxels,
        "fill_ratio": fill_ratio,
        "aspect": aspect,
        "headroom_ratio": headroom_ratio,
        "actor_ids": framed_ids,
        "aabb": target_box
    }))
}

fn call_render_view(session: &mut McpSession, args: &Value) -> Value {
    let (Some(bundle), Some(sim)) = (session.bundle.as_ref(), session.sim.as_mut()) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    let width = args
        .get("width")
        .and_then(Value::as_u64)
        .unwrap_or(640)
        .clamp(16, 4096) as u32;
    let height = args
        .get("height")
        .and_then(Value::as_u64)
        .unwrap_or(360)
        .clamp(16, 4096) as u32;
    let upscale = args
        .get("upscale")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .clamp(1, 8) as u32;
    let diag_views = args
        .get("diag_views")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let overlay_grid = args
        .get("overlay_grid")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if let Some(nb) = args.get("night_blend").and_then(Value::as_f64) {
        sim.apply_packet(HostPacket::SetNightBlend { value: nb as f32 });
    }
    if let Some(t) = args.get("time_ms").and_then(Value::as_u64) {
        sim.reset_and_seek(t);
    }

    if session.renderer.is_none() {
        let mut renderer = match VoxletGpuRenderer::new_headless(upscale) {
            Ok(r) => r,
            Err(e) => return tool_error(format!("failed initializing headless GPU renderer: {e}")),
        };
        renderer.upload_bundle(bundle);
        session.renderer = Some(renderer);
    } else if let Some(renderer) = session.renderer.as_mut() {
        renderer.set_pixel_upscale(upscale);
    }

    let renderer = match session.renderer.as_mut() {
        Some(r) => r,
        None => return tool_error("renderer initialization failed"),
    };

    if diag_views {
        let sheet = match render_diag_6views_image(bundle, renderer, sim, sim.time_ms) {
            Ok(img) => img,
            Err(e) => return tool_error(format!("diagnostic 6-view render failed: {e}")),
        };
        let mut png_bytes = Vec::new();
        if let Err(e) = PngEncoder::new(&mut png_bytes).write_image(
            sheet.as_raw(),
            sheet.width(),
            sheet.height(),
            ExtendedColorType::Rgba8,
        ) {
            return tool_error(format!("PNG encode failed: {e}"));
        }
        let b64 = encode_base64(&png_bytes);
        let stats_json = json!({
            "diag_views": true,
            "overlay_grid": true,
            "width": sheet.width(),
            "height": sheet.height(),
            "upscale": upscale,
            "png_bytes": png_bytes.len(),
            "time_ms": sim.time_ms,
            "night_blend": sim.night_blend
        });
        let stats_text =
            serde_json::to_string_pretty(&stats_json).unwrap_or_else(|_| stats_json.to_string());
        return json!({
            "content": [
                { "type": "text", "text": stats_text },
                { "type": "image", "data": b64, "mimeType": "image/png" }
            ],
            "isError": false
        });
    }

    let timestamps_ms: Option<Vec<u64>> = args.get("timestamps_ms").and_then(|v| {
        v.as_array().map(|arr| {
            arr.iter()
                .filter_map(Value::as_u64)
                .take(8)
                .collect::<Vec<_>>()
        })
    });

    if let Some(ts) = timestamps_ms.filter(|t| t.len() >= 2) {
        let panel_w = width.min(512);
        let panel_h = height.min(512);
        let total_w = panel_w * ts.len() as u32;
        let mut strip = RgbaImage::new(total_w, panel_h);
        for (idx, &t_ms) in ts.iter().enumerate() {
            sim.reset_and_seek(t_ms);
            let snap = sim.evaluate_snapshot();
            let (rgba, _) = match renderer.render_rgba8_frame(bundle, &snap, panel_w, panel_h) {
                Ok(res) => res,
                Err(e) => return tool_error(format!("GPU render failed at {t_ms}ms: {e}")),
            };
            let Some(tile) = RgbaImage::from_raw(panel_w, panel_h, rgba) else {
                return tool_error("failed wrapping filmstrip tile");
            };
            let x_off = idx as u32 * panel_w;
            for y in 0..panel_h {
                for x in 0..panel_w {
                    strip.put_pixel(x_off + x, y, *tile.get_pixel(x, y));
                }
            }
            if idx > 0 {
                for y in 0..panel_h {
                    strip.put_pixel(x_off, y, image::Rgba([42, 48, 62, 255]));
                    if x_off > 0 {
                        strip.put_pixel(x_off - 1, y, image::Rgba([22, 26, 36, 255]));
                    }
                }
            }
            draw_badge_label(&mut strip, x_off + 6, 6, &format!("{t_ms}MS"));
        }
        let mut png_bytes = Vec::new();
        if let Err(e) = PngEncoder::new(&mut png_bytes).write_image(
            strip.as_raw(),
            strip.width(),
            strip.height(),
            ExtendedColorType::Rgba8,
        ) {
            return tool_error(format!("PNG encode failed: {e}"));
        }
        let b64 = encode_base64(&png_bytes);
        let stats_json = json!({
            "diag_views": false,
            "contact_strip": true,
            "timestamps_ms": ts,
            "tile_width": panel_w,
            "tile_height": panel_h,
            "width": strip.width(),
            "height": strip.height(),
            "upscale": upscale,
            "png_bytes": png_bytes.len(),
            "night_blend": sim.night_blend
        });
        let stats_text =
            serde_json::to_string_pretty(&stats_json).unwrap_or_else(|_| stats_json.to_string());
        return json!({
            "content": [
                { "type": "text", "text": stats_text },
                { "type": "image", "data": b64, "mimeType": "image/png" }
            ],
            "isError": false
        });
    }

    let snapshot = sim.evaluate_snapshot();
    let (mut rgba, stats) = match renderer.render_rgba8_frame(bundle, &snapshot, width, height) {
        Ok(res) => res,
        Err(e) => return tool_error(format!("GPU render failed: {e}")),
    };

    if overlay_grid {
        let Some(mut img) = RgbaImage::from_raw(width, height, rgba) else {
            return tool_error("failed wrapping rendered RGBA8 buffer for grid overlay");
        };
        let report = inspect_world_bundle(bundle);
        draw_world_overlay_on_view(
            &mut img,
            0,
            0,
            width,
            height,
            bundle,
            &snapshot.camera,
            &report,
        );
        rgba = img.into_raw();
    }

    let mut png_bytes = Vec::new();
    if let Err(e) = PngEncoder::new(&mut png_bytes).write_image(
        &rgba,
        width,
        height,
        ExtendedColorType::Rgba8,
    ) {
        return tool_error(format!("PNG encode failed: {e}"));
    }
    let b64 = encode_base64(&png_bytes);
    let stats_json = json!({
        "diag_views": false,
        "overlay_grid": overlay_grid,
        "width": width,
        "height": height,
        "upscale": upscale,
        "virtual_width": stats.virtual_width,
        "virtual_height": stats.virtual_height,
        "visible_chunks": stats.visible_chunks,
        "total_chunks": stats.total_chunks,
        "brick_instances": stats.brick_instances,
        "card_instances": stats.card_instances,
        "surfel_instances": stats.surfel_instances,
        "active_surfels": stats.active_surfels,
        "png_bytes": png_bytes.len(),
        "time_ms": sim.time_ms,
        "night_blend": sim.night_blend
    });
    let stats_text =
        serde_json::to_string_pretty(&stats_json).unwrap_or_else(|_| stats_json.to_string());

    json!({
        "content": [
            {
                "type": "text",
                "text": stats_text
            },
            {
                "type": "image",
                "data": b64,
                "mimeType": "image/png"
            }
        ],
        "isError": false
    })
}

fn call_convert_asset(session: &mut McpSession, args: &Value) -> Value {
    let input_path = match args.get("input_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => Path::new(p),
        _ => return tool_error("missing required string argument 'input_path'"),
    };
    let out_vxc_path = match args.get("out_vxc_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => Path::new(p),
        _ => return tool_error("missing required string argument 'out_vxc_path'"),
    };
    let load_into_session = args
        .get("load_into_session")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let bytes = match fs::read(input_path) {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed reading '{}': {e}", input_path.display())),
    };

    let default_id = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("converted_asset");
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_id)
        .to_string();

    if let Some(parent) = out_vxc_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                return tool_error(format!(
                    "failed creating output directory '{}': {e}",
                    parent.display()
                ));
            }
        }
    }

    let ext = input_path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if ext == "glb" || ext == "vrm" || ext == "obj" {
        let resolution = args
            .get("resolution")
            .and_then(Value::as_u64)
            .unwrap_or(256)
            .clamp(16, 384) as u16;
        let rep = match args
            .get("representation")
            .and_then(Value::as_str)
            .unwrap_or("sparse_voxel")
        {
            "sparse_voxel" | "sparse-voxel" => MeshRepresentation::SparseVoxel,
            "surfel" => MeshRepresentation::Surfel,
            other => {
                return tool_error(format!(
                    "invalid representation '{other}' (expected sparse_voxel|surfel)"
                ));
            }
        };
        let surfel_outline = args
            .get("surfel_outline")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let retarget_presets = args
            .get("retarget_presets")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let attach_modular_sockets = args
            .get("attach_modular_sockets")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let (vxc_bytes, dims, active_voxels, occupancy_pct) =
            if ext == "obj" || attach_modular_sockets {
                let tmp_dir = std::env::temp_dir().join(format!(
                    "voxlet_mcp_mesh_{}_{}",
                    std::process::id(),
                    id
                ));
                let _ = fs::create_dir_all(&tmp_dir);
                let pack_path = tmp_dir.join(format!("{id}.vxpack"));
                let scene_path = tmp_dir.join("scene.json");
                let anim_opts = BakeAnimOptions {
                    representation: rep,
                    surfel_outline,
                    retarget_presets,
                    attach_modular_sockets,
                    ..BakeAnimOptions::default()
                };
                let report = match bake_mesh_file_with_anim_options(
                    input_path,
                    &pack_path,
                    Some(&scene_path),
                    &id,
                    resolution,
                    &anim_opts,
                ) {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = fs::remove_dir_all(&tmp_dir);
                        return tool_error(format!("3D mesh bake failed: {e}"));
                    }
                };
                let compiled = match load_or_compile_world(&scene_path.display().to_string()) {
                    Ok(b) => b,
                    Err(e) => {
                        let _ = fs::remove_dir_all(&tmp_dir);
                        return tool_error(format!("failed compiling baked scene: {e}"));
                    }
                };
                let _ = fs::remove_dir_all(&tmp_dir);
                let encoded = match compiled.encode_vxc() {
                    Ok(b) => b,
                    Err(e) => return tool_error(format!("failed encoding .vxc: {e}")),
                };
                (
                    encoded,
                    report.brick_dims,
                    report.active_voxels,
                    report.occupancy_ratio * 100.0,
                )
            } else {
                let (encoded, report) = match convert_glb_bytes_to_vxc_with_representation(
                    &bytes,
                    &id,
                    resolution,
                    rep,
                    surfel_outline,
                    retarget_presets,
                ) {
                    Ok(res) => res,
                    Err(e) => return tool_error(format!("GLB/VRM conversion failed: {e}")),
                };
                (
                    encoded,
                    report.dims,
                    report.active_voxels,
                    report.occupancy_pct,
                )
            };

        if let Err(e) = fs::write(out_vxc_path, &vxc_bytes) {
            return tool_error(format!(
                "failed writing '{}': {e}",
                out_vxc_path.display()
            ));
        }
        if load_into_session {
            if let Ok(bundle) = VoxletWorldBundle::decode_vxc(&vxc_bytes, &VoxletLimits::default()) {
                if let Some(renderer) = session.renderer.as_mut() {
                    renderer.upload_bundle(&bundle);
                }
                session.sim = Some(VoxletSimulation::new(bundle.clone()));
                session.bundle = Some(bundle);
                session.source_path = Some(out_vxc_path.display().to_string());
            }
        }
        tool_text_ok(json!({
            "kind": if rep == MeshRepresentation::Surfel { "surfel" } else { "mesh" },
            "representation": if rep == MeshRepresentation::Surfel { "surfel" } else { "sparse_voxel" },
            "surfel_outline": surfel_outline,
            "retarget_presets": retarget_presets,
            "attach_modular_sockets": attach_modular_sockets,
            "loaded": load_into_session,
            "id": id,
            "out_vxc_path": out_vxc_path.display().to_string(),
            "dims": dims,
            "active_voxels": active_voxels,
            "occupancy_pct": occupancy_pct,
            "vxc_bytes": vxc_bytes.len()
        }))
    } else if args.get("grid").is_some()
        || args
            .get("auto_slice")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        let grid = match args.get("grid").and_then(Value::as_str) {
            Some(g) => {
                let parts: Vec<&str> = g.split(['x', 'X']).collect();
                if parts.len() != 2 {
                    return tool_error(format!("invalid grid '{g}' (expected 'COLSxROWS', e.g. '4x2')"));
                }
                let cols = parts[0]
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("invalid grid cols in '{g}'"));
                let rows = parts[1]
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| format!("invalid grid rows in '{g}'"));
                match (cols, rows) {
                    (Ok(c), Ok(r)) if c > 0 && r > 0 => Some((c, r)),
                    _ => return tool_error(format!("invalid grid '{g}'")),
                }
            }
            None => None,
        };
        let clips = match args.get("clips").and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => match parse_clip_specs(s) {
                Ok(c) => c,
                Err(e) => return tool_error(format!("invalid clips '{s}': {e}")),
            },
            _ => Vec::new(),
        };
        let tmp_dir = std::env::temp_dir().join(format!(
            "voxlet_mcp_sheet_{}_{}",
            std::process::id(),
            id
        ));
        let pack_dir = tmp_dir.join("pack");
        let scene_dir = tmp_dir.join("scene");
        let opts = DissectSpriteOptions {
            id: id.clone(),
            grid,
            auto_slice: args
                .get("auto_slice")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            target_height: args
                .get("target_height")
                .and_then(Value::as_u64)
                .unwrap_or(128)
                .max(8) as u32,
            clips,
            fps: args
                .get("fps")
                .and_then(Value::as_f64)
                .unwrap_or(6.0)
                .max(0.5) as f32,
            bg_tolerance: args
                .get("bg_tolerance")
                .and_then(Value::as_f64)
                .unwrap_or(38.0)
                .max(0.0) as f32,
            ..DissectSpriteOptions::default()
        };
        let rep = match dissect_spritesheet_to_pack(
            input_path,
            &pack_dir,
            Some(scene_dir.as_path()),
            &opts,
        ) {
            Ok(r) => r,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp_dir);
                return tool_error(format!("spritesheet dissection failed: {e}"));
            }
        };
        let scene_path = scene_dir.join("scene.json");
        let compiled = match load_or_compile_world(&scene_path.display().to_string()) {
            Ok(b) => b,
            Err(e) => {
                let _ = fs::remove_dir_all(&tmp_dir);
                return tool_error(format!("failed compiling spritesheet scene: {e}"));
            }
        };
        let _ = fs::remove_dir_all(&tmp_dir);
        let vxc_bytes = match compiled.encode_vxc() {
            Ok(b) => b,
            Err(e) => return tool_error(format!("failed encoding spritesheet .vxc: {e}")),
        };
        if let Err(e) = fs::write(out_vxc_path, &vxc_bytes) {
            return tool_error(format!("failed writing '{}': {e}", out_vxc_path.display()));
        }
        if load_into_session {
            if let Some(renderer) = session.renderer.as_mut() {
                renderer.upload_bundle(&compiled);
            }
            session.sim = Some(VoxletSimulation::new(compiled.clone()));
            session.bundle = Some(compiled);
            session.source_path = Some(out_vxc_path.display().to_string());
        }
        tool_text_ok(json!({
            "kind": "spritesheet",
            "loaded": load_into_session,
            "id": id,
            "out_vxc_path": out_vxc_path.display().to_string(),
            "frame_count": rep.frame_count,
            "frame_size": rep.frame_size,
            "clips": rep.clip_ids,
            "vxc_bytes": vxc_bytes.len()
        }))
    } else {
        let mode = match args.get("mode").and_then(Value::as_str).unwrap_or("contrast") {
            "contrast" => PixelDownscaleMode::Contrast,
            "lanczos" => PixelDownscaleMode::Lanczos,
            "nearest" => PixelDownscaleMode::Nearest,
            "center" => PixelDownscaleMode::Center,
            other => {
                return tool_error(format!(
                    "invalid pixelize mode '{other}' (expected contrast|lanczos|nearest|center)"
                ));
            }
        };
        let mut opts = ImageConvertOptions {
            id: id.clone(),
            pixelize: PixelizeConfig {
                mode,
                ..PixelizeConfig::default()
            },
            ..ImageConvertOptions::default()
        };
        if let Some(th) = args.get("target_height").and_then(Value::as_u64) {
            opts.pixelize.target_height = Some(th.max(8) as u32);
        }
        if let Some(oe) = args.get("outline_expand").and_then(Value::as_f64) {
            opts.pixelize.outline_expand = (oe as f32).clamp(0.0, 1.0);
        }
        if let Some(pc) = args.get("palette_colors").and_then(Value::as_u64) {
            opts.pixelize.palette_colors = Some(pc.clamp(2, 256) as u16);
        }
        if let Some(ds) = args.get("dither_strength").and_then(Value::as_f64) {
            opts.pixelize.dither_strength = (ds as f32).clamp(0.0, 1.0);
        }
        if let Some(bt) = args.get("bg_tolerance").and_then(Value::as_f64) {
            opts.pixelize.bg_tolerance = (bt as f32).max(0.0);
        }

        let (vxc_bytes, report) = match convert_image_bytes_to_vxc(&bytes, &opts) {
            Ok(res) => res,
            Err(e) => return tool_error(format!("image conversion failed: {e}")),
        };
        if let Err(e) = fs::write(out_vxc_path, &vxc_bytes) {
            return tool_error(format!(
                "failed writing '{}': {e}",
                out_vxc_path.display()
            ));
        }
        if load_into_session {
            if let Ok(bundle) = VoxletWorldBundle::decode_vxc(&vxc_bytes, &VoxletLimits::default()) {
                if let Some(renderer) = session.renderer.as_mut() {
                    renderer.upload_bundle(&bundle);
                }
                session.sim = Some(VoxletSimulation::new(bundle.clone()));
                session.bundle = Some(bundle);
                session.source_path = Some(out_vxc_path.display().to_string());
            }
        }
        tool_text_ok(json!({
            "kind": "sprite",
            "loaded": load_into_session,
            "id": id,
            "out_vxc_path": out_vxc_path.display().to_string(),
            "width": report.width,
            "height": report.height,
            "opaque_pixels": report.opaque_pixels,
            "vxc_bytes": report.vxc_bytes
        }))
    }
}

fn call_craft_pixel(session: &mut McpSession, args: &Value) -> Value {
    let recipe: PixelGridRecipe = match serde_json::from_value(args.clone()) {
        Ok(r) => r,
        Err(e) => return tool_error(format!("invalid pixel-grid recipe: {e}")),
    };
    let out_vxc_path = args.get("out_vxc_path").and_then(Value::as_str);
    let load_into_session = args
        .get("load_into_session")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let (vxc_bytes, rep) = match craft_pixel_grid_to_vxc(&recipe) {
        Ok(res) => res,
        Err(e) => return tool_error(format!("craft_pixel failed: {e}")),
    };
    if let Some(path_str) = out_vxc_path {
        let p = Path::new(path_str);
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = fs::create_dir_all(parent) {
                    return tool_error(format!("failed creating '{}': {e}", parent.display()));
                }
            }
        }
        if let Err(e) = fs::write(p, &vxc_bytes) {
            return tool_error(format!("failed writing '{}': {e}", p.display()));
        }
    }

    let bundle = match VoxletWorldBundle::decode_vxc(&vxc_bytes, &VoxletLimits::default()) {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed decoding compiled .vxc: {e}")),
    };
    let sprite_qa = evaluate_sprite_qa(&bundle);
    if load_into_session {
        if let Some(renderer) = session.renderer.as_mut() {
            renderer.upload_bundle(&bundle);
        }
        session.sim = Some(VoxletSimulation::new(bundle.clone()));
        session.bundle = Some(bundle);
        session.source_path = out_vxc_path
            .map(str::to_string)
            .or_else(|| Some(format!("memory://craft-pixel/{}", recipe.id)));
    }

    tool_text_ok(json!({
        "kind": "pixel_grid",
        "id": recipe.id,
        "out_vxc_path": out_vxc_path,
        "loaded": load_into_session,
        "frame_count": rep.frame_count,
        "frame_size": rep.frame_size,
        "clip_ids": rep.clip_ids,
        "vxc_bytes": vxc_bytes.len(),
        "sprite_qa": sprite_qa
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list() {
        let mut session = McpSession::default();

        let init_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": MCP_PROTOCOL_VERSION }
            }),
        )
        .expect("initialize should return a response");
        assert_eq!(init_resp["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert!(init_resp["result"]["capabilities"]["tools"].is_object());

        let notif_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
        );
        assert!(notif_resp.is_none());

        let ping_resp = handle_mcp_request(
            &mut session,
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
        )
        .expect("ping should return a response");
        assert_eq!(ping_resp["id"], 2);

        let list_resp = handle_mcp_request(
            &mut session,
            &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
        )
        .expect("tools/list should return a response");
        let tools = list_resp["result"]["tools"]
            .as_array()
            .expect("tools must be array");
        assert_eq!(tools.len(), 25);
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        for name in loop_tools::NAMES {
            assert!(names.contains(&name), "missing MCP loop tool '{name}'");
        }
        for name in video::NAMES {
            assert!(names.contains(&name), "missing MCP tool '{name}'");
        }
        for expected in [
            "voxlet_load_scene",
            "voxlet_scene_graph",
            "voxlet_validate",
            "voxlet_actor_place",
            "voxlet_actor_update",
            "voxlet_camera_frame",
            "voxlet_camera_frame_object",
            "voxlet_render_view",
            "voxlet_convert_asset",
            "voxlet_craft_pixel",
        ] {
            assert!(names.contains(&expected), "missing MCP tool '{expected}'");
        }
    }

    #[test]
    fn mcp_craft_pixel_compiles_loads_and_passes_sprite_qa() {
        let mut session = McpSession::default();
        let resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 31,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_craft_pixel",
                    "arguments": {
                        "id": "spark_crown",
                        "mirror_x": true,
                        "auto_outline": "#18202c",
                        "palette": { "G": "#fbbf24", "C": "#5eead4" },
                        "frames": [
                            [".G..", "GGGG", "GGCG", "GGGG"],
                            ["G...", "GGGG", "GGCG", "GGGG"]
                        ]
                    }
                }
            }),
        )
        .expect("craft_pixel response");
        assert_eq!(resp["result"]["isError"], false);
        let payload: Value =
            serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(payload["frame_count"], 2);
        assert_eq!(payload["loaded"], true);
        assert_eq!(payload["sprite_qa"]["passed"], true);
        assert!(session.bundle.is_some());
    }

    #[test]
    fn mcp_actor_place_and_camera_frame_object() {
        let scene_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/scenes/deepseek-whale-stage/scene.json");
        if !scene_path.exists() {
            return;
        }

        let mut session = McpSession::default();
        let load_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 20,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_load_scene",
                    "arguments": { "path": scene_path.display().to_string() }
                }
            }),
        )
        .expect("load response");
        assert_eq!(load_resp["result"]["isError"], false);

        let rig_id = session.bundle.as_ref().unwrap().rigs[0].id.clone();

        // Reject duplicate actor_id
        let dup_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 21,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_actor_place",
                    "arguments": { "actor_id": "hero_sprite", "rig_id": rig_id }
                }
            }),
        )
        .expect("dup response");
        assert_eq!(dup_resp["result"]["isError"], true);

        // Reject missing rig_id
        let bad_rig_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 22,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_actor_place",
                    "arguments": { "actor_id": "ghost", "rig_id": "nonexistent_rig" }
                }
            }),
        )
        .expect("bad rig response");
        assert_eq!(bad_rig_resp["result"]["isError"], true);

        // Place actor relative to hero_sprite, facing anchor, snapped to ground
        let place_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 23,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_actor_place",
                    "arguments": {
                        "actor_id": "companion_whale",
                        "rig_id": rig_id,
                        "scale": 0.75,
                        "place_on_ground": true,
                        "relative_to": {
                            "anchor_actor_id": "hero_sprite",
                            "offset": [16.0, 0.0, 10.0],
                            "face_anchor": true
                        }
                    }
                }
            }),
        )
        .expect("place response");
        assert_eq!(place_resp["result"]["isError"], false);
        let placed: Value =
            serde_json::from_str(place_resp["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        let pos = placed["position"].as_array().unwrap();
        let ground_z = session.bundle.as_ref().unwrap().environment.base_ground_z as f64;
        assert!((pos[0].as_f64().unwrap() - 16.0).abs() < 1e-3);
        assert!((pos[2].as_f64().unwrap() - ground_z).abs() < 1e-3);
        let yaw = placed["yaw_rad"].as_f64().unwrap();
        assert!((yaw.abs() - std::f64::consts::PI).abs() < 1e-3);
        assert!(placed["aabb"]["min"].as_array().is_some());
        assert!(placed["aabb"]["max"].as_array().is_some());

        // Frame only the newly placed companion actor
        let frame_one = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 24,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_camera_frame_object",
                    "arguments": {
                        "actor_ids": ["companion_whale"],
                        "yaw_rad": 0.25,
                        "pitch_rad": 0.35,
                        "fill_ratio": 0.72
                    }
                }
            }),
        )
        .expect("frame_one response");
        assert_eq!(frame_one["result"]["isError"], false);
        let f1: Value =
            serde_json::from_str(frame_one["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        let target1 = f1["target"].as_array().unwrap();
        assert!((target1[0].as_f64().unwrap() - 16.0).abs() < 1.0);
        assert!((f1["yaw_rad"].as_f64().unwrap() - 0.25).abs() < 1e-4);
        let h_single = f1["ortho_height_voxels"].as_f64().unwrap();
        assert!(h_single >= 16.0);

        // Frame all actors (omitting actor_ids)
        let frame_all = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 25,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_camera_frame_object",
                    "arguments": {}
                }
            }),
        )
        .expect("frame_all response");
        assert_eq!(frame_all["result"]["isError"], false);
        let f_all: Value =
            serde_json::from_str(frame_all["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(f_all["actor_ids"].as_array().unwrap().len(), 2);
        let target_all = f_all["target"].as_array().unwrap();
        assert!(
            target_all[0].as_f64().unwrap() > 1.0 && target_all[0].as_f64().unwrap() < 15.0,
            "union target X should be centered between hero_sprite and companion_whale: {target_all:?}"
        );

        // Unknown actor_id returns error
        let frame_bad = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 26,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_camera_frame_object",
                    "arguments": { "actor_ids": ["no_such_actor"] }
                }
            }),
        )
        .expect("frame_bad response");
        assert_eq!(frame_bad["result"]["isError"], true);
    }

    #[test]
    fn mcp_load_graph_update_and_validate() {
        let scene_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/scenes/deepseek-whale-stage/scene.json");
        if !scene_path.exists() {
            return;
        }

        let mut session = McpSession::default();
        let load_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_load_scene",
                    "arguments": { "path": scene_path.display().to_string() }
                }
            }),
        )
        .expect("load response");
        assert_eq!(load_resp["result"]["isError"], false);

        let res_list = handle_mcp_request(
            &mut session,
            &json!({ "jsonrpc": "2.0", "id": 11, "method": "resources/list" }),
        )
        .expect("resources/list response");
        assert_eq!(res_list["result"]["resources"][0]["uri"], SCENE_GRAPH_URI);

        let update_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 12,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_actor_update",
                    "arguments": { "actor_id": "hero_sprite", "yaw_rad": 0.45 }
                }
            }),
        )
        .expect("actor update response");
        assert_eq!(update_resp["result"]["isError"], false);

        let validate_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 13,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_validate",
                    "arguments": { "strict_spatial": false }
                }
            }),
        )
        .expect("validate response");
        assert_eq!(validate_resp["result"]["isError"], false);
        let val_text = validate_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        let val_json: Value = serde_json::from_str(val_text).unwrap();
        assert_eq!(val_json["valid"], true);

        let graph_resp = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc": "2.0",
                "id": 14,
                "method": "tools/call",
                "params": {
                    "name": "voxlet_scene_graph",
                    "arguments": {}
                }
            }),
        )
        .expect("scene graph response");
        assert_eq!(graph_resp["result"]["isError"], false);
        let graph_text = graph_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        let graph_json: Value = serde_json::from_str(graph_text).unwrap();
        assert!(graph_json["scene_graph"]["nodes"].as_array().is_some());
        assert!(graph_json["scene_graph"]["edges"].as_array().is_some());
        assert!(graph_json["camera_framing"].as_array().is_some());
        let actor_node = graph_json["scene_graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "hero_sprite")
            .expect("hero_sprite node in scene graph");
        let yaw = actor_node["yaw_rad"].as_f64().unwrap();
        assert!((yaw - 0.45).abs() < 1e-4, "expected updated yaw 0.45, got {yaw}");
    }
}
