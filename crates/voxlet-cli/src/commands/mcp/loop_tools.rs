//! Closed-loop MCP tools for saving scenes, editing/importing actors & packs, driving
//! HostPackets (including GPU persistent particles), running Sprite QA filmstrips,
//! and exporting deterministic videos, plus MCP schema resources & workflow prompts.

use std::fs;
use std::path::{Path, PathBuf};

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde_json::{json, Value};
use voxlet_compiler::{load_asset_pack, recipe::Assets, validate_world_bundle};
use voxlet_format::{
    AspectPreset, BundleMetadata, CameraPreset, EnvironmentSpec, MaterialPalette, MaterialSlot,
    StoryboardSequence, VoxletLimits, VoxletWorldBundle,
};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;

use super::{
    encode_base64, placement, rebuild_sim_preserving_state, tool_error, tool_text_ok, McpSession,
};
use crate::commands::render_qa::{evaluate_sprite_qa, render_sprite_filmstrip};
use crate::commands::render_video::{render_bundle_video, RenderVideoRequest, VideoClock};
use crate::commands::{bundle_summary_json, is_asset_pack_target, load_or_compile_world, schema};

#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod receipt_tests;
mod receipts;

pub(super) const NAMES: [&str; 8] = [
    "voxlet_new_scene",
    "voxlet_save_scene",
    "voxlet_actor_remove",
    "voxlet_import_pack",
    "voxlet_observe_actors",
    "voxlet_send_packet",
    "voxlet_sprite_qa",
    "voxlet_render_video",
];

pub(super) fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "voxlet_new_scene",
            "description": "Create and load a clean empty Voxlet stage directly in the active MCP session (ready for voxlet_import_pack, voxlet_actor_place, voxlet_camera_frame_object, and voxlet_save_scene without borrowing an existing scene).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Scene bundle ID (default 'untitled-stage')." },
                    "title": { "type": "string", "description": "Human-readable scene title." },
                    "sky_day_hex": { "type": "string", "description": "Daylight backdrop hex color (e.g. '#dce3ec')." },
                    "sky_night_hex": { "type": "string", "description": "Night backdrop hex color (e.g. '#222838')." },
                    "night_blend": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Initial day/night blend (default 0.0)." },
                    "base_ground_z": { "type": "number", "description": "Ground plane elevation in voxels (default 0.0)." },
                    "world_half_extent": { "type": "number", "minimum": 16.0, "maximum": 1000.0, "description": "Half-width/depth of the stage bounds in voxels (default 160.0)." }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_save_scene",
            "description": "Validate and export the active MCP session scene (persisting bundle assets, placed/updated/removed actors, imported packs, camera preset, and runtime state like equipped sockets, active clips, and night_blend) as a compressed .vxc bundle.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "out_vxc_path": { "type": "string", "description": "Destination .vxc file path." },
                    "save_camera": { "type": "boolean", "description": "When true (default), persist the current simulation camera as the default/named camera preset before saving." },
                    "camera_preset_id": { "type": "string", "description": "Optional preset ID to create/update when save_camera is true (defaults to first preset or 'mcp_camera')." },
                    "persist_runtime_state": { "type": "boolean", "description": "When true (default), persist live equipment, active stationary clips, stationary placement changes (current world position, yaw, scale without an unfinished move's future target), and night blend. An explicit height off the authored surface saves as Free3D. False keeps authored placement. Both modes keep the current actor roster and exclude temporary pose layers, action queues and markers." }
                },
                "required": ["out_vxc_path"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_actor_remove",
            "description": "Remove an actor by actor_id from the active MCP session scene.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actor_id": { "type": "string", "description": "Actor ID to remove from the active scene." }
                },
                "required": ["actor_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_import_pack",
            "description": "Import rigs, cards, bricks, surfels, and sockets from another .vxpack, pack.json, or .vxc into the active scene so voxlet_actor_place can spawn them on the same stage.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .vxpack, pack.json, pack dir, or .vxc bundle." },
                    "prefix": { "type": "string", "description": "Optional ID prefix (e.g. 'pet2_') to avoid collisions with existing rigs/cards/bricks/surfels." }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_observe_actors",
            "description": "Read current actor placements and actions, including offscreen actors, without stepping, drawing, writing or draining events. Optional actor_ids limits visibility. near returns other roots in ascending 3D world distance from the anchor, including the radius boundary. Use cursor as expected_cursor on voxlet_send_packet.",
            "inputSchema": {
                "type":"object",
                "properties":{
                    "actor_ids":{"type":"array","uniqueItems":true,"items":{"type":"string","minLength":1}},
                    "catalog":{"type":"boolean","description":"Include clips, bones, sockets and exposed parameters."},
                    "near":{"type":"object","required":["actor_id","radius"],"properties":{
                        "actor_id":{"type":"string","minLength":1},
                        "radius":{"type":"number","minimum":0},
                        "limit":{"type":"integer","minimum":0,"maximum":4294967295u32}
                    },"additionalProperties":false}
                },
                "additionalProperties":false
            }
        }),
        json!({
            "name": "voxlet_send_packet",
            "description": "Send ordered HostPacket commands or inspect actors without replay. Strict preflight rejects the whole batch. Check receipts[].targets for skipped, unresolved, unchanged, changed, retriggered, queued or unverified effects. accepted includes unchanged. applied counts packets with a change, restart or queued effect. ok requires verified dispatches and resolved observations. Use seekTimeline with a sync_group name in group to sample the world clock and linked actors together. After playActorClip, seekActorTimeMs, seekTimeline, setSocketPart or parameter edits, check observations by actor ID for requested/effective/resolved clips, transition, clock_ms, sockets and params. Sampling includes offscreen actors. Verify visibility with voxlet_render_view. Check observations[id].control for the live transform before animation offsets, even when status is no_visual_evaluation. Read events after step_ms. After a timeout use observe alone before retrying.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "packet": { "type": "object", "description": "Single HostPacket JSON object with a 'cmd' tag (see voxlet://schemas/host-packet)." },
                    "packets": {
                        "type": "array",
                        "items": { "type": "object" },
                        "description": "Array of HostPacket JSON objects applied in order."
                    },
                    "observe": {
                        "type": "array",
                        "items": { "type": "string", "minLength": 1 },
                        "description": "Concrete actor IDs to inspect after the batch. Omit packet(s) and step_ms for a read-only check. '*' is not an ID."
                    },
                    "expected_cursor": {
                        "type": "string",
                        "description": "Use the cursor from the last observation to reject stale or repeated writes. With expected_cursor, an explicit empty packets array passes the turn. Omit packets for a read-only observation. Send spawnActor or despawnActor alone."
                    },
                    "step_ms": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 10000.0,
                        "description": "Optional milliseconds to advance simulation (and GPU persistent particles when active) after applying packets."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_sprite_qa",
            "description": "Evaluate machine-readable 2D Sprite QA metrics (edge clipping, scale jump, foot drift, loop seam, actionable fix hints) and return an inline annotated multi-frame filmstrip PNG for the active scene or a given .vxc path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional .vxc or scene.json path (defaults to the active MCP session scene)." }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_render_video",
            "description": "Deterministically render the active scene (or a path) to MP4, WebM, MOV, GIF, WebP, or PNG sequence via headless GPU, with optional storyboard events and EffectCommand arrays. Active scenes start with current stationary placement and authored patrol paths. Unfinished move targets, pose layers, action queues and markers are excluded.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "out_path": { "type": "string", "description": "Destination output path (.gif, .webp, .mp4, .webm, .mov, or directory for png-seq)." },
                    "path": { "type": "string", "description": "Optional .vxc or scene.json path (defaults to the active MCP session scene)." },
                    "storyboard_path": { "type": "string", "description": "Optional path to a StoryboardSequence JSON file." },
                    "clock": { "type": "string", "enum": ["legacy", "exact"], "default": "legacy", "description": "Use exact for integer samples and dispatch at each event timestamp before advancing the remaining interval." },
                    "storyboard": { "type": "object", "description": "Optional inline StoryboardSequence JSON object (see voxlet://schemas/storyboard)." },
                    "effects_path": { "type": "string", "minLength": 1, "description": "Optional path to a JSON array file of EffectCommand objects (replayed from scene start)." },
                    "effects": { "type": "array", "items": { "type": "object" }, "description": "Optional inline JSON array of EffectCommand objects (see voxlet://schemas/effects; omit effects_path with this option)." },
                    "fps": { "type": "integer", "minimum": 1, "maximum": 120 },
                    "duration_ms": { "type": "integer", "minimum": 16, "maximum": 120000 },
                    "width": { "type": "integer", "minimum": 16, "maximum": 3840 },
                    "height": { "type": "integer", "minimum": 16, "maximum": 2160 },
                    "aspect": { "type": "string", "enum": ["16:9", "9:16", "1:1", "custom"] },
                    "upscale": { "type": "integer", "minimum": 1, "maximum": 8 },
                    "clip": { "type": "string" },
                    "preset": { "type": "string" },
                    "tour": { "type": "boolean" },
                    "transparent": { "type": "boolean" },
                    "format": { "type": "string", "enum": ["mp4", "webm", "mov", "gif", "webp", "png-seq"] }
                },
                "required": ["out_path"],
                "additionalProperties": false
            }
        }),
    ]
}

