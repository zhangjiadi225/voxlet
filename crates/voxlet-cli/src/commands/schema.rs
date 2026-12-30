//! Single-source declarative JSON Schema & minimal valid examples (`voxlet schema`).
//!
//! Shared between the `voxlet schema <kind>` CLI command and `voxlet://schemas/<kind>` MCP
//! resources so unfamiliar AI agents never have to guess JSON recipe shapes or enum tags.

pub(crate) mod authoring;
mod effects;
mod planes;
pub(crate) use authoring::{edit_schema, query_schema};
use serde_json::{json, Value};
use voxlet_compiler::entity::ENTITY_SCHEMA_VERSION;

pub struct SchemaDoc {
    pub kind: &'static str,
    pub summary: &'static str,
    pub used_by: &'static str,
    pub schema: fn() -> Value,
    pub example: fn() -> Value,
}

pub(crate) const SCHEMA_KINDS: &[SchemaDoc] = &[
    SchemaDoc {
        kind: "pixel-grid",
        summary: "L0 zero-image ASCII pixel-grid sprite / Socket accessory recipe",
        used_by: "voxlet craft-pixel <recipe.json> --out-vxc out.vxc | MCP voxlet_craft_pixel",
        schema: pixel_grid_schema,
        example: pixel_grid_example,
    },
    SchemaDoc {
        kind: "scene",
        summary: "Declarative scene recipe combining Asset Packs, CSG ops, actors, and cameras",
        used_by: "voxlet build <scene.json> --out out.vxc",
        schema: scene_schema,
        example: scene_example,
    },
    SchemaDoc {
        kind: "pack",
        summary: "Reusable Asset Pack manifest referencing .vox bricks, PNG cards, and .rig.json",
        used_by: "voxlet pack-build <pack.json> --out out.vxpack",
        schema: pack_schema,
        example: pack_example,
    },
    SchemaDoc {
        kind: "entity",
        summary: "File-based entity recipe with a shared anchor and @rep_key references",
        used_by: "voxlet entity build <entity.json> --out out_dir",
        schema: entity_schema,
        example: entity_example,
    },
    authoring::LIVE_SOURCE,
    authoring::QUERY,
    authoring::EDIT,
    planes::PLANES,
    SchemaDoc {
        kind: "storyboard",
        summary: "Deterministic timeline of camera, clip, VFX, agent-state, and morph events for video export",
        used_by: "voxlet render-video <scene.vxc> --storyboard <sb.json> --out demo.mp4 | MCP voxlet_render_video",
        schema: storyboard_schema,
        example: storyboard_example,
    },
    SchemaDoc {
        kind: "effects",
        summary: "Independent JSON array of EffectCommand objects shared with FFI, video replay, and GPU-free binding checks",
        used_by: "voxlet effects <fx.json> --scene scene.vxc | voxlet render-video --effects <fx.json> | MCP voxlet_effects / voxlet_render_video",
        schema: effects_schema,
        example: effects_example,
    },
    SchemaDoc {
        kind: "host-packet",
        summary: "Runtime JSON control packets for Web (<VoxletStage />), React Native (<VoxletView />), Desktop Pet, and MCP voxlet_send_packet",
        used_by: "stage.sendPacket(pkt) | MCP voxlet_send_packet | desktop-pet bridge POST /event",
        schema: host_packet_schema,
        example: host_packet_example,
    },
    SchemaDoc {
        kind: "batch-manifest",
        summary: "Multi-core heterogeneous asset factory manifest for voxlet batch",
        used_by: "voxlet batch <manifest.json> --out out_dir --render-qa",
        schema: batch_manifest_schema,
        example: batch_manifest_example,
    },
];

