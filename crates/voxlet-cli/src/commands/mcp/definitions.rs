//! Tool schemas returned by tools/list.
use super::{effects, entity, loop_tools, recipe, render, video};
use serde_json::{json, Value};

pub(super) fn tool_definitions() -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "voxlet_load_scene",
            "description": "Load a compiled .vxc bundle, scene.json recipe or verified composed scene directory. Refresh a mounted directory with a delta or change its runtime region.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to a .vxc bundle, scene.json or composed scene directory." },
                    "base_scene_id": {"type":"string","description":"Use the previously mounted scene_id when refreshing the same directory after world_accept. Retain unchanged actors and camera."},
                    "delta":{"type":"object","description":"Pass the delta returned by world_delta plus base_scene_id to avoid reading full target payloads."},
                    "region":{"type":["object","null"],"description":"Load actors whose authored pivots fall in [min,max) world coordinates. Omit on refresh to retain the current window or use null to clear it.",
                        "required":["min","max"],"additionalProperties":false,"properties":{
                            "min":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},
                            "max":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},
                            "always_loaded":{"type":"array","items":{"type":"string"},"uniqueItems":true}
                        }
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        }),
        json!({
            "name":"voxlet_observe_sites",
            "description":"Read resident uses and occupancy from the mounted publication at its current live pose. Returns a control cursor, scene_id and base_revision. Refresh stale mounts first.",
            "inputSchema":crate::commands::schema::authoring::site_filter()
        }),
        json!({
            "name":"voxlet_world_edit",
            "description":"Preview actor changes and ordered strokes across resident assets together. Prepare with generation and edit, poll status, then apply or cancel by job_id. Undo one whole batch with generation. Stage with generation, library and scene only when ready for a guarded trial. Paint requires an operation_id at stage. No implicit acceptance.",
            "inputSchema":{"type":"object","required":["op"],"additionalProperties":false,
                "properties":{"op":{"enum":["status","prepare","apply","cancel","undo","stage"]},
                    "generation":{"type":"integer","minimum":0,"description":"Use the latest generation from load, status, apply or undo."},
                    "job_id":{"type":"integer","minimum":1},
                    "edit":crate::commands::schema::authoring::live_edit_schema(),
                    "library":{"type":"string"},"scene":{"type":"string","description":"Mounted directory relative to library."},
                    "operation_id":{"type":"string","description":"Unique operation ID for staging any preview that includes paint."}
                },
                "allOf":[
                    {"if":{"properties":{"op":{"const":"prepare"}}},"then":{"required":["generation","edit"]}},
                    {"if":{"properties":{"op":{"enum":["apply","cancel"]}}},"then":{"required":["job_id"]}},
                    {"if":{"properties":{"op":{"const":"undo"}}},"then":{"required":["generation"]}},
                    {"if":{"properties":{"op":{"const":"stage"}}},"then":{"required":["generation","library","scene"]}}
                ]
            }
        }),
        json!({
            "name": "voxlet_performance",
            "description": "Read loaded surface points, estimated scene GPU bytes and the last submitted draw in this MCP session. No rendering or playback advance. Use voxlet_render_view for a new sample and render/readback time. No continuous FPS or Studio cache in this host.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "voxlet_scene_graph",
            "description": "Inspect the active bundle's authored placements, spatial relations, issues and preset framing. Read current placement via voxlet_send_packet with observe.",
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
            "description": "Update an actor's authored position, yaw, scale or active clip in the scene and simulation. Placement edits stop a stationary actor's current move. Omitted fields retain their live values.",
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
            "description": "Frame the live camera around the current placement and scale of selected actors (all by default). Bounds are estimated from the rig before animation offsets.",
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
            "description": "Read-only PNG of the current pose (omit time) or an isolated replay of the loaded bundle at explicit times. Replay uses the selected clips and camera, excluding live effects, transient parameters and unsaved poses. During a bone or view preview, only the current pose is available. To move playback, send seekTimeMs through voxlet_send_packet.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "width": { "type": "integer", "minimum": 16, "maximum": 4096, "description": "Output width in pixels (or per-tile width when timestamps_ms is set, clamped to 512)." },
                    "height": { "type": "integer", "minimum": 16, "maximum": 4096, "description": "Output height in pixels (or per-tile height when timestamps_ms is set, clamped to 512)." },
                    "upscale": { "type": "integer", "minimum": 1, "maximum": 8, "description": "Pixel-art integer upscale factor." },
                    "night_blend": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Temporary lighting for this image only. To persist, send setNightBlend." },
                    "time_ms": { "type": "integer", "minimum": 0, "maximum": render::MAX_REPLAY_MS, "description": "Replay timestamp in milliseconds. Omit to inspect the current live pose." },
                    "diag_views": { "type": "boolean", "description": "When true, render the 6-view diagnostic sheet with 3D world grid, Z ticks, and AABB wireframes." },
                    "overlay_grid": { "type": "boolean", "description": "When true, overlay the 3D world coordinate grid, Z ticks, and color-coded actor AABB wireframes on the single rendered view." },
                    "timestamps_ms": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 0, "maximum": render::MAX_REPLAY_MS },
                        "minItems": 2,
                        "maxItems": 8,
                        "description": "Replay each timestamp independently in the requested order and return a labeled PNG strip. Omit time_ms and diag_views with this option."
                    }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_convert_asset",
            "description": "Convert images, spritesheets and meshes to .vxc. inspect_editable reads the original and lists mesh nodes without writing. With out_vxc_path, editable_out also requests a separate editable project. For a rigid rest copy only, supply static_parts and editable_out without playback options. Check editable.editable and editable.out before claiming a source was saved.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input_path": { "type": "string", "description": "Source image, spritesheet, or .glb/.vrm/.obj path." },
                    "out_vxc_path": { "type": "string", "description": "Destination .vxc for conversion. With editable_out use a separate new path or an identical retry." },
                    "inspect_editable": { "type":"boolean", "description":"Read-only mesh classification. Supply input_path and optionally id, resolution and static_parts. No playback, output files or session change." },
                    "static_parts": {
                        "type":"object","additionalProperties":false,"required":["source_content_id","parts"],
                        "description":"Explicit .glb/.vrm rest copy. Use static_inventory.source_content_id and confirmed node_idx values. The first part is the root. Drops unselected nodes, original rig and clips. Inspect first, then request a new editable_out.",
                        "properties":{
                            "source_content_id":{"type":"string","minLength":1},
                            "parts":{"type":"array","minItems":1,"items":{"type":"object","additionalProperties":false,"required":["part","nodes"],
                                "properties":{"part":{"type":"string","minLength":1},"nodes":{"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"integer","minimum":0}}}}}
                        }
                    },
                    "editable_out": { "type":"string", "minLength":1, "description":"Mesh only. Save the editable source in a fresh directory when supported. Existing projects are preserved. Playback-only options do not carry into the source." },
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
                "required": ["input_path"],
                "if": {"required":["inspect_editable"],"properties":{"inspect_editable":{"const":true}}},
                "then": {"propertyNames":{"enum":["input_path","id","resolution","inspect_editable","static_parts"]}},
                "else": {
                    "if":{"required":["static_parts"]},
                    "then":{"required":["editable_out"],"propertyNames":{"enum":["input_path","id","resolution","inspect_editable","static_parts","editable_out"]}},
                    "else":{"required":["out_vxc_path"]}
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "voxlet_craft_pixel",
            "description": "Create a pixel sprite, accessory, icon or VFX prop from a palette + ASCII frames. Set clips[].looped=false to play once and hold the final frame. Returns Sprite QA metrics and loads for voxlet_render_view by default. Keep the editable source with out_recipe_path. To reopen without changing the session, supply only read_recipe_path.",
            "inputSchema": recipe::input_schema()
        }),
    ];
    tools.push(effects::definition());
    tools.extend(entity::definitions());
    tools.extend(loop_tools::definitions());
    tools.extend(video::definitions());
    tools
}