pub(super) fn call(session: &mut McpSession, name: &str, args: &Value) -> Value {
    match name {
        "voxlet_new_scene" => call_new_scene(session, args),
        "voxlet_save_scene" => call_save_scene(session, args),
        "voxlet_actor_remove" => call_actor_remove(session, args),
        "voxlet_import_pack" => call_import_pack(session, args),
        "voxlet_observe_actors" => call_observe_actors(session, args),
        "voxlet_send_packet" => call_send_packet(session, args),
        "voxlet_sprite_qa" => call_sprite_qa(session, args),
        "voxlet_render_video" => call_render_video(session, args),
        other => tool_error(format!("unknown loop tool: '{other}'")),
    }
}

fn parse_hex_rgba(raw: &str) -> Result<[u8; 4], String> {
    let hex = raw.trim().trim_start_matches('#');
    let parse_byte =
        |s: &str| u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex color '{raw}'"));
    match hex.len() {
        6 => Ok([
            parse_byte(&hex[0..2])?,
            parse_byte(&hex[2..4])?,
            parse_byte(&hex[4..6])?,
            255,
        ]),
        8 => Ok([
            parse_byte(&hex[0..2])?,
            parse_byte(&hex[2..4])?,
            parse_byte(&hex[4..6])?,
            parse_byte(&hex[6..8])?,
        ]),
        _ => Err(format!(
            "invalid hex color '{raw}' (expected #RRGGBB or #RRGGBBAA)"
        )),
    }
}

fn call_new_scene(session: &mut McpSession, args: &Value) -> Value {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("untitled-stage")
        .to_string();
    let title = args
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&id)
        .to_string();
    let sky_day = match args.get("sky_day_hex").and_then(Value::as_str) {
        Some(h) => match parse_hex_rgba(h) {
            Ok(c) => c,
            Err(e) => return tool_error(e),
        },
        None => [222, 228, 238, 255],
    };
    let sky_night = match args.get("sky_night_hex").and_then(Value::as_str) {
        Some(h) => match parse_hex_rgba(h) {
            Ok(c) => c,
            Err(e) => return tool_error(e),
        },
        None => [34, 40, 56, 255],
    };
    let night_blend = args
        .get("night_blend")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .clamp(0.0, 1.0) as f32;
    let base_ground_z = args
        .get("base_ground_z")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let half_ext = args
        .get("world_half_extent")
        .and_then(Value::as_f64)
        .unwrap_or(160.0)
        .clamp(16.0, 1000.0) as f32;

    let mut palette = MaterialPalette {
        name: format!("{id}_palette"),
        ..Default::default()
    };
    palette.set_slot(
        1,
        MaterialSlot {
            albedo_rgba: [228, 224, 214, 255],
            night_rgba: [84, 92, 114, 255],
            emissive: 0,
            roughness: 210,
            wind_weight: 0,
            kind: voxlet_format::MaterialKind::Solid,
        },
    );

    let bundle = VoxletWorldBundle {
        meta: BundleMetadata {
            id: id.clone(),
            title: title.clone(),
            author: "Voxlet Agent".to_string(),
            description: String::new(),
        },
        palette,
        environment: EnvironmentSpec {
            world_min: [-half_ext, -half_ext, base_ground_z - 16.0],
            world_max: [half_ext, half_ext, base_ground_z + 128.0],
            base_ground_z,
            night_blend,
            silk_bg_day_rgba: sky_day,
            silk_bg_night_rgba: sky_night,
            ..EnvironmentSpec::default()
        },
        chunks: Vec::new(),
        bricks: Vec::new(),
        cards: Vec::new(),
        placed_cards: Vec::new(),
        rigs: Vec::new(),
        surfels: Vec::new(),
        surfel_bindings: Vec::new(),
        splines: Vec::new(),
        actors: Vec::new(),
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset {
            id: "hero".to_string(),
            name: "Hero".to_string(),
            target: [0.0, 0.0, base_ground_z + 16.0],
            yaw_rad: 0.25,
            pitch_rad: 0.28,
            ortho_height_voxels: 64.0,
        }],
        scroll_tour: Vec::new(),
    };

    if let Err(error) = session.replace_scene(bundle, None) {
        return tool_error(error);
    }

    tool_text_ok(json!({
        "ok": true,
        "id": id,
        "title": title,
        "base_ground_z": base_ground_z,
        "night_blend": night_blend,
        "camera_presets": ["hero"],
        "hint": "Call voxlet_import_pack + voxlet_actor_place to populate the stage."
    }))
}

fn checked_bytes(bundle: &VoxletWorldBundle) -> Result<(Vec<u8>, Vec<String>), String> {
    let limits = VoxletLimits::default();
    let report = validate_world_bundle(bundle, &limits);
    if !report.is_valid() {
        return Err(format!(
            "invalid scene ({} errors): {}",
            report.errors.len(),
            report.errors.join("; ")
        ));
    }
    let bytes = bundle.encode_vxc().map_err(|e| e.to_string())?;
    VoxletWorldBundle::decode_vxc(&bytes, &limits).map_err(|e| e.to_string())?;
    Ok((bytes, report.warnings))
}