pub(crate) fn lookup(kind: &str) -> Option<&'static SchemaDoc> {
    let norm = kind.trim().to_ascii_lowercase().replace('_', "-");
    // Preserve the response kind for scripts and MCP clients using the original URI.
    if norm == "entity-v5" {
        const ORIGINAL: SchemaDoc = SchemaDoc {
            kind: "entity-v5",
            ..authoring::LIVE_SOURCE
        };
        return Some(&ORIGINAL);
    }
    SCHEMA_KINDS.iter().find(|s| s.kind == norm)
}

pub(crate) fn schema_bundle_json(doc: &SchemaDoc) -> Value {
    json!({
        "kind": doc.kind,
        "summary": doc.summary,
        "used_by": doc.used_by,
        "schema": (doc.schema)(),
        "example": (doc.example)(),
    })
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut kind: Option<String> = None;
    let mut example_only = false;
    let mut schema_only = false;
    let mut list_only = false;
    let mut as_json = false;

    for arg in args {
        match arg.as_str() {
            "--example" => example_only = true,
            "--schema" => schema_only = true,
            "--list" => list_only = true,
            "--json" => as_json = true,
            other if !other.starts_with('-') => kind = Some(other.to_string()),
            other => return Err(format!("unknown option '{other}'")),
        }
    }

    if list_only || kind.is_none() {
        if as_json {
            let items: Vec<Value> = SCHEMA_KINDS
                .iter()
                .map(|s| json!({ "kind": s.kind, "summary": s.summary, "used_by": s.used_by }))
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "schemas": items }))
                    .map_err(|e| e.to_string())?
            );
        } else {
            println!("Available Voxlet schemas (pass `voxlet schema <kind> --example` for copy-paste JSON):");
            for s in SCHEMA_KINDS {
                println!(
                    "  {:15} {}\n                  used by: {}",
                    s.kind, s.summary, s.used_by
                );
            }
        }
        return Ok(());
    }

    let k = kind.unwrap();
    let doc = lookup(&k).ok_or_else(|| {
        let names: Vec<&str> = SCHEMA_KINDS.iter().map(|s| s.kind).collect();
        format!(
            "unknown schema kind '{k}' (expected one of: {})",
            names.join(", ")
        )
    })?;

    if example_only && schema_only {
        return Err("choose at most one of --example or --schema".into());
    }

    let out = if example_only {
        (doc.example)()
    } else if schema_only {
        (doc.schema)()
    } else {
        schema_bundle_json(doc)
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
    );
    Ok(())
}

pub(super) fn pixel_grid_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "PixelGridRecipe",
        "type": "object",
        "required": ["palette", "frames"],
        "properties": {
            "id": { "type": "string", "default": "pixel_sprite" },
            "world_height_voxels": { "type": "number", "default": 20.0 },
            "fps": { "type": "number", "default": 6.0 },
            "mirror_x": { "type": "boolean", "default": false, "description": "Mirror half-width rows horizontally for symmetric sprites" },
            "mirror_center_overlap": { "type": "boolean", "default": false },
            "auto_outline": { "type": ["string", "null"], "description": "Optional #RRGGBB hex color for automatic 1px 4-connected outline" },
            "padding": { "type": "integer", "default": 1, "minimum": 0, "maximum": 16 },
            "indexed_delta": { "type": ["boolean", "null"], "default": true, "description": "Use Indexed-Delta. Null selects automatic encoding for four or more frames." },
            "palette": {
                "type": "object",
                "additionalProperties": { "type": "string", "description": "#RGB, #RRGGBB, or #RRGGBBAA hex color ('.' and space are transparent)" }
            },
            "frames": {
                "type": "array",
                "items": { "type": "array", "items": { "type": "string" } },
                "description": "Animation frames as arrays of equal-length ASCII palette-key rows"
            },
            "clips": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["id", "start_frame", "end_frame_incl"],
                    "properties": {
                        "id": { "type": "string" },
                        "start_frame": { "type": "integer", "minimum": 0 },
                        "end_frame_incl": { "type": "integer", "minimum": 0 },
                        "looped": { "type": "boolean", "default": true, "description": "Set false to play once and hold end_frame_incl. The first clip is the initial action." },
                        "fps": { "type": "number", "default": 6.0 }
                    }
                }
            }
        }
    })
}

