//! Closed-loop MCP tools for saving scenes, editing/importing actors & packs, driving
//! HostPackets (including GPU persistent particles), running Sprite QA filmstrips,
//! and exporting deterministic videos, plus MCP schema resources & workflow prompts.

use std::fs;
use std::path::{Path, PathBuf};

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde_json::{json, Value};
use voxlet_compiler::{load_asset_pack, validate_world_bundle};
use voxlet_format::{
    AspectPreset, BundleMetadata, CameraPreset, EnvironmentSpec, MaterialPalette, MaterialSlot,
    StoryboardSequence, VoxletAssetPack, VoxletLimits, VoxletWorldBundle,
};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;

use super::{
    encode_base64, rebuild_sim_preserving_state, tool_error, tool_text_ok, McpSession,
};
use crate::commands::render_qa::{evaluate_sprite_qa, render_sprite_filmstrip};
use crate::commands::render_video::{render_bundle_video, RenderVideoRequest};
use crate::commands::{bundle_summary_json, is_asset_pack_target, load_or_compile_world, schema};

pub(super) const NAMES: [&str; 7] = [
    "voxlet_new_scene",
    "voxlet_save_scene",
    "voxlet_actor_remove",
    "voxlet_import_pack",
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
            "description": "Validate and export the active MCP session scene (persisting bundle assets, placed/updated/removed actors, imported packs, camera preset, and runtime state like equipped sockets, active clips, and night_blend) as a compressed .vxc v5 bundle.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "out_vxc_path": { "type": "string", "description": "Destination .vxc file path." },
                    "save_camera": { "type": "boolean", "description": "When true (default), persist the current simulation camera as the default/named camera preset before saving." },
                    "camera_preset_id": { "type": "string", "description": "Optional preset ID to create/update when save_camera is true (defaults to first preset or 'mcp_camera')." },
                    "persist_runtime_state": { "type": "boolean", "description": "When true (default), persist live equipped socket default_part_id, active stationary clips, and night_blend into the saved .vxc." }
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
            "name": "voxlet_send_packet",
            "description": "Send one or more Voxlet HostPacket JSON commands (all 31 commands: setAgentState, setSpeechBubble, setSocketPart, setParticleEmitter, spawnParticleBurst, setShatter, setSurfelStyle, playActorClip, etc.) to the active simulation, with optional step_ms advancement.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "packet": { "type": "object", "description": "Single HostPacket JSON object with a 'cmd' tag (see voxlet://schemas/host-packet)." },
                    "packets": {
                        "type": "array",
                        "items": { "type": "object" },
                        "description": "Array of HostPacket JSON objects applied in order."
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
            "description": "Deterministically render the active scene (or a path) to MP4, WebM, MOV, GIF, WebP, or PNG sequence via headless GPU, with optional storyboard events.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "out_path": { "type": "string", "description": "Destination output path (.gif, .webp, .mp4, .webm, .mov, or directory for png-seq)." },
                    "path": { "type": "string", "description": "Optional .vxc or scene.json path (defaults to the active MCP session scene)." },
                    "storyboard_path": { "type": "string", "description": "Optional path to a StoryboardSequence JSON file." },
                    "storyboard": { "type": "object", "description": "Optional inline StoryboardSequence JSON object (see voxlet://schemas/storyboard)." },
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
        "voxlet_send_packet" => call_send_packet(session, args),
        "voxlet_sprite_qa" => call_sprite_qa(session, args),
        "voxlet_render_video" => call_render_video(session, args),
        other => tool_error(format!("unknown loop tool: '{other}'")),
    }
}

fn parse_hex_rgba(raw: &str) -> Result<[u8; 4], String> {
    let hex = raw.trim().trim_start_matches('#');
    let parse_byte = |s: &str| {
        u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex color '{raw}'"))
    };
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

    if let Some(renderer) = session.renderer.as_mut() {
        renderer.upload_bundle(&bundle);
    }
    session.sim = Some(voxlet_sim::VoxletSimulation::new(bundle.clone()));
    session.bundle = Some(bundle);
    session.source_path = None;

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

    let Some(bundle) = session.bundle.as_mut() else {
        return tool_error("no active scene loaded (call voxlet_load_scene or voxlet_craft_pixel first)");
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
                if let Some(pb) = sim.actor_playback(&actor.id) {
                    if let voxlet_format::ActorBehavior::Stationary { clip_id, .. } =
                        &mut actor.behavior
                    {
                        *clip_id = pb.clip_id;
                    }
                }
            }
            for rig in &mut bundle.rigs {
                if rig.sockets.is_empty() {
                    continue;
                }
                let matching_actors: Vec<&str> = bundle
                    .actors
                    .iter()
                    .filter(|a| a.rig_id == rig.id)
                    .map(|a| a.id.as_str())
                    .collect();
                if matching_actors.is_empty() {
                    continue;
                }
                let first_sockets = sim.actor_sockets(matching_actors[0]);
                for sock in &mut rig.sockets {
                    let first_part = first_sockets
                        .iter()
                        .find(|s| s.id == sock.id)
                        .and_then(|s| s.active_part_id.clone());
                    let all_agree = matching_actors[1..].iter().all(|aid| {
                        sim.actor_sockets(aid)
                            .iter()
                            .find(|s| s.id == sock.id)
                            .and_then(|s| s.active_part_id.as_deref())
                            == first_part.as_deref()
                    });
                    if all_agree {
                        sock.default_part_id = first_part;
                    }
                }
            }
        }
    }

    let report = validate_world_bundle(bundle, &VoxletLimits::default());
    if !report.is_valid() {
        return tool_error(format!(
            "cannot save invalid scene ({} errors): {}",
            report.errors.len(),
            report.errors.join("; ")
        ));
    }

    let encoded = match bundle.encode_vxc() {
        Ok(b) => b,
        Err(e) => return tool_error(format!("failed encoding .vxc v5: {e}")),
    };
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                return tool_error(format!(
                    "failed creating directory '{}': {e}",
                    parent.display()
                ));
            }
        }
    }
    if let Err(e) = fs::write(&out_path, &encoded) {
        return tool_error(format!("failed writing '{}': {e}", out_path.display()));
    }

    let path_str = out_path.display().to_string();
    session.source_path = Some(path_str.clone());
    tool_text_ok(json!({
        "ok": true,
        "out_vxc_path": path_str,
        "vxc_bytes": encoded.len(),
        "warnings": report.warnings,
        "summary": bundle_summary_json(bundle, Some(&out_path.display().to_string())),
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
    let next_sim = rebuild_sim_preserving_state(bundle, session.sim.as_ref());
    session.sim = Some(next_sim);
    let remaining: Vec<&str> = bundle.actors.iter().map(|a| a.id.as_str()).collect();
    tool_text_ok(json!({
        "removed_actor_id": actor_id,
        "remaining_actors": remaining,
    }))
}

fn upsert_by_id<T, F>(list: &mut Vec<T>, item: T, id_fn: F)
where
    F: Fn(&T) -> &str,
{
    let target = id_fn(&item);
    if let Some(existing) = list.iter_mut().find(|x| id_fn(x) == target) {
        *existing = item;
    } else {
        list.push(item);
    }
}

fn prefix_id(prefix: &str, id: &str) -> String {
    if prefix.is_empty() {
        id.to_string()
    } else {
        format!("{prefix}{id}")
    }
}

fn is_empty_palette_slot(slot: MaterialSlot) -> bool {
    slot.albedo_rgba[3] == 0 && slot.night_rgba[3] == 0 && slot.emissive == 0
}

fn collect_used_palette_slots(bundle: &VoxletWorldBundle) -> [bool; 256] {
    let mut used = [false; 256];
    used[0] = true;
    for chunk in &bundle.chunks {
        for &idx in &chunk.packed_subblocks {
            if idx != 0 {
                used[idx as usize] = true;
            }
        }
    }
    for brick in &bundle.bricks {
        for frame in &brick.frames {
            for &idx in &frame.voxels {
                if idx != 0 {
                    used[idx as usize] = true;
                }
            }
        }
    }
    for card in &bundle.cards {
        if !card.is_true_color() {
            for frame in &card.frames {
                for &idx in frame {
                    if idx != 0 {
                        used[idx as usize] = true;
                    }
                }
            }
        }
    }
    used
}

fn remap_imported_palette(
    target: &mut VoxletWorldBundle,
    src_palette: Option<&MaterialPalette>,
    bricks: &mut [voxlet_format::VoxelBrickAsset],
    cards: &mut [voxlet_format::PixelCardAsset],
) -> Result<usize, String> {
    let mut src_used = [false; 256];
    let mut any_indexed = false;
    for brick in bricks.iter() {
        for frame in &brick.frames {
            for &idx in &frame.voxels {
                if idx != 0 {
                    src_used[idx as usize] = true;
                    any_indexed = true;
                }
            }
        }
    }
    for card in cards.iter() {
        if !card.is_true_color() {
            for frame in &card.frames {
                for &idx in frame {
                    if idx != 0 {
                        src_used[idx as usize] = true;
                        any_indexed = true;
                    }
                }
            }
        }
    }
    if !any_indexed {
        return Ok(0);
    }
    let Some(src_pal) = src_palette else {
        return Ok(0);
    };

    if target.palette.slots.len() < 256 {
        target
            .palette
            .slots
            .resize(256, MaterialSlot::default());
    }
    let mut target_used = collect_used_palette_slots(target);
    let mut remap = [0u8; 256];
    let mut remapped_count = 0usize;

    for (src_idx, &is_used) in src_used.iter().enumerate().skip(1) {
        if !is_used {
            continue;
        }
        let src_slot = src_pal.slot(src_idx as u8);
        if is_empty_palette_slot(src_slot) {
            remap[src_idx] = 0;
            continue;
        }

        // 1. Reuse an identical existing slot in target palette (preferring same index if equal).
        if target.palette.slots[src_idx] == src_slot {
            remap[src_idx] = src_idx as u8;
            target_used[src_idx] = true;
            continue;
        }
        if let Some(existing_idx) = (1..256).find(|&i| target.palette.slots[i] == src_slot) {
            remap[src_idx] = existing_idx as u8;
            target_used[existing_idx] = true;
            if existing_idx != src_idx {
                remapped_count += 1;
            }
            continue;
        }

        // 2. Allocate a free unreferenced empty slot first, then any unreferenced slot.
        let free_idx = (1..256)
            .find(|&i| !target_used[i] && is_empty_palette_slot(target.palette.slots[i]))
            .or_else(|| (1..256).find(|&i| !target_used[i]));

        let Some(dst_idx) = free_idx else {
            return Err(
                "palette overflow while importing pack: all 255 material slots are actively referenced by existing assets".to_string(),
            );
        };
        target.palette.slots[dst_idx] = src_slot;
        target_used[dst_idx] = true;
        remap[src_idx] = dst_idx as u8;
        if dst_idx != src_idx {
            remapped_count += 1;
        }
    }

    for brick in bricks.iter_mut() {
        for frame in &mut brick.frames {
            for idx in &mut frame.voxels {
                if *idx != 0 {
                    *idx = remap[*idx as usize];
                }
            }
        }
    }
    for card in cards.iter_mut() {
        if !card.is_true_color() {
            for frame in &mut card.frames {
                for idx in frame.iter_mut() {
                    if *idx != 0 {
                        *idx = remap[*idx as usize];
                    }
                }
            }
        }
    }

    Ok(remapped_count)
}

struct ImportedAssetSet<'a> {
    src_palette: Option<&'a MaterialPalette>,
    bricks: Vec<voxlet_format::VoxelBrickAsset>,
    cards: Vec<voxlet_format::PixelCardAsset>,
    rigs: Vec<voxlet_format::RigTemplate>,
    surfels: Vec<voxlet_format::SurfelAsset>,
    surfel_bindings: Vec<voxlet_format::SurfelRigBinding>,
}

fn merge_assets_into_bundle(
    target: &mut VoxletWorldBundle,
    mut src: ImportedAssetSet<'_>,
    prefix: &str,
) -> Result<(Vec<String>, usize, usize, usize, usize), String> {
    let remapped_palette_slots =
        remap_imported_palette(target, src.src_palette, &mut src.bricks, &mut src.cards)?;
    let mut imported_rigs = Vec::with_capacity(src.rigs.len());
    let brick_count = src.bricks.len();
    let card_count = src.cards.len();
    let surfel_count = src.surfels.len();

    for mut b in src.bricks {
        b.id = prefix_id(prefix, &b.id);
        upsert_by_id(&mut target.bricks, b, |x| x.id.as_str());
    }
    for mut c in src.cards {
        c.id = prefix_id(prefix, &c.id);
        upsert_by_id(&mut target.cards, c, |x| x.id.as_str());
    }
    for mut s in src.surfels {
        s.id = prefix_id(prefix, &s.id);
        upsert_by_id(&mut target.surfels, s, |x| x.id.as_str());
    }
    for mut r in src.rigs {
        r.id = prefix_id(prefix, &r.id);
        if !prefix.is_empty() {
            let rewrite_visual = |vis: &mut voxlet_format::BoneVisual| match vis {
                voxlet_format::BoneVisual::Brick { brick_id, .. } => {
                    *brick_id = prefix_id(prefix, brick_id);
                }
                voxlet_format::BoneVisual::PixelCard { card_id, .. } => {
                    *card_id = prefix_id(prefix, card_id);
                }
                voxlet_format::BoneVisual::IkLimb(ik) => {
                    ik.upper_brick_id = prefix_id(prefix, &ik.upper_brick_id);
                    ik.lower_brick_id = prefix_id(prefix, &ik.lower_brick_id);
                }
                voxlet_format::BoneVisual::Empty => {}
            };
            for bone in &mut r.bones {
                rewrite_visual(&mut bone.visual);
            }
            for sock in &mut r.sockets {
                for opt in &mut sock.allowed_parts {
                    rewrite_visual(&mut opt.visual);
                }
            }
        }
        imported_rigs.push(r.id.clone());
        upsert_by_id(&mut target.rigs, r, |x| x.id.as_str());
    }
    for mut sb in src.surfel_bindings {
        sb.rig_id = prefix_id(prefix, &sb.rig_id);
        sb.surfel_id = prefix_id(prefix, &sb.surfel_id);
        if let Some(existing) = target
            .surfel_bindings
            .iter_mut()
            .find(|x| x.rig_id == sb.rig_id && x.surfel_id == sb.surfel_id)
        {
            *existing = sb;
        } else {
            target.surfel_bindings.push(sb);
        }
    }
    Ok((
        imported_rigs,
        brick_count,
        card_count,
        surfel_count,
        remapped_palette_slots,
    ))
}

fn call_import_pack(session: &mut McpSession, args: &Value) -> Value {
    let path_str = match args.get("path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => p,
        _ => return tool_error("missing required string argument 'path'"),
    };
    let prefix = args
        .get("prefix")
        .and_then(Value::as_str)
        .unwrap_or("");
    let Some(bundle) = session.bundle.as_mut() else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    let path = Path::new(path_str);
    let limits = VoxletLimits::default();
    let is_pack = match is_asset_pack_target(path) {
        Ok(v) => v,
        Err(e) => return tool_error(e),
    };

    let merged = if is_pack {
        let pack: VoxletAssetPack = match load_asset_pack(path, &limits) {
            Ok(p) => p,
            Err(e) => return tool_error(format!("failed loading asset pack '{path_str}': {e}")),
        };
        merge_assets_into_bundle(
            bundle,
            ImportedAssetSet {
                src_palette: pack.palette.as_ref(),
                bricks: pack.bricks,
                cards: pack.cards,
                rigs: pack.rigs,
                surfels: pack.surfels,
                surfel_bindings: pack.surfel_bindings,
            },
            prefix,
        )
    } else {
        let src_bundle = match load_or_compile_world(path_str) {
            Ok(b) => b,
            Err(e) => return tool_error(format!("failed loading bundle '{path_str}': {e}")),
        };
        merge_assets_into_bundle(
            bundle,
            ImportedAssetSet {
                src_palette: Some(&src_bundle.palette),
                bricks: src_bundle.bricks,
                cards: src_bundle.cards,
                rigs: src_bundle.rigs,
                surfels: src_bundle.surfels,
                surfel_bindings: src_bundle.surfel_bindings,
            },
            prefix,
        )
    };
    let (imported_rigs, bricks_n, cards_n, surfels_n, remapped_palette_slots) = match merged {
        Ok(v) => v,
        Err(e) => return tool_error(e),
    };

    if let Err(e) = bundle.validate_limits(&limits) {
        return tool_error(format!("imported assets exceed VoxletLimits: {e}"));
    }
    if let Some(renderer) = session.renderer.as_mut() {
        renderer.upload_bundle(bundle);
    }
    let next_sim = rebuild_sim_preserving_state(bundle, session.sim.as_ref());
    session.sim = Some(next_sim);

    tool_text_ok(json!({
        "ok": true,
        "source_path": path_str,
        "prefix": prefix,
        "imported_rigs": imported_rigs,
        "imported_counts": {
            "bricks": bricks_n,
            "cards": cards_n,
            "surfels": surfels_n,
            "remapped_palette_slots": remapped_palette_slots,
        },
        "hint": "Call voxlet_actor_place with one of imported_rigs to place it onto the stage."
    }))
}

fn call_send_packet(session: &mut McpSession, args: &Value) -> Value {
    let mut raw_packets: Vec<Value> = Vec::new();
    if let Some(pkt) = args.get("packet") {
        raw_packets.push(pkt.clone());
    }
    if let Some(arr) = args.get("packets").and_then(Value::as_array) {
        raw_packets.extend(arr.iter().cloned());
    }
    if raw_packets.is_empty() {
        return tool_error("provide 'packet' (object) or non-empty 'packets' (array) — see voxlet://schemas/host-packet");
    }

    let mut parsed: Vec<HostPacket> = Vec::with_capacity(raw_packets.len());
    let mut touched_particles = false;
    for (idx, val) in raw_packets.into_iter().enumerate() {
        match serde_json::from_value::<HostPacket>(val) {
            Ok(p) => {
                if matches!(
                    p,
                    HostPacket::SetParticleEmitter { .. } | HostPacket::SpawnParticleBurst { .. }
                ) {
                    touched_particles = true;
                }
                parsed.push(p);
            }
            Err(e) => {
                return tool_error(format!(
                    "invalid HostPacket at index {idx}: {e} (read resource 'voxlet://schemas/host-packet' for valid cmd formats)"
                ));
            }
        }
    }

    let step_ms = args
        .get("step_ms")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .clamp(0.0, 10_000.0) as f32;

    let (Some(bundle), Some(sim)) = (session.bundle.as_ref(), session.sim.as_mut()) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    let applied = parsed.len();
    for pkt in parsed {
        sim.apply_packet(pkt);
    }

    if step_ms > 0.0 {
        let steps = ((step_ms / 16.667).ceil() as u32).clamp(1, 60);
        let dt = step_ms / steps as f32;
        let step_gpu_particles = touched_particles
            || session
                .renderer
                .as_ref()
                .is_some_and(|r| r.persistent_particles_active());
        if step_gpu_particles {
            if session.renderer.is_none() {
                if let Ok(mut renderer) = VoxletGpuRenderer::new_headless(1) {
                    renderer.upload_bundle(bundle);
                    session.renderer = Some(renderer);
                }
            }
            if let Some(renderer) = session.renderer.as_mut() {
                for _ in 0..steps {
                    let snap = sim.step(dt);
                    let _ = renderer.advance_headless_frame(bundle, &snap);
                }
            } else {
                for _ in 0..steps {
                    let _ = sim.step(dt);
                }
            }
        } else {
            for _ in 0..steps {
                let _ = sim.step(dt);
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

    tool_text_ok(json!({
        "ok": true,
        "applied": applied,
        "step_ms": step_ms,
        "time_ms": sim.time_ms,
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
    let out_path = match args.get("out_path").and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => return tool_error("missing required string argument 'out_path'"),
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
        storyboard,
        storyboard_dir,
        fps: args.get("fps").and_then(Value::as_u64).map(|v| v as u32),
        duration_ms: args.get("duration_ms").and_then(Value::as_u64),
        width: args.get("width").and_then(Value::as_u64).unwrap_or(640) as u32,
        height: args.get("height").and_then(Value::as_u64).unwrap_or(360) as u32,
        aspect,
        upscale: args.get("upscale").and_then(Value::as_u64).unwrap_or(2) as u32,
        clip: args.get("clip").and_then(Value::as_str).map(str::to_string),
        preset: args.get("preset").and_then(Value::as_str).map(str::to_string),
        tour: args.get("tour").and_then(Value::as_bool).unwrap_or(false),
        transparent: args
            .get("transparent")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        format: args.get("format").and_then(Value::as_str).map(str::to_string),
        initial_camera,
        initial_night_blend,
        initial_packets,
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

pub(super) fn read_extra_resource(session: &McpSession, uri: &str) -> Result<Option<String>, String> {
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
                 2. Call `voxlet_craft_pixel` with `mirror_x: true`, `auto_outline`, 2+ animation frames, and `out_vxc_path: \"{out}\"`.\n\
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
                 1. Convert source `.glb/.vrm` via `voxlet_convert_asset` (`representation: \"surfel\"`, `retarget_presets: true`, `load_into_session: true`) or load a scene with `voxlet_load_scene`.\n\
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
    fn mcp_closed_loop_craft_qa_packet_import_remove_save_video_resources_and_prompts() {
        let mut session = McpSession::default();
        let tmp = std::env::temp_dir().join(format!(
            "voxlet-mcp-loop-test-{}",
            std::process::id()
        ));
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
        assert_eq!(plist["result"]["prompts"].as_array().unwrap().len(), 3);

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
        let schema_text = schema_res["result"]["contents"][0]["text"].as_str().unwrap();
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
        let summary_text = summary_res["result"]["contents"][0]["text"].as_str().unwrap();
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
        let twin_rig = imp_payload["imported_rigs"][0].as_str().unwrap().to_string();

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
        assert_eq!(pkt_json["active_speech_bubbles"].as_array().unwrap().len(), 1);

        // 7. Save scene back to disk as .vxc v5 and verify decode
        let saved_vxc = tmp.join("saved.vxc");
        let saved = handle_mcp_request(
            &mut session,
            &json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"voxlet_save_scene","arguments":{"out_vxc_path":saved_vxc.display().to_string(),"camera_preset_id":"mcp_hero"}}}),
        )
        .unwrap();
        assert_eq!(saved["result"]["isError"], false);
        let raw = std::fs::read(&saved_vxc).unwrap();
        assert_eq!(&raw[0..6], b"VXC1\x05\0");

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
        let tmp = std::env::temp_dir().join(format!(
            "voxlet-mcp-palette-persist-{}",
            std::process::id()
        ));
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
        let src_bundle = VoxletWorldBundle {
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
            }],
            surfels: vec![],
            surfel_bindings: vec![],
            splines: vec![],
            actors: vec![],
            director_cues: vec![],
            camera_presets: vec![],
            scroll_tour: vec![],
        };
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
        assert_eq!(
            decoded.rigs[0].sockets[0].default_part_id.as_deref(),
            Some("crown")
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