fn call_save_scene(session: &mut McpSession, args: &Value) -> Value {
    let out_path = match args.get("out_vxc_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => return tool_error("missing required string argument 'out_vxc_path'"),
    };
    let save_camera = args
        .get("save_camera")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let persist_runtime_state = args
        .get("persist_runtime_state")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let preset_id_arg = args
        .get("camera_preset_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());

    let Some(mut bundle) = session.bundle.clone() else {
        return tool_error(
            "no active scene loaded (call voxlet_load_scene or voxlet_craft_pixel first)",
        );
    };

    if let Some(sim) = session.sim.as_ref() {
        if save_camera {
            let preset_id = preset_id_arg
                .map(str::to_string)
                .or_else(|| bundle.camera_presets.first().map(|p| p.id.clone()))
                .unwrap_or_else(|| "mcp_camera".to_string());
            let new_preset = CameraPreset {
                id: preset_id.clone(),
                name: preset_id.clone(),
                target: sim.camera.target.to_array(),
                yaw_rad: sim.camera.yaw_rad,
                pitch_rad: sim.camera.pitch_rad,
                ortho_height_voxels: sim.camera.ortho_height_voxels,
            };
            if let Some(existing) = bundle.camera_presets.iter_mut().find(|p| p.id == preset_id) {
                *existing = new_preset;
            } else {
                bundle.camera_presets.insert(0, new_preset);
            }
        }
        if persist_runtime_state {
            bundle.environment.night_blend = sim.night_blend;
            for actor in &mut bundle.actors {
                placement::persist(sim, actor);
                if let Some(pb) = sim.actor_playback(&actor.id) {
                    if let voxlet_format::ActorBehavior::Stationary { clip_id, .. }
                    | voxlet_format::ActorBehavior::Synced { clip_id, .. } = &mut actor.behavior
                    {
                        *clip_id = pb.clip_id;
                    }
                }
            }
            let choices = bundle
                .actors
                .iter()
                .filter_map(|a| {
                    let sockets: voxlet_compiler::recipe::Equipment = sim
                        .actor_sockets(&a.id)
                        .into_iter()
                        .filter(|s| s.explicit)
                        .map(|s| (s.id, s.active_part_id))
                        .collect();
                    (!sockets.is_empty()).then(|| (a.id.clone(), sockets))
                })
                .collect();
            if let Err(e) = voxlet_compiler::recipe::bind_equipment(&mut bundle, &choices) {
                return tool_error(e);
            }
        }
    }

    let (encoded, warnings) = match checked_bytes(&bundle) {
        Ok(value) => value,
        Err(e) => return tool_error(e),
    };
    if let Err(e) = voxlet_compiler::media::storage::write_bytes(&out_path, &encoded) {
        return tool_error(format!("failed writing '{}': {e}", out_path.display()));
    }

    let path_str = out_path.display().to_string();
    session.source_path = Some(path_str.clone());
    tool_text_ok(json!({
        "ok": true,
        "out_vxc_path": path_str,
        "vxc_bytes": encoded.len(),
        "warnings": warnings,
        "summary": bundle_summary_json(&bundle, Some(&path_str)),
    }))
}

fn call_actor_remove(session: &mut McpSession, args: &Value) -> Value {
    let actor_id = match args.get("actor_id").and_then(Value::as_str) {
        Some(id) if !id.trim().is_empty() => id,
        _ => return tool_error("missing required string argument 'actor_id'"),
    };
    let Some(bundle) = session.bundle.as_mut() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let before = bundle.actors.len();
    bundle.actors.retain(|a| a.id != actor_id);
    if bundle.actors.len() == before {
        return tool_error(format!("actor '{actor_id}' not found in active scene"));
    }
    let next_sim = rebuild_sim_preserving_state(bundle, session.sim.take());
    session.sim = Some(next_sim);
    let remaining: Vec<&str> = bundle.actors.iter().map(|a| a.id.as_str()).collect();
    tool_text_ok(json!({
        "removed_actor_id": actor_id,
        "remaining_actors": remaining,
    }))
}

fn call_import_pack(session: &mut McpSession, args: &Value) -> Value {
    let path_str = match args.get("path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => p,
        _ => return tool_error("missing required string argument 'path'"),
    };
    let prefix = args.get("prefix").and_then(Value::as_str).unwrap_or("");
    let Some(current) = session.bundle.as_ref() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let path = Path::new(path_str);
    let limits = VoxletLimits::default();
    let assets = match is_asset_pack_target(path) {
        Ok(true) => load_asset_pack(path, &limits)
            .map(Assets::from)
            .map_err(|e| e.to_string()),
        Ok(false) => load_or_compile_world(path_str).map(Assets::from),
        Err(e) => Err(e),
    };
    let (bundle, imported) =
        match assets.and_then(|assets| assets.merge(current.clone(), prefix, &limits)) {
            Ok(merged) => merged,
            Err(e) => return tool_error(e),
        };
    if let Err(e) = checked_bytes(&bundle) {
        return tool_error(e);
    }
    if let Err(error) = session.upload_if_active(&bundle) {
        return tool_error(error);
    }
    let next_sim = rebuild_sim_preserving_state(&bundle, session.sim.take());
    session.sim = Some(next_sim);
    session.bundle = Some(bundle);

    tool_text_ok(json!({
        "ok": true,
        "source_path": path_str,
        "prefix": prefix,
        "imported_rigs": imported.rigs,
        "imported_counts": {
            "bricks": imported.bricks,
            "cards": imported.cards,
            "surfels": imported.surfels,
            "remapped_palette_slots": imported.remapped_palette_slots,
        },
        "hint": "Call voxlet_actor_place with one of imported_rigs to place it onto the stage."
    }))
}

fn needs_particle_step(
    sim: &voxlet_sim::VoxletSimulation,
    renderer: Option<&VoxletGpuRenderer>,
) -> bool {
    sim.has_particle_input() || renderer.is_some_and(VoxletGpuRenderer::persistent_particles_active)
}

fn call_observe_actors(session: &McpSession, args: &Value) -> Value {
    let Some(sim) = &session.sim else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    let query = match serde_json::from_value(args.clone()) {
        Ok(query) => query,
        Err(error) => return tool_error(format!("invalid observation: {error}")),
    };
    match sim.observe_actors(session.generation, &query) {
        Ok(snapshot) => tool_text_ok(snapshot),
        Err(error) => tool_error(error),
    }
}

fn call_send_packet(session: &mut McpSession, args: &Value) -> Value {
    // Enforce the published tool envelope here too. Direct JSON-RPC clients may
    // bypass inputSchema, and a misspelled expected_cursor must never become an
    // unguarded write. Validate the clock before a batch can consume its cursor.
    let Some(fields) = args.as_object() else {
        return tool_error("voxlet_send_packet expects an argument object");
    };
    for key in fields.keys() {
        if !matches!(
            key.as_str(),
            "packet" | "packets" | "observe" | "expected_cursor" | "step_ms"
        ) {
            return tool_error(format!("unknown voxlet_send_packet argument {key:?}"));
        }
    }
    let step_ms = match fields.get("step_ms") {
        None => 0.0,
        Some(raw) => match raw.as_f64() {
            Some(value) if (0.0..=10_000.0).contains(&value) => value as f32,
            _ => return tool_error("step_ms must be a number between 0 and 10000"),
        },
    };

    let (Some(bundle), Some(sim)) = (session.bundle.as_mut(), session.sim.as_mut()) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };
    if let Some(cursor) = args.get("expected_cursor") {
        let current = sim.control_cursor(session.generation);
        if cursor.as_str() != Some(current.as_str()) {
            return tool_error("staleState: observe the scene again before acting");
        }
    }

    let dirty = session.world.as_ref().is_some_and(|world| world.dirty());
    let batch = match receipts::dispatch(sim, args, dirty) {
        Ok(batch) => batch,
        Err(error) => return error,
    };

    if batch.membership_changed {
        // Keep scene queries and explicit saves on the same roster as the live player.
        // Movement still changes playback state only.
        bundle.actors.clone_from(&sim.bundle.actors);
        if session.world.take().is_some() {
            session.jobs.invalidate();
            session.generation = session.generation.wrapping_add(1);
        }
    }
    let mut particle_step_error = None;
    if step_ms > 0.0 {
        let steps = ((step_ms / 16.667).ceil() as u32).clamp(1, 60);
        let step_gpu_particles = needs_particle_step(sim, session.renderer.as_ref());
        if step_gpu_particles && session.renderer.is_none() {
            match VoxletGpuRenderer::new_headless(1).and_then(|mut renderer| {
                if session.world.is_some() {
                    renderer.try_upload_editable(bundle)?;
                } else {
                    renderer.try_upload_bundle(bundle)?;
                }
                Ok(renderer)
            }) {
                Ok(renderer) => session.renderer = Some(renderer),
                Err(error) => particle_step_error = Some(error.to_string()),
            }
        }
        // CPU-only sessions still advance the scene. Report the missing GPU
        // effects separately from the packet writes that actually completed.
        let mut previous = 0.;
        for index in 1..=steps {
            let target = (f64::from(step_ms) * f64::from(index) / f64::from(steps)) as f32;
            let snap = sim.step(target - previous);
            previous = target;
            if let Some(renderer) = session.renderer.as_mut().filter(|_| step_gpu_particles) {
                // The step has no visible target. Keep the existing virtual viewport
                // but avoid allocating and drawing a throwaway scene for each tick.
                renderer.advance_unpresented_particles(bundle, &snap, [32, 32]);
            }
        }
    }

    let speech_bubbles: Vec<Value> = sim
        .active_speech_bubbles()
        .iter()
        .map(|b| {
            json!({
                "actor_id": b.actor_id,
                "text": b.text,
                "emoji": b.emoji,
                "remaining_ms": b.remaining_ms,
            })
        })
        .collect();

    let observations = receipts::observe(sim, batch.observe);
    let events = if step_ms > 0. {
        sim.drain_events()
    } else {
        Vec::new()
    };
    tool_text_ok(json!({
        "cursor": sim.control_cursor(session.generation),
        "events": events,
        "ok": particle_step_error.is_none() && batch.complete && observations.values().all(|o| matches!(o["status"].as_str(), Some("transitioning" | "sampled"))),
        "particle_step_error": particle_step_error,
        "received": batch.receipts.len(),
        "accepted": batch.accepted,
        "applied": batch.applied,
        "receipts": batch.receipts,
        "observations": observations,
        "step_ms": step_ms,
        "time_ms": sim.time_ms,
        "camera": voxlet_sim::observation::ReplayCamera::from(sim.camera),
        "night_blend": sim.night_blend,
        "paused": sim.paused,
        "active_speech_bubbles": speech_bubbles,
    }))
}