fn pixel_grid_example() -> Value {
    json!({
        "id": "star_buddy",
        "world_height_voxels": 20.0,
        "fps": 4.0,
        "mirror_x": true,
        "auto_outline": "#18202c",
        "padding": 1,
        "palette": {
            "y": "#ffd94a",
            "h": "#fff4b8",
            "e": "#18202c"
        },
        "frames": [
            [
                "...y",
                "..yh",
                "yyhh",
                ".yey",
                "..yy",
                ".y.y"
            ],
            [
                "....",
                "...y",
                "..yh",
                "yyhh",
                ".yey",
                ".y.y"
            ]
        ],
        "clips": [
            { "id": "idle", "start_frame": 0, "end_frame_incl": 1, "fps": 4.0 }
        ]
    })
}

fn scene_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "SceneRecipeSpec",
        "type": "object",
        "required": ["meta", "environment"],
        "properties": {
            "meta": {
                "type": "object",
                "required": ["id", "title", "author", "description"],
                "properties": {
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "author": { "type": "string" },
                    "description": { "type": "string" }
                }
            },
            "packs": { "type": "array", "items": { "type": "string" }, "description": "Relative paths to pack.json, pack dirs, or .vxpack files" },
            "environment": { "type": "object", "description": "World bounds, ground Z, sky/sun lighting" },
            "world_ops": { "type": "array", "description": "CSG voxel ops: fill_box, dithered_box, subtract_box, timber_pavilion, foliage_tree, ..." },
            "actors": { "type": "array", "description": "Placed SceneActorSpec instances referencing rig_id from packs" },
            "camera_presets": { "type": "array", "description": "Named CameraPreset entries" },
            "spatial_placements": { "type": "array", "description": "Declarative ground-snapped / relative-anchor actor placements" },
            "auto_frame_cameras": { "type": "array", "description": "Auto-framed camera presets computed from actor AABBs" }
        }
    })
}

fn scene_example() -> Value {
    json!({
        "meta": {
            "id": "minimal_stage",
            "title": "Minimal Voxlet Stage",
            "author": "Voxlet",
            "description": "Minimal valid scene.json with ground slab and default camera"
        },
        "packs": [],
        "environment": {
            "world_min": [-32.0, -32.0, 0.0],
            "world_max": [32.0, 32.0, 48.0],
            "base_ground_z": 0.0,
            "night_blend": 0.0,
            "silk_bg_day_rgba": [232, 224, 206, 255],
            "silk_bg_night_rgba": [18, 24, 42, 255]
        },
        "world_ops": [
            { "op": "fill_box", "min": [-16, -16, 0], "max": [16, 16, 1], "material": 1 }
        ],
        "actors": [],
        "camera_presets": [
            {
                "id": "hero",
                "name": "Hero View",
                "target": [0.0, 0.0, 10.0],
                "yaw_rad": 0.0,
                "pitch_rad": 0.25,
                "ortho_height_voxels": 36.0
            }
        ]
    })
}

fn pack_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "AssetPackManifest",
        "type": "object",
        "required": ["meta"],
        "properties": {
            "meta": {
                "type": "object",
                "required": ["id", "name", "version", "author", "license", "description"],
                "properties": {
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "version": { "type": "string" },
                    "author": { "type": "string" },
                    "license": { "type": "string" },
                    "description": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } }
                }
            },
            "palette": { "type": ["object", "null"] },
            "bricks": { "type": "array", "items": { "type": "object", "required": ["id", "file"] } },
            "cards": { "type": "array", "items": { "type": "object", "required": ["id", "file"] } },
            "rigs": { "type": "array", "items": { "type": "string" }, "description": "Relative paths to .rig.json files" }
        }
    })
}