fn call_sprite_qa(session: &McpSession, args: &Value) -> Value {
    let owned_bundle;
    let bundle = if let Some(path) = args.get("path").and_then(Value::as_str) {
        match load_or_compile_world(path) {
            Ok(b) => {
                owned_bundle = b;
                &owned_bundle
            }
            Err(e) => return tool_error(format!("failed loading '{path}': {e}")),
        }
    } else if let Some(b) = session.bundle.as_ref() {
        b
    } else {
        return tool_error("no active scene loaded (pass 'path' or call voxlet_load_scene first)");
    };

    let report = evaluate_sprite_qa(bundle);
    let mut response = tool_text_ok(json!({
        "bundle_id": bundle.meta.id,
        "sprite_qa": report,
    }));

    if let Some(strip) = render_sprite_filmstrip(bundle, &report) {
        let mut png_bytes = Vec::new();
        if PngEncoder::new(&mut png_bytes)
            .write_image(
                strip.as_raw(),
                strip.width(),
                strip.height(),
                ExtendedColorType::Rgba8,
            )
            .is_ok()
        {
            response["content"].as_array_mut().unwrap().push(json!({
                "type": "image",
                "mimeType": "image/png",
                "data": encode_base64(&png_bytes),
            }));
        }
    }
    response
}

fn call_render_video(session: &McpSession, args: &Value) -> Value {
    let clock = match args.get("clock") {
        None => VideoClock::default(),
        Some(Value::String(value)) => match VideoClock::parse(value) {
            Ok(clock) => clock,
            Err(error) => return tool_error(error),
        },
        Some(_) => return tool_error("clock must be a string (legacy or exact)"),
    };
    let out_path = match args.get("out_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => return tool_error("missing required string argument 'out_path'"),
    };
    let effects = match (args.get("effects"), args.get("effects_path")) {
        (Some(_), Some(_)) => {
            return tool_error("pass either 'effects' or 'effects_path', not both");
        }
        (Some(val), None) => match crate::commands::effects::parse_effects_value(val) {
            Ok(cmds) => cmds,
            Err(e) => return tool_error(e),
        },
        (None, Some(Value::String(p))) if !p.trim().is_empty() => {
            match crate::commands::effects::load_effects_file(Path::new(p)) {
                Ok(cmds) => cmds,
                Err(e) => return tool_error(e),
            }
        }
        (None, Some(_)) => {
            return tool_error("effects_path must be a non-empty string path");
        }
        (None, None) => Vec::new(),
    };

    let using_active_session = args.get("path").and_then(Value::as_str).is_none();
    let bundle = if let Some(path) = args.get("path").and_then(Value::as_str) {
        match load_or_compile_world(path) {
            Ok(b) => b,
            Err(e) => return tool_error(format!("failed loading '{path}': {e}")),
        }
    } else if let Some(b) = session.bundle.as_ref() {
        b.clone()
    } else {
        return tool_error("no active scene loaded (pass 'path' or call voxlet_load_scene first)");
    };

    let mut initial_camera = None;
    let mut initial_night_blend = None;
    let mut initial_packets = Vec::new();
    if using_active_session {
        if let Some(sim) = session.sim.as_ref() {
            initial_camera = Some(sim.camera);
            initial_night_blend = Some(sim.night_blend);
            if sim.transparent_bg
                || sim.parallax_strength > 0.0
                || sim.dof_strength > 0.0
                || sim.sprite_lighting > 0.0
            {
                initial_packets.push(HostPacket::SetRenderStyle {
                    transparent_bg: sim.transparent_bg,
                    parallax_strength: sim.parallax_strength,
                    dof_strength: sim.dof_strength,
                    sprite_lighting: sim.sprite_lighting,
                });
            }
            for actor in &bundle.actors {
                if let Some(packet) = placement::video_packet(sim, actor) {
                    initial_packets.push(packet);
                }
                if let Some(pb) = sim.actor_playback(&actor.id) {
                    initial_packets.push(HostPacket::PlayActorClip {
                        actor_id: actor.id.clone(),
                        clip_id: pb.clip_id,
                    });
                }
                for sock in sim.actor_sockets(&actor.id) {
                    if sock.active_part_id.is_some() {
                        initial_packets.push(HostPacket::SetSocketPart {
                            actor_id: actor.id.clone(),
                            socket_id: sock.id,
                            part_id: sock.active_part_id,
                        });
                    }
                }
            }
            for b in sim.active_speech_bubbles() {
                initial_packets.push(HostPacket::SetSpeechBubble {
                    actor_id: b.actor_id.clone(),
                    text: b.text.clone(),
                    emoji: b.emoji.clone(),
                    duration_ms: b.remaining_ms.max(500),
                });
            }
        }
    }

    let (storyboard, storyboard_dir) = if let Some(sb_val) = args.get("storyboard") {
        match serde_json::from_value::<StoryboardSequence>(sb_val.clone()) {
            Ok(seq) => (Some(seq), None),
            Err(e) => {
                return tool_error(format!(
                    "invalid inline storyboard JSON: {e} (read 'voxlet://schemas/storyboard')"
                ));
            }
        }
    } else if let Some(sb_path) = args.get("storyboard_path").and_then(Value::as_str) {
        let p = Path::new(sb_path);
        let text = match fs::read_to_string(p) {
            Ok(t) => t,
            Err(e) => return tool_error(format!("failed reading storyboard '{sb_path}': {e}")),
        };
        match serde_json::from_str::<StoryboardSequence>(&text) {
            Ok(seq) => (Some(seq), p.parent().map(Path::to_path_buf)),
            Err(e) => return tool_error(format!("invalid storyboard '{sb_path}': {e}")),
        }
    } else {
        (None, None)
    };

    let aspect = match args.get("aspect").and_then(Value::as_str) {
        Some("16:9") => Some(AspectPreset::Landscape16x9),
        Some("9:16") => Some(AspectPreset::Portrait9x16),
        Some("1:1") => Some(AspectPreset::Square1x1),
        Some("custom") => Some(AspectPreset::Custom),
        Some(other) => return tool_error(format!("invalid aspect '{other}'")),
        None => None,
    };

    let req = RenderVideoRequest {
        out: out_path,
        clock,
        storyboard,
        storyboard_dir,
        fps: args.get("fps").and_then(Value::as_u64).map(|v| v as u32),
        duration_ms: args.get("duration_ms").and_then(Value::as_u64),
        width: args.get("width").and_then(Value::as_u64).unwrap_or(640) as u32,
        height: args.get("height").and_then(Value::as_u64).unwrap_or(360) as u32,
        aspect,
        upscale: args.get("upscale").and_then(Value::as_u64).unwrap_or(2) as u32,
        clip: args.get("clip").and_then(Value::as_str).map(str::to_string),
        preset: args
            .get("preset")
            .and_then(Value::as_str)
            .map(str::to_string),
        tour: args.get("tour").and_then(Value::as_bool).unwrap_or(false),
        transparent: args
            .get("transparent")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        format: args
            .get("format")
            .and_then(Value::as_str)
            .map(str::to_string),
        initial_camera,
        initial_night_blend,
        initial_packets,
        effects,
    };

    match render_bundle_video(bundle, req) {
        Ok(s) => tool_text_ok(json!({
            "ok": true,
            "out_path": s.out_path,
            "format": s.format,
            "frames": s.frames,
            "width": s.width,
            "height": s.height,
            "fps": s.fps,
            "duration_ms": s.duration_ms,
            "transparent": s.transparent,
            "bytes": s.bytes,
            "elapsed_ms": s.elapsed_ms,
        })),
        Err(e) => tool_error(format!("video render failed: {e}")),
    }
}

pub(super) fn extra_resources() -> Vec<Value> {
    let mut list = vec![json!({
        "uri": "voxlet://scene/summary",
        "name": "Active Voxlet Host-Integration Summary",
        "description": "Compact list of actor_ids, clip_ids, socket_ids, camera_presets, rigs, and ready-to-paste embed snippets (available once a scene is loaded).",
        "mimeType": "application/json"
    })];
    for doc in schema::SCHEMA_KINDS {
        list.push(json!({
            "uri": format!("voxlet://schemas/{}", doc.kind),
            "name": format!("Voxlet Schema: {}", doc.kind),
            "description": format!("{} ({})", doc.summary, doc.used_by),
            "mimeType": "application/json"
        }));
    }
    list
}

pub(super) fn read_extra_resource(
    session: &McpSession,
    uri: &str,
) -> Result<Option<String>, String> {
    if uri == "voxlet://scene/summary" {
        let Some(bundle) = session.bundle.as_ref() else {
            return Err("no active scene loaded (call voxlet_load_scene first)".into());
        };
        let summary = bundle_summary_json(bundle, session.source_path.as_deref());
        return serde_json::to_string_pretty(&summary)
            .map(Some)
            .map_err(|e| format!("serialize failed: {e}"));
    }
    if let Some(kind) = uri.strip_prefix("voxlet://schemas/") {
        let Some(doc) = schema::lookup(kind) else {
            return Err(format!("unknown schema resource URI: '{uri}'"));
        };
        let payload = schema::schema_bundle_json(doc);
        return serde_json::to_string_pretty(&payload)
            .map(Some)
            .map_err(|e| format!("serialize failed: {e}"));
    }
    Ok(None)
}

pub(super) fn prompt_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "author-entity",
            "description": "Create or reuse named 2D layers and pure 3D particles, check actual playback and review a reversible draft.",
            "arguments": [{"name":"goal","description":"Desired subject, constraints, views and action","required":true}]
        }),
        json!({
            "name": "craft-pixel-sprite",
            "description": "Zero-image L0 workflow: craft a symmetric animated pixel sprite, verify Sprite QA + filmstrip, render a view, and save .vxc.",
            "arguments": [
                { "name": "subject", "description": "What sprite or accessory to create (e.g. 'golden star buddy')", "required": true },
                { "name": "out_vxc_path", "description": "Destination .vxc output path", "required": false }
            ]
        }),
        json!({
            "name": "compose-3d-stage",
            "description": "End-to-end 3D/multi-actor stage workflow: convert/import assets, place actors, frame camera, test HostPackets/FX, validate, and export .vxc or video.",
            "arguments": [
                { "name": "goal", "description": "Stage composition and animation goal", "required": true }
            ]
        }),
        json!({
            "name": "integrate-into-app",
            "description": "Inspect a .vxc bundle's real actor_ids, clip_ids, and socket_ids and produce exact <VoxletStage /> or <VoxletView /> code.",
            "arguments": [
                { "name": "bundle_path", "description": "Path to the compiled .vxc bundle", "required": true }
            ]
        }),
    ]
}

pub(super) fn get_prompt(name: &str, args: &Value) -> Result<Value, String> {
    let text = match name {
        "author-entity" => {
            let goal = args
                .get("goal")
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .ok_or("missing authoring goal")?;
            format!(
                "Work toward {goal}. Read voxlet://schemas/entity-query and voxlet://schemas/entity-edit. Use voxlet://schemas/entity-source for beats, independent keys, drivers, morphs, appearance and live layers.\n\
                 1. Use voxlet_entity_query with find in the library, then history and describe on the project. Check active_revision, capabilities.source_versions, key_ops and runtime_capabilities against evidence.schema_version, parts, representations, params and drivers. Or create a project with voxlet_entity_edit and a fixed policy. Keep actor-relative side, parent, locks, pivots and anchors. Use pixels for 2D and surface for particle-only 3D. For labelled images use split with segments, then preview_cpu and budget. Use world_history before a world_trial. Preview candidate_path and keep the operation separate from publishing or refreshing a live scene.\n\
                 For continuous surface motion reuse an existing compatible driver. Otherwise use the upsert_param and upsert_driver examples under changes[].ops in a single trial. Match the part, rep, local axis and remaining angular range across all poses. Never bypass locks. Check candidate_schema_version and inspect the draft. If unsupported, preserve existing work and report the missing capability.\n\
                 To compare a driven part, load the surface vxc_path from artifacts for the original and draft. Keep camera, clip and clock fixed. Use voxlet_send_packet with setAgentParam and current-frame voxlet_render_view to inspect baseline, half, full, explicit zero and clearAgentParam. Check the fixed base, effective values and sources. Clearing resumes the action track or default and may differ from setting zero.\n\
                 Convert ordered RGBA layers with mode split, entity_id and input kind=layers. An external mask or single seed can select a target during import. For posed particles use probe_region with the preview revision, camera, time and size. Inspect the map and ambiguous pixels. Use a single group selection in draw for local changes or split for independent motion. Check inferred patches. Use set_joint to correct a rigid pivot or parent and recheck affected actions.\n\
                 For a new project, opt-in mode identity_import takes non-tiled split input and regions [{{part,group,rect?}}] (optional sampled [x,y,w,h] after max_edge) for unconfirmed static REST suggestions only. Call save_identity only after comparing same-source evidence, identity_import.tables and unconfirmed. Never infer from independent mesh or occlusion.\n\
                 If capabilities.identity_trial includes paint, query identity_catalog to list saved identities and inspect the exact target by saved name and group. For pending or missing targets, use save_identity only with explicitly confirmed groups, then refresh the catalog. Never guess a binding. Stage identity_trial with a new operation_id, base_revision from revision, base_generation from generation, identity_id from the catalog, the same target, and an edit of kind paint with rgb. Check identity_summary.also_affected and verify the shared surface across poses and the looping endpoint before explicit review and accept. Refresh identity_catalog afterward.\n\
                 With identity_partition/deform, verify identity_bindings, split a group into 2+ groups covering its cells and particles exactly once, and refresh pins. Stage identity_trial deform (e.g. {{\"kind\":\"deform\",\"drawing\":{{\"delta\":[1,0],\"shear_x\":1}}}}) on static __rest beat 0 in one or both domains (nearest canvas px, y down; patch-local named points, z up; shear_x adds extra offset at bottom), protecting aliases and occupied ink; preview before accept (see entity-edit schema).\n\
                 With identity_match and identity_link (check capabilities.identity_action_match), query identity_match on accepted state (omit draft) with matching {{identity_id,target:{{name,group}},destinations:[{{name,action,beat}}]}} (no destination cells) to verify unique cross-action evidence (shared_frame, shared_tile, or unique_patch) from one accepted target; only when ready, call identity_link with operation_id, base_revision, base_generation, matching and the exact match_id to atomically save metadata-only links (no draft, never overwrites), then refresh identity_catalog pins and edit across actions with existing identity_trial relay using the reported members.\n\
                 Opt-in flow (check capabilities.identity_trial; same pins/explicit accept) {{\"kind\":\"flow\",\"drawing\":{{\"delta\":[1,0],\"radius\":4}},\"surface\":{{\"delta\":[1,0,0],\"radius\":4,\"spacing\":1.1}}}}: smooth falloff on connected unbound neighbors vs exact deform (fixed silhouette, protected other groups); surface spacing: one midpoint per stretched same-material supported edge; check identity_summary.flow.\n\
                 Opt-in adapt (check capabilities.identity_trial; same base_revision/base_generation/identity_id pins and explicit accept) {{\"kind\":\"adapt\",\"surface\":{{\"radius\":4,\"spacing\":1,\"passes\":6,\"repair_gaps\":false,\"delta\":[0,0,0]}}}}: bounded local surface split/merge passes (default passes 6, 1..=6, stops after an empty pass; optional delta and flow drawing; opt-in local repair_gaps default false); preview identity_summary.adapt (passes, moved_points, followers, split_points, merged_points, repaired_gaps, points_before, points_after, stable; if stable=false the cap was reached, do not automatically reapply motion) and checks before accept.\n\
                 Opt-in coordinate (check capabilities.identity_trial; same base_revision/base_generation/identity_id pins, explicit accept or discard) {{\"kind\":\"coordinate\",\"members\":[{{\"name\":\"rest\",\"group\":\"right\"}}],\"drawing\":{{\"delta\":[1,0],\"radius\":4}},\"surface\":{{\"delta\":[1,0,0],\"radius\":4,\"spacing\":1.1,\"max_strain\":0.5}}}}: primary target plus nonempty distinct confirmed members (never merges identities) with at least one control; same static __rest beat 0, same part/reps, disjoint addresses, no requested-domain aliases, one surface patch; preserves unselected pins and rejects atomically if any moved surface link loses support or exceeds max_strain (default 0.5, 0..=1); preview identity_summary.coordinate (members, checked_links, max_observed_strain), also_affected and checks before accept or discard.\n\
                 Opt-in relay (check capabilities.identity_trial; same pins, explicit accept or discard) {{\"kind\":\"relay\",\"members\":[{{\"name\":\"wave\",\"group\":\"spot\"}}],\"rgb\":[30,60,90]}}: primary target plus nonempty distinct confirmed members on same part/reps with distinct effective drawing beats and the exact same nonempty particle set (no nonparticipant aliases, duplicate beats or no-op); applies rgb once per drawing and once to shared surface preserving alpha/locks; preview identity_summary.relay (members, drawings_changed), also_affected and checks before accept or discard.\n\
                 Opt-in shape_trial form target kind coverage (check capabilities.identity_form_coverage) uses the same fields as drawing with Linear sampling for mixed-contributor identity; conflicting mixed ownership becomes pending.\n\
                 For scene instance identity edits at the library root, use world_identity_trial with scene, base_revision from world_history, operation_id and identity_edit {{actor,scope:\"actor\"|\"asset\",base_generation,identity_id,target,edit}} (using source identity_catalog generation/identity_id; actor scope clones a shared alias for that actor only, asset scope edits all actors sharing that alias); finish or roll back with ordinary world_accept, world_discard or world_restore, including private reviews (review_required).\n\
                 2. Check action for actual play packets or a reusable joint pattern. Trial changes with add_goals for every target in goal_scope against the current base_revision using a new operation_id. Inspect the draft using that ID. Run checks, trace and render at multiple beats and views. Unknown results need more evidence.\n\
                 3. Try bounded repair when allowed. A successful tool call can still return a failed candidate. Review the images and compare the original goals before an explicit accept. Never invent a reviewer.\n\
                 4. Compose pinned instances with per-actor equipment and cast.acceptance. Select leftmost once and keep that actor ID. For one pending actor, use the library root with request.preview on scene and scene_render. Match the saved scene_id and candidate_revision. Compare both actors and protected representations from each camera. Fetch omitted frames via image_index. Hand off sources, active and draft IDs, sample times, evidence and approval gaps."
            )
        }
        "craft-pixel-sprite" => {
            let subject = args
                .get("subject")
                .and_then(Value::as_str)
                .unwrap_or("animated retro pixel companion");
            let out = args
                .get("out_vxc_path")
                .and_then(Value::as_str)
                .unwrap_or("target/sprite.vxc");
            format!(
                "Craft an L0 animated pixel sprite for '{subject}' using Voxlet MCP:\n\
                 1. Read resource `voxlet://schemas/pixel-grid` for the exact recipe structure.\n\
                 2. Call `voxlet_craft_pixel` with a palette and frames, `out_vxc_path: \"{out}\"` and a new sibling .json `out_recipe_path`. Reopen with `read_recipe_path` alone. Retain originals and use fresh output paths for edits.\n\
                 3. Call `voxlet_sprite_qa` to inspect the multi-frame filmstrip PNG and confirm zero clipping/drift issues.\n\
                 4. Call `voxlet_render_view` (optionally with `timestamps_ms: [0, 250, 500]`) to inspect the rendered stage."
            )
        }
        "compose-3d-stage" => {
            let goal = args
                .get("goal")
                .and_then(Value::as_str)
                .unwrap_or("compose a multi-actor Voxlet stage");
            format!(
                "Compose and verify a Voxlet stage for '{goal}':\n\
                 1. For editable mesh work, first call `voxlet_convert_asset` with `input_path` and `inspect_editable: true`. Convert separately with `out_vxc_path` and `editable_out`. Retain the original and check for `editable.out` and `editable.revision`. Playback can succeed without editable source. For an explicitly requested rigid static copy, inspect static_inventory, then pass static_parts and a fresh editable_out alone. That copy drops the original rig and animations. For playback use `representation: \"surfel\"`, `retarget_presets: true`, `load_into_session: true` or load a scene with `voxlet_load_scene`.\n\
                 2. Bring in additional characters/props via `voxlet_import_pack`, then place/adjust them with `voxlet_actor_place`, `voxlet_actor_update`, or `voxlet_actor_remove`.\n\
                 3. Frame with `voxlet_camera_frame_object`, test animations/sockets/particles via `voxlet_send_packet` (see `voxlet://schemas/host-packet`), and inspect with `voxlet_render_view`.\n\
                 4. Run `voxlet_validate`, save with `voxlet_save_scene`, and optionally export a clip via `voxlet_render_video`."
            )
        }
        "integrate-into-app" => {
            let path = args
                .get("bundle_path")
                .and_then(Value::as_str)
                .unwrap_or("bundle.vxc");
            format!(
                "Integrate '{path}' cleanly into Web (`@voxlet/web`) or React Native (`@voxlet/react-native`):\n\
                 1. Call `voxlet_load_scene` with `path: \"{path}\"`.\n\
                 2. Read resource `voxlet://scene/summary` to obtain exact `actor_id`, `clip_id`, `socket_id`, and `camera_presets` (never guess IDs).\n\
                 3. Read `voxlet://schemas/host-packet` if wiring interactive states, bubbles, sockets, or persistent particle bursts."
            )
        }
        other => return Err(format!("unknown prompt: '{other}'")),
    };
    Ok(json!({
        "description": name,
        "messages": [
            {
                "role": "user",
                "content": { "type": "text", "text": text }
            }
        ]
    }))
}