fn pack_example() -> Value {
    json!({
        "meta": {
            "id": "my_pack",
            "name": "My Asset Pack",
            "version": "1.0.0",
            "author": "Voxlet",
            "license": "MIT",
            "description": "Reusable Voxlet Asset Pack manifest",
            "tags": ["sprite", "demo"]
        },
        "palette": {
            "name": "basic",
            "slots": [
                { "index": 1, "name": "stone", "albedo_rgba": [168, 176, 188, 255] }
            ]
        },
        "bricks": [],
        "cards": [],
        "rigs": []
    })
}

fn entity_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "EntityManifest",
        "type": "object",
        "required": ["schema_version", "entity_id", "representations"],
        "properties": {
            "schema_version": { "const": ENTITY_SCHEMA_VERSION },
            "entity_id": { "type": "string" },
            "display_name": { "type": "string" },
            "license": { "type": "string", "default": "MIT" },
            "world_height_voxels": { "type": "number", "default": 28.0 },
            "anchor_image": { "type": ["string", "null"] },
            "representations": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "required": ["kind"],
                    "properties": {
                        "kind": { "enum": ["pixel_grid", "sprite_sheet", "sprite_video", "layers_auto", "mesh"] }
                    }
                }
            },
            "storyboard": { "type": ["string", "null"], "description": "Optional storyboard JSON using @<rep_key> targets" }
        }
    })
}

fn entity_example() -> Value {
    json!({
        "schema_version": ENTITY_SCHEMA_VERSION,
        "entity_id": "star_buddy",
        "display_name": "Star Buddy",
        "license": "MIT",
        "world_height_voxels": 24.0,
        "anchor_image": null,
        "representations": {
            "l0": { "kind": "pixel_grid", "src": "pixel_grid.json" }
        }
    })
}

fn storyboard_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "StoryboardSequence",
        "type": "object",
        "required": ["id", "title", "fps", "duration_ms", "events"],
        "properties": {
            "id": { "type": "string" },
            "title": { "type": "string" },
            "fps": { "type": "integer", "minimum": 1, "maximum": 120 },
            "duration_ms": { "type": "integer", "minimum": 16 },
            "aspect": { "enum": ["landscape16x9", "portrait9x16", "square1x1", "custom"], "default": "landscape16x9" },
            "transparent_bg": { "type": "boolean", "default": false },
            "events": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["time_ms", "event"],
                    "properties": {
                        "time_ms": { "type": "integer", "minimum": 0 },
                        "event": {
                            "type": "object",
                            "required": ["kind"],
                            "properties": {
                                "actor_id": {
                                    "type": "string",
                                    "description": "Actor ID for an actor event. An empty string selects the first actor in the current scene, including after a morph. '*' uses the command's wildcard behavior."
                                },
                                "kind": {
                                    "enum": [
                                        "play_clip", "camera_preset", "night_blend", "pixel_upscale",
                                        "agent_state", "speech_bubble", "trigger_shatter",
                                        "trigger_implode", "set_shatter", "cross_form_morph", "play_actor_particles",
                                        "set_socket_part", "spawn_particle_burst",
                                        "set_particle_emitter", "set_render_style", "set_emotion"
                                    ]
                                }
                            }
                        }
                    }
                }
            }
        }
    })
}

fn storyboard_example() -> Value {
    json!({
        "id": "demo_reel",
        "title": "Demo Reel",
        "fps": 30,
        "duration_ms": 3000,
        "aspect": "square1x1",
        "transparent_bg": false,
        "events": [
            { "time_ms": 0, "event": { "kind": "play_clip", "actor_id": "*", "clip_id": "idle" } },
            { "time_ms": 800, "event": { "kind": "speech_bubble", "actor_id": "*", "text": "Hello Voxlet!", "emoji": "✨", "duration_ms": 1800 } },
            { "time_ms": 1500, "event": { "kind": "night_blend", "value": 0.85 } },
            { "time_ms": 2200, "event": { "kind": "trigger_shatter" } }
        ]
    })
}