#[cfg(test)]
mod tests {
    use super::super::{handle_mcp_request, McpSession};
    use serde_json::json;

    #[test]
    fn render_video_rejects_unknown_and_non_string_clocks_before_loading() {
        for clock in [json!("unknown"), json!(true), json!(null)] {
            let result = super::call_render_video(&McpSession::default(), &json!({"clock": clock}));
            assert_eq!(result["isError"], true);
            assert!(result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("clock"));
        }
    }

    #[test]
    fn render_video_rejects_invalid_or_conflicting_effects_before_gpu() {
        use voxlet_format::{VoxletLimits, VoxletWorldBundle};
        let dir = voxlet_compiler::media::storage::ScratchDir::new(&std::env::temp_dir()).unwrap();
        let recipe = crate::commands::schema::lookup("pixel-grid").unwrap();
        let grid = serde_json::from_value((recipe.example)()).unwrap();
        let (bytes, _) = voxlet_compiler::craft_pixel_grid_to_vxc(&grid).unwrap();
        let bundle = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
        let session = McpSession {
            bundle: Some(bundle),
            ..Default::default()
        };
        let out_dir = dir.path().join("frames");

        for bad_args in [
            json!({ "out_path": out_dir, "effects": [], "effects_path": "fx.json" }),
            json!({ "out_path": out_dir, "effects": { "op": "clear" } }),
            json!({ "out_path": out_dir, "effects_path": "" }),
            json!({ "out_path": out_dir, "effects_path": 123 }),
            json!({
                "out_path": out_dir,
                "effects": [{
                    "op": "play",
                    "id": "bad",
                    "startMs": 0,
                    "tracks": [{
                        "durationMs": 200,
                        "at": { "actor": "missing_actor" },
                        "color": 0xff0000u32,
                        "effect": { "kind": "glow", "radius": 8.0 }
                    }]
                }]
            }),
        ] {
            let result = super::call_render_video(&session, &bad_args);
            assert_eq!(result["isError"], true, "expected error for {bad_args}");
            assert!(session.renderer.is_none());
            assert!(!out_dir.exists());
        }
    }