fn host_packet_schema() -> Value {
    let commands = [
        ("setNightBlend", json!({ "value": "number 0..1" })),
        (
            "setCamera",
            json!({ "target": "[x,y,z]", "yaw_rad": "number", "pitch_rad": "number", "ortho_height_voxels": "number (>0)" }),
        ),
        ("panCamera", json!({ "dx": "number", "dy": "number" })),
        ("zoomCamera", json!({ "factor": "number (>0)" })),
        (
            "orbitCamera",
            json!({ "dyaw": "number (rad)", "dpitch": "number (rad)" }),
        ),
        ("selectPreset", json!({ "id": "string (preset id)" })),
        ("setTourPlaying", json!({ "playing": "boolean" })),
        ("setPaused", json!({ "paused": "boolean" })),
        (
            "setTimeScale",
            json!({ "scale": "number, negative for reverse on stationary casts" }),
        ),
        ("seekTimeMs", json!({ "time_ms": "integer >= 0" })),
        (
            "seekTimeline",
            json!({ "time_ms": "integer >= 0", "group": "optional sync group or * for all stationary actors. Omit for world clock only." }),
        ),
        (
            "playActorClip",
            json!({ "actor_id": "string ('*' for all)", "clip_id": "string" }),
        ),
        (
            "setActorPoseLayer",
            json!({ "actor_id": "one actor ID", "layer": "{root_bone_id, clip_id, weight (0..1)} for local transforms on one bone subtree, or null to remove" }),
        ),
        (
            "setActorJointSprings",
            json!({ "actor_id": "one actor ID", "joints": "replace all damped rotations with [{bone_id, axis:[x,y,z], rest_deg, initial_deg, max_deg, frequency_hz, damping_ratio, velocity_deg_s?, start_ms?}]. Axis is local and nonzero. Use 0 < Hz < 100 and positive damping. Omit start_ms to trigger now. [] clears." }),
        ),
        (
            "setActorPoseLayers",
            json!({ "actor_id": "one actor ID", "layers": "replace all disjoint subtrees with [{root_bone_id, clip_id, weight (0..1), start_ms?}]. Omit start_ms to continue the same root and clip or start at the current scene time. [] clears all." }),
        ),
        (
            "setClipMarkers",
            json!({ "actor_id": "one actor ID", "clip_id": "logical clip ID", "markers": "array of {name, time_ms} in clip range, [] for completion only or null to remove" }),
        ),
        (
            "playActorSequence",
            json!({ "actor_id": "one actor ID", "clips": "nonempty list of clip IDs, last keeps its loop mode", "priority": "optional integer 0..255, default 0" }),
        ),
        (
            "spawnActor",
            json!({ "actor_id": "unused ID", "template_id": "stationary actor", "position": "absolute [x,y,z]", "yaw": "radians" }),
        ),
        ("despawnActor", json!({ "actor_id": "runtime instance ID" })),
        (
            "setActorTransform",
            json!({ "actor_id": "one stationary actor ID", "position": "absolute [x,y,z] world coordinates", "yaw": "radians", "scale": "optional positive uniform scale, preserve if omitted", "duration_ms": "optional scene milliseconds, 0 places immediately" }),
        ),
        (
            "resetActorTransform",
            json!({ "actor_id": "one stationary actor ID" }),
        ),
        (
            "seekActorClip",
            json!({ "actor_id": "string", "clip_id": "string", "progress": "number 0..1", "frame_index": "optional integer|null" }),
        ),
        (
            "seekActorTimeMs",
            json!({ "actor_id": "single actor ID", "clip_id": "string", "time_ms": "integer >= 0, local clip time" }),
        ),
        (
            "setBonePreview",
            json!({
                "actor_id": "one actor ID, no wildcard",
                "bone_id": "bone on that actor's rig",
                "rotation_quat": "finite nonzero [x,y,z,w] in parent coordinates including rest rotation, or null to clear this bone. One preview per actor. Play and seek clear it."
            }),
        ),
        (
            "setViewRotationPreview",
            json!({
                "actor_id": "one actor ID, no wildcard",
                "driver_id": "view-relative bone TRS driver",
                "input_deg": "azimuth of an existing driver sample",
                "rotation_quat": "finite nonzero [x,y,z,w] replacing this sample's relative rotation, or null to clear this key. Shares the actor preview slot. Play and seek clear it."
            }),
        ),
        (
            "setParticleEmitter",
            json!({
                "enabled": "boolean",
                "rate": "number (particles/sec)",
                "origin": "[x, y, z] world position",
                "speed": "number (world units/sec)",
                "spread": "number (cone half-angle radians, 0..PI)",
                "lifetime_sec": "number (> 0)",
                "gravity": "number (signed Z acceleration, e.g. -24.0)",
                "size": "number (particle size in voxels)",
                "color_rgba": "[r, g, b, a] 0..255 start color",
                "end_color_rgba": "[r, g, b, a] 0..255 end color",
                "emissive": "number (>= 0)",
                "drag": "number (>= 0)",
                "bounce": "number (0..1 ground restitution)"
            }),
        ),
        (
            "spawnParticleBurst",
            json!({
                "count": "integer >= 1",
                "origin": "[x, y, z] world position",
                "speed": "number (world units/sec)",
                "spread": "number (cone half-angle radians, 0..PI)",
                "lifetime_sec": "number (> 0)",
                "gravity": "number (signed Z acceleration, e.g. -24.0)",
                "size": "number (particle size in voxels)",
                "color_rgba": "[r, g, b, a] 0..255 start color",
                "end_color_rgba": "[r, g, b, a] 0..255 end color",
                "emissive": "number (>= 0)",
                "drag": "number (>= 0)",
                "bounce": "number (0..1 ground restitution)"
            }),
        ),
        ("setShatter", json!({ "amount": "number 0..1" })),
        ("triggerShatter", json!({})),
        ("setImplode", json!({ "amount": "number 0..1" })),
        ("triggerImplode", json!({})),
        (
            "playActorParticles",
            json!({ "actor_id": "ID or *", "motion": "eclipse | transit | ripple | wind | sand | levitate | scan | breathe", "duration_ms": "positive u32" }),
        ),
        (
            "setActorParticles",
            json!({ "actor_id": "ID or *", "motion": "same as playActorParticles", "progress": "0..1, endpoints clear" }),
        ),
        ("setPixelUpscale", json!({ "upscale": "integer 1..8" })),
        (
            "setTransitionConfig",
            json!({ "p1x": "number", "p1y": "number", "p2x": "number", "p2y": "number", "duration_ms": "number", "subframe_smooth": "boolean", "clip_morph": "boolean", "arc_strength": "number" }),
        ),
        (
            "setAgentState",
            json!({ "actor_id": "string", "state": "idle|thinking|coding|talking|celebrate|error|sleeping" }),
        ),
        (
            "setLookAt",
            json!({ "actor_id": "string", "x": "number -1..1", "y": "number -1..1" }),
        ),
        (
            "setAudioLevel",
            json!({ "actor_id": "string", "level": "number 0..1" }),
        ),
        (
            "setSpeechBubble",
            json!({ "actor_id": "string", "text": "string", "emoji": "optional string|null", "duration_ms": "integer" }),
        ),
        (
            "setRenderStyle",
            json!({ "transparent_bg": "boolean", "parallax_strength": "number", "dof_strength": "number", "sprite_lighting": "number" }),
        ),
        (
            "setSecondaryMotion",
            json!({ "enabled": "boolean", "breathing_amp": "number", "sway_amp": "number" }),
        ),
        (
            "pointerInteract",
            json!({ "actor_id": "string", "dx": "number", "dy": "number", "impulse": "boolean" }),
        ),
        (
            "setAgentStateMachine",
            json!({ "spec": "{ default_state, rules: [{ state, clip_id, transition_ms, motion_boost }], secondary_motion: { breathing_amp, breathing_hz, sway_amp_rad, sway_hz, squash_strength, blink_interval_ms } }" }),
        ),
        (
            "setEmotion",
            json!({ "actor_id": "string", "emotion": "string", "intensity": "number 0..1" }),
        ),
        (
            "setAgentParam",
            json!({ "actor_id": "string", "name": "string", "value": "number" }),
        ),
        (
            "clearAgentParam",
            json!({ "actor_id": "string", "name": "string" }),
        ),
        (
            "setSocketPart",
            json!({ "actor_id": "string", "socket_id": "string", "part_id": "string|null" }),
        ),
        (
            "setSurfelStyle",
            json!({ "outline": "optional boolean|null", "lod_bias": "number", "use_compute_skin": "boolean" }),
        ),
    ];
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "VoxletHostPacket",
        "type": "object",
        "required": ["cmd"],
        "properties": {
            "cmd": {
                "enum": commands.iter().map(|(name, _)| name).collect::<Vec<_>>()
            }
        },
        "commands": commands.into_iter().collect::<std::collections::BTreeMap<_, _>>(),
        "note": "All command fields sit directly on the top-level JSON object alongside 'cmd'. Use `voxlet inspect <bundle.vxc> --summary --json` (or MCP resource `voxlet://scene/summary`) to get exact actor_id, clip_id, socket_id, and preset IDs."
    })
}

fn host_packet_example() -> Value {
    json!([
        { "cmd": "setCamera", "target": [0,0,13], "yaw_rad": 0, "pitch_rad": 0, "ortho_height_voxels": 36 },
        { "cmd": "playActorClip", "actor_id": "*", "clip_id": "idle" },
        { "cmd": "setActorPoseLayer", "actor_id": "actor", "layer": { "root_bone_id": "arm", "clip_id": "wave", "weight": 0.75 } },
        { "cmd": "setActorJointSprings", "actor_id": "actor", "joints": [{ "bone_id": "head", "axis": [0,0,1], "rest_deg": 0, "initial_deg": 12, "max_deg": 20, "frequency_hz": 3, "damping_ratio": 0.5 }] },
        { "cmd": "setActorPoseLayers", "actor_id": "actor", "layers": [{ "root_bone_id": "arm", "clip_id": "wave", "weight": 0.75 }, { "root_bone_id": "head", "clip_id": "nod", "weight": 1.0, "start_ms": 200 }] },
        { "cmd": "setClipMarkers", "actor_id": "actor", "clip_id": "wave", "markers": [{"name": "accent", "time_ms": 120}] },
        { "cmd": "playActorSequence", "actor_id": "actor", "clips": ["wave", "idle"] },
        { "cmd": "seekActorTimeMs", "actor_id": "actor", "clip_id": "idle", "time_ms": 250 },
        { "cmd": "seekTimeline", "group": "*", "time_ms": 500 },
        { "cmd": "setAgentState", "actor_id": "*", "state": "coding" },
        { "cmd": "setAgentParam", "actor_id": "actor", "name": "energy", "value": 0.0 },
        { "cmd": "clearAgentParam", "actor_id": "actor", "name": "energy" },
        { "cmd": "setSpeechBubble", "actor_id": "*", "text": "Tests passed!", "emoji": "✨", "duration_ms": 4000 },
        { "cmd": "setSocketPart", "actor_id": "*", "socket_id": "head", "part_id": "wizard_hat" },
        {
            "cmd": "spawnParticleBurst",
            "count": 48,
            "origin": [0.0, 0.0, 14.0],
            "speed": 18.0,
            "spread": 1.2,
            "lifetime_sec": 1.4,
            "gravity": -24.0,
            "size": 1.2,
            "color_rgba": [255, 220, 90, 255],
            "end_color_rgba": [255, 90, 40, 0],
            "emissive": 0.8,
            "drag": 0.25,
            "bounce": 0.45
        }
    ])
}