    #[test]
    fn mcp_closed_loop_craft_qa_packet_import_remove_save_video_resources_and_prompts() {
        let mut session = McpSession::default();
        let tmp = std::env::temp_dir().join(format!("voxlet-mcp-loop-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 1. Prompts, resource templates & schema resources work before any scene is loaded
        let tmpl = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":0,"method":"resources/templates/list","params":{}}),
        )
        .unwrap();
        assert_eq!(tmpl["result"]["resourceTemplates"], json!([]));

        let rlist = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":100,"method":"resources/list"}),
        )
        .unwrap();
        let uris: Vec<&str> = rlist["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["uri"].as_str())
            .collect();
        assert!(uris.contains(&"voxlet://scene/summary"));
        assert!(uris.contains(&"voxlet://scene/graph"));

        let plist = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":1,"method":"prompts/list"}),
        )
        .unwrap();
        assert_eq!(plist["result"]["prompts"].as_array().unwrap().len(), 4);
        assert!(uris.contains(&"voxlet://schemas/entity-source"));
        let author = super::get_prompt("author-entity", &json!({"goal":"test motion"})).unwrap();
        let text = author["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.contains("voxlet_entity_query") && text.contains("voxlet_entity_edit"));
        assert!(
            text.contains("identity_catalog")
                && text.contains("identity_trial")
                && text.contains("also_affected")
        );
        assert!(super::get_prompt("author-entity", &json!({})).is_err());

        let pget = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":2,"method":"prompts/get","params":{"name":"craft-pixel-sprite","arguments":{"subject":"star"}}}),
        )
        .unwrap();
        assert!(pget["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("voxlet_craft_pixel"));

        let schema_res = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"voxlet://schemas/pixel-grid"}}),
        )
        .unwrap();
        let schema_text = schema_res["result"]["contents"][0]["text"]
            .as_str()
            .unwrap();
        let schema_json: serde_json::Value = serde_json::from_str(schema_text).unwrap();
        let recipe = schema_json["example"].clone();

        // 2. Craft L0 sprite directly from the schema example & load into session
        let first_vxc = tmp.join("first.vxc");
        let mut craft_args = recipe.as_object().unwrap().clone();
        craft_args.insert(
            "out_vxc_path".into(),
            json!(first_vxc.display().to_string()),
        );
        let crafted = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"voxlet_craft_pixel","arguments":craft_args}}),
        )
        .unwrap();
        assert_eq!(crafted["result"]["isError"], false);
        assert!(first_vxc.exists());

        // 3. Read voxlet://scene/summary resource to get real IDs
        let summary_res = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"voxlet://scene/summary"}}),
        )
        .unwrap();
        let summary_text = summary_res["result"]["contents"][0]["text"]
            .as_str()
            .unwrap();
        let summary: serde_json::Value = serde_json::from_str(summary_text).unwrap();
        assert_eq!(summary["actors"].as_array().unwrap().len(), 1);
        assert!(summary["quick_embed"]["web_tsx"]
            .as_str()
            .unwrap()
            .contains("<VoxletStage"));

        // 4. Run voxlet_sprite_qa -> returns JSON + inline filmstrip PNG
        let qa = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"voxlet_sprite_qa","arguments":{}}}),
        )
        .unwrap();
        assert_eq!(qa["result"]["isError"], false);
        let qa_content = qa["result"]["content"].as_array().unwrap();
        assert_eq!(qa_content.len(), 2);
        assert_eq!(qa_content[1]["type"], "image");

        // 5. Import the first .vxc back with prefix 'twin_', place & remove an actor
        let imported = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"voxlet_import_pack","arguments":{"path":first_vxc.display().to_string(),"prefix":"twin_"}}}),
        )
        .unwrap();
        assert_eq!(imported["result"]["isError"], false);
        let imp_payload: serde_json::Value =
            serde_json::from_str(imported["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        let twin_rig = imp_payload["imported_rigs"][0]
            .as_str()
            .unwrap()
            .to_string();

        let placed = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"voxlet_actor_place","arguments":{"actor_id":"twin_actor","rig_id":twin_rig,"position":[10.0,0.0,0.0]}}}),
        )
        .unwrap();
        assert_eq!(placed["result"]["isError"], false);
        assert_eq!(session.bundle.as_ref().unwrap().actors.len(), 2);

        let removed = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"voxlet_actor_remove","arguments":{"actor_id":"twin_actor"}}}),
        )
        .unwrap();
        assert_eq!(removed["result"]["isError"], false);
        assert_eq!(session.bundle.as_ref().unwrap().actors.len(), 1);

        // Invalid preview targets must not leave the earlier commands applied.
        let paused = session.sim.as_ref().unwrap().paused;
        let rejected = super::call_send_packet(
            &mut session,
            &json!({"packets":[
                {"cmd":"setPaused","paused":!paused},
                {"cmd":"setBonePreview","actor_id":"*","bone_id":"root","rotation_quat":[0,0,0,1]}
            ]}),
        );
        assert_eq!(rejected["isError"], true);
        assert_eq!(session.sim.as_ref().unwrap().paused, paused);

        // 6. Send HostPackets (speech bubble + persistent GPU particle burst)
        let pkt = handle_mcp_request(
            &mut session,
            &json!({
                "jsonrpc":"2.0","id":10,"method":"tools/call",
                "params":{
                    "name":"voxlet_send_packet",
                    "arguments":{
                        "packets":[
                            {"cmd":"setSpeechBubble","actor_id":"*","text":"Hi MCP","emoji":"✨","duration_ms":3000},
                            {"cmd":"spawnParticleBurst","count":16,"origin":[0.0,0.0,8.0],"speed":12.0,"spread":1.0,"lifetime_sec":1.0,"gravity":-10.0,"size":1.0,"color_rgba":[255,220,80,255],"end_color_rgba":[255,80,40,0],"emissive":0.6,"drag":0.1,"bounce":0.4}
                        ],
                        "step_ms": 50.0
                    }
                }
            }),
        )
        .unwrap();
        assert_eq!(pkt["result"]["isError"], false);
        let pkt_json: serde_json::Value =
            serde_json::from_str(pkt["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(pkt_json["applied"], 2);
        assert_eq!(
            pkt_json["active_speech_bubbles"].as_array().unwrap().len(),
            1
        );

        // 7. Save scene back to disk as .vxc and verify decode
        let saved_vxc = tmp.join("saved.vxc");
        let saved = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"voxlet_save_scene","arguments":{"out_vxc_path":saved_vxc.display().to_string(),"camera_preset_id":"mcp_hero"}}}),
        )
        .unwrap();
        assert_eq!(saved["result"]["isError"], false);
        let raw = std::fs::read(&saved_vxc).unwrap();
        assert_eq!(&raw[0..6], b"VXC1\x06\0");

        // 8. GPU-backed contact strip render_view & GIF render_video (only if GPU adapter available)
        if voxlet_gpu::VoxletGpuRenderer::new_headless(1).is_ok() {
            let strip = handle_mcp_request(
                &mut session,
                &json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"voxlet_render_view","arguments":{"width":96,"height":96,"upscale":1,"timestamps_ms":[0,250,500]}}}),
            )
            .unwrap();
            assert_eq!(strip["result"]["isError"], false);
            assert_eq!(strip["result"]["content"][1]["type"], "image");

            let out_gif = tmp.join("out.gif");
            let vid = handle_mcp_request(
                &mut session,
                &json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"voxlet_render_video","arguments":{"out_path":out_gif.display().to_string(),"fps":6,"duration_ms":500,"width":96,"height":96,"upscale":1}}}),
            )
            .unwrap();
            assert_eq!(vid["result"]["isError"], false);
            assert!(out_gif.exists());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn new_scene_palette_remapping_and_runtime_persistence_closed_loop() {
        use super::super::handle_mcp_request;
        use voxlet_format::{
            BoneVisual, BundleMetadata, CardFacing, EnvironmentSpec, MaterialKind, MaterialPalette,
            MaterialSlot, PixelCardAsset, RigBoneSpec, RigSocketSpec, RigTemplate,
            SocketPartOption, VoxelBrickAsset, VoxelBrickFrame, VoxletLimits, VoxletWorldBundle,
        };

        let mut session = McpSession::default();
        let tmp =
            std::env::temp_dir().join(format!("voxlet-mcp-palette-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 1. Create clean empty stage with voxlet_new_scene (no donor scene needed)
        let created = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"voxlet_new_scene","arguments":{"id":"fresh_stage","sky_day_hex":"#dde4ee"}}}),
        )
        .unwrap();
        assert_eq!(created["result"]["isError"], false);

        // Give slot 2 a matte dark metal color in the base scene and reference it via a brick.
        let dark_metal = MaterialSlot {
            albedo_rgba: [30, 32, 38, 255],
            night_rgba: [15, 16, 20, 255],
            emissive: 0,
            roughness: 200,
            wind_weight: 0,
            kind: MaterialKind::Solid,
        };
        let jade_fire = MaterialSlot {
            albedo_rgba: [40, 240, 160, 255],
            night_rgba: [60, 255, 190, 255],
            emissive: 220,
            roughness: 80,
            wind_weight: 0,
            kind: MaterialKind::EmissiveLantern,
        };

        let base = session.bundle.as_mut().unwrap();
        base.palette.set_slot(2, dark_metal);
        base.bricks.push(VoxelBrickAsset {
            id: "base_cube".into(),
            dims: [1, 1, 1],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "f0".into(),
                voxels: vec![2],
                sparse_surface: None,
            }],
        });

        // Build an external .vxc bundle whose indexed card ALSO uses slot 2, but as glowing jade fire,
        // and whose rig has a socket with a swappable crown part.
        let mut src_pal = MaterialPalette::default();
        src_pal.set_slot(2, jade_fire);
        let mut src_bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "fox_src".into(),
                title: "Fox Src".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: src_pal,
            environment: EnvironmentSpec::default(),
            chunks: vec![],
            bricks: vec![VoxelBrickAsset {
                id: "crown_brick".into(),
                dims: [1, 1, 1],
                pivot: [0.5, 0.5, 0.0],
                frames: vec![VoxelBrickFrame {
                    name: "f0".into(),
                    voxels: vec![2],
                    sparse_surface: None,
                }],
            }],
            cards: vec![PixelCardAsset {
                id: "jade_wisp".into(),
                width: 2,
                height: 2,
                pivot_uv: [0.5, 0.0],
                facing: CardFacing::CameraBillboardYaw,
                frames: vec![vec![2, 2, 0, 2]],
                rgba_frames: vec![],
                card_palette: vec![],
                indexed_delta_frames: vec![],
            }],
            placed_cards: vec![],
            rigs: vec![RigTemplate {
                id: "fox_rig".into(),
                bones: vec![RigBoneSpec {
                    id: "root".into(),
                    parent_index: None,
                    rest_offset: [0.0; 3],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0; 3],
                    visual: BoneVisual::PixelCard {
                        card_id: "jade_wisp".into(),
                        size_voxels: [8.0, 8.0],
                    },
                }],
                clips: vec![],
                walk_reference_speed: 10.0,
                sockets: vec![RigSocketSpec {
                    id: "head_top".into(),
                    label: "Head".into(),
                    bone_id: "root".into(),
                    category: "head".into(),
                    local_offset: [0.0, 0.0, 8.0],
                    local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    local_scale: [1.0; 3],
                    default_part_id: None,
                    hides_bones: vec![],
                    allowed_parts: vec![SocketPartOption {
                        id: "crown".into(),
                        label: "Crown".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "crown_brick".into(),
                            default_frame: 0,
                        },
                    }],
                }],
                extensions: None,
            }],
            surfels: vec![],
            surfel_bindings: vec![],
            splines: vec![],
            actors: vec![],
            director_cues: vec![],
            camera_presets: vec![],
            scroll_tour: vec![],
        };
        let socket = &mut src_bundle.rigs[0].sockets[0];
        let mut inherited = socket.allowed_parts[0].clone();
        inherited.id = "pin".into();
        socket.allowed_parts.push(inherited);
        socket.default_part_id = Some("pin".into());
        let limits = VoxletLimits {
            max_bricks: 1,
            ..VoxletLimits::default()
        };
        assert!(voxlet_compiler::recipe::Assets::from(src_bundle.clone())
            .merge(base.clone(), "large_", &limits)
            .is_err());
        let mut full = base.clone();
        full.palette.slots[1..].fill(dark_metal);
        assert!(voxlet_compiler::recipe::Assets::from(src_bundle.clone())
            .merge(full, "full_", &VoxletLimits::default())
            .unwrap_err()
            .contains("palette overflow"));

        let src_path = tmp.join("fox_src.vxc");
        std::fs::write(&src_path, src_bundle.encode_vxc().unwrap()).unwrap();

        // 2. Import pack -> must remap jade_fire off conflicting slot 2 without touching base slot 2!
        let imp = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"voxlet_import_pack","arguments":{"path":src_path.display().to_string(),"prefix":"fox_"}}}),
        )
        .unwrap();
        assert_eq!(imp["result"]["isError"], false);
        let imp_json: serde_json::Value =
            serde_json::from_str(imp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(imp_json["imported_counts"]["remapped_palette_slots"], 1);

        let merged = session.bundle.as_ref().unwrap();
        assert_eq!(merged.palette.slot(2), dark_metal);
        let imported_card = merged
            .cards
            .iter()
            .find(|c| c.id == "fox_jade_wisp")
            .unwrap();
        let remapped_idx = imported_card.frames[0][0];
        assert_ne!(remapped_idx, 2);
        assert_eq!(merged.palette.slot(remapped_idx), jade_fire);

        // 3. Place actor, equip socket + set night_blend, save .vxc, verify persisted state!
        let placed = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"voxlet_actor_place","arguments":{"actor_id":"fox_hero","rig_id":"fox_fox_rig","position":[0.0,0.0,0.0]}}}),
        )
        .unwrap();
        assert_eq!(placed["result"]["isError"], false);

        let equipped = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"voxlet_send_packet","arguments":{"packets":[
                {"cmd":"setSocketPart","actor_id":"fox_hero","socket_id":"head_top","part_id":"crown"},
                {"cmd":"setNightBlend","value":0.85}
            ]}}}),
        )
        .unwrap();
        assert_eq!(equipped["result"]["isError"], false);

        let place = |session: &mut McpSession, actor: &str| {
            let result = super::super::call_actor_place(
                session,
                &json!({
                    "actor_id":actor, "rig_id":"fox_fox_rig","position":[12.,0.,0.]
                }),
            );
            assert_eq!(result["isError"], false, "{result}");
        };
        place(&mut session, "empty");
        let sim = session.sim.as_mut().unwrap();
        sim.apply_packet(voxlet_sim::packet::HostPacket::SetSocketPart {
            actor_id: "empty".into(),
            socket_id: "head_top".into(),
            part_id: None,
        });
        sim.time_ms = 315;
        sim.camera.yaw_rad = 0.73;
        place(&mut session, "inherited");
        let snapshot = |s: &McpSession| {
            let sim = s.sim.as_ref().unwrap();
            (
                s.bundle.as_ref().unwrap().encode_vxc().unwrap(),
                sim.time_ms,
                sim.camera.yaw_rad,
                sim.actor_sockets("empty"),
                s.source_path.clone(),
            )
        };
        let before = snapshot(&session);
        assert_eq!(before.1, 315);
        assert_eq!(before.2, 0.73);
        assert!(before.3[0].explicit && before.3[0].active_part_id.is_none());
        let duplicate =
            super::call_import_pack(&mut session, &json!({"path":src_path,"prefix":"fox_"}));
        assert_eq!(duplicate["isError"], true);
        assert_eq!(snapshot(&session), before);
        let failed = super::call_save_scene(
            &mut session,
            &json!({"out_vxc_path":src_path.join("bad.vxc")}),
        );
        assert_eq!(failed["isError"], true);
        assert_eq!(snapshot(&session), before);
        assert_eq!(
            std::fs::read(&src_path).unwrap(),
            src_bundle.encode_vxc().unwrap()
        );

        let out_vxc = tmp.join("persisted.vxc");
        let saved = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"voxlet_save_scene","arguments":{"out_vxc_path":out_vxc.display().to_string()}}}),
        )
        .unwrap();
        assert_eq!(saved["result"]["isError"], false);

        let decoded = VoxletWorldBundle::decode_vxc(
            &std::fs::read(&out_vxc).unwrap(),
            &VoxletLimits::default(),
        )
        .unwrap();
        assert!((decoded.environment.night_blend - 0.85).abs() < 1e-4);
        assert_eq!(snapshot(&session).0, before.0);
        assert_eq!(
            decoded.rigs[0].sockets[0].default_part_id.as_deref(),
            Some("pin")
        );
        assert_eq!(decoded.actors[2].rig_id, "fox_fox_rig");
        let replay = voxlet_sim::VoxletSimulation::new(decoded);
        for (id, part) in [
            ("fox_hero", Some("crown")),
            ("empty", None),
            ("inherited", Some("pin")),
        ] {
            assert_eq!(replay.actor_sockets(id)[0].active_part_id.as_deref(), part);
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