fn effects_schema() -> Value {
    effects::schema()
}

fn effects_example() -> Value {
    serde_json::to_value(crate::commands::effects::example_commands(None))
        .expect("serialize effects example")
}

fn batch_manifest_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "VoxletBatchManifest",
        "type": "object",
        "required": ["jobs"],
        "properties": {
            "jobs": {
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["id", "kind"],
                    "properties": {
                        "id": { "type": "string" },
                        "kind": { "enum": ["pixel_grid", "sprite_sheet", "sprite_actions", "sprite_dir", "layers", "mesh", "image_hd", "video_hd"] },
                        "label": { "type": "string" },
                        "license": { "type": "string" }
                    }
                }
            }
        }
    })
}

fn batch_manifest_example() -> Value {
    json!({
        "jobs": [
            { "id": "star_buddy", "kind": "pixel_grid", "src": "star_buddy.json", "license": "MIT" },
            { "id": "hero_3d", "kind": "mesh", "src": "hero.glb", "representation": "surfel", "resolution": 192, "retarget_presets": true, "license": "MIT" }
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_compiler::{AssetPackManifest, EntityManifest, PixelGridRecipe, SceneRecipeSpec};
    use voxlet_format::StoryboardSequence;
    use voxlet_sim::packet::HostPacket;

    #[test]
    fn all_schema_examples_parse_against_real_rust_types() {
        let _: PixelGridRecipe =
            serde_json::from_value(pixel_grid_example()).expect("pixel-grid example valid");
        let _: SceneRecipeSpec =
            serde_json::from_value(scene_example()).expect("scene example valid");
        let _: AssetPackManifest =
            serde_json::from_value(pack_example()).expect("pack example valid");
        let _: EntityManifest =
            serde_json::from_value(entity_example()).expect("entity example valid");
        let _: StoryboardSequence =
            serde_json::from_value(storyboard_example()).expect("storyboard example valid");
        let fx: Vec<voxlet_gpu::EffectCommand> =
            serde_json::from_value(effects_example()).expect("effects example valid");
        assert!(!fx.is_empty());
        let packets: Vec<HostPacket> =
            serde_json::from_value(host_packet_example()).expect("host-packet examples valid");
        assert!(packets.len() >= 5);
        let hp_schema = host_packet_schema();
        let enum_cmds = hp_schema["properties"]["cmd"]["enum"].as_array().unwrap();
        let cmd_docs = hp_schema["commands"].as_object().unwrap();
        assert_eq!(enum_cmds.len(), cmd_docs.len());
        assert!(enum_cmds.iter().any(|cmd| cmd == "setBonePreview"));
        assert!(enum_cmds.iter().any(|cmd| cmd == "setViewRotationPreview"));
        assert!(enum_cmds.iter().any(|cmd| cmd == "seekActorTimeMs"));
        assert!(enum_cmds.iter().any(|cmd| cmd == "seekTimeline"));
        for packet in host_packet_example().as_array().unwrap() {
            assert!(enum_cmds.contains(&packet["cmd"]), "undocumented {packet}");
        }
        for cmd in enum_cmds {
            let name = cmd.as_str().unwrap();
            assert!(
                cmd_docs.contains_key(name),
                "host_packet_schema.commands missing entry for '{name}'"
            );
        }
        assert!(batch_manifest_example()["jobs"].as_array().unwrap().len() >= 2);

        let source = lookup("entity-source").unwrap();
        let original = lookup("entity-v5").unwrap();
        assert_eq!(original.kind, "entity-v5");
        assert_eq!((original.example)(), (source.example)());
        assert_eq!((original.schema)(), (source.schema)());

        for doc in SCHEMA_KINDS {
            assert!(lookup(doc.kind).is_some());
            let bundle = schema_bundle_json(doc);
            assert_eq!(bundle["kind"].as_str(), Some(doc.kind));
        }
    }
}
