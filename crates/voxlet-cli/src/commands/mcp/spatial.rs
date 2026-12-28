//! Place and frame actors against the active session.

use super::{placement, tool_error, tool_text_ok, McpSession};
use serde_json::{json, Value};
use voxlet_compiler::{
    estimate_actor_aabb, resolve_recipe_spatial_rules, ActorPlacementSpec, SpatialPlacementRule,
};
use voxlet_format::{
    ActorBehavior, SceneActorSpec, SurfaceMode, VoxletLimits, VoxletWorldBundle, WorldAabb,
};
use voxlet_sim::{packet::HostPacket, VoxletSimulation};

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

pub(super) fn rebuild_sim_preserving_state(
    bundle: &VoxletWorldBundle,
    previous: Option<VoxletSimulation>,
) -> VoxletSimulation {
    if let Some(mut sim) = previous {
        sim.reconcile_members(bundle.clone());
        sim
    } else {
        VoxletSimulation::new(bundle.clone())
    }
}

pub(super) fn call_actor_place(session: &mut McpSession, args: &Value) -> Value {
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
        return tool_error(format!("actor '{actor_id}' already exists in active scene"));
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

    {
        let mut anchors;
        let bundle = if let Some(sim) = session.sim.as_ref().filter(|_| !rules.is_empty()) {
            anchors = placement::Framing::sample(bundle, sim);
            anchors.scene_for_append()
        } else {
            &mut *bundle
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
    }

    let placed = bundle.actors.last().expect("just-pushed actor must exist");
    let final_pos = placed.initial_position;
    let final_yaw = placed.initial_yaw;
    let final_scale = placed.scale;
    let aabb = estimate_actor_aabb(bundle, placed);

    let next_sim = rebuild_sim_preserving_state(bundle, session.sim.take());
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

pub(super) fn call_actor_update(session: &mut McpSession, args: &Value) -> Value {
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
    let new_yaw = args
        .get("yaw_rad")
        .and_then(Value::as_f64)
        .map(|v| v as f32);
    let new_scale = args
        .get("scale")
        .and_then(Value::as_f64)
        .map(|v| (v as f32).max(0.01));
    let new_clip = args
        .get("clip_id")
        .and_then(Value::as_str)
        .map(str::to_string);

    let Some(actor) = bundle.actors.iter_mut().find(|a| a.id == actor_id) else {
        return tool_error(format!("actor '{actor_id}' not found in active scene"));
    };

    if let Some(sim) = session.sim.as_mut() {
        if let Err(reason) = placement::edit_override(sim, actor, new_pos, new_yaw, new_scale) {
            return tool_error(reason);
        }
    }
    if let Some(pos) = new_pos {
        actor.initial_position = pos;
    }
    if let Some(yaw) = new_yaw {
        actor.initial_yaw = yaw;
    }
    if let Some(scale) = new_scale {
        actor.scale = scale;
    }
    let mut warnings: Vec<String> = Vec::new();
    if let Some(ref cid) = new_clip {
        match &mut actor.behavior {
            ActorBehavior::Stationary { clip_id, .. } | ActorBehavior::Synced { clip_id, .. } => {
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

    let mut next_sim = rebuild_sim_preserving_state(bundle, session.sim.take());
    if let Some(cid) = new_clip {
        next_sim.apply_packet(HostPacket::PlayActorClip {
            actor_id,
            clip_id: cid,
        });
    }
    session.sim = Some(next_sim);
    tool_text_ok(updated_json)
}

// Route manual framing through the same write as a host packet. It cancels
// an in-flight preset glide and invalidates decisions made against the old view.
fn set_camera(sim: &mut VoxletSimulation, camera: voxlet_sim::CameraState) -> Result<(), String> {
    sim.try_apply_packet(HostPacket::SetCamera {
        target: camera.target.to_array(),
        yaw_rad: camera.yaw_rad,
        pitch_rad: camera.pitch_rad,
        ortho_height_voxels: camera.ortho_height_voxels,
    })
}

pub(super) fn call_camera_frame(session: &mut McpSession, args: &Value) -> Value {
    let (Some(bundle), Some(sim)) = (session.bundle.as_ref(), session.sim.as_mut()) else {
        return tool_error("no active scene loaded (call voxlet_load_scene first)");
    };

    // Stage the whole edit. A bad target must not apply an earlier preset.
    let mut camera = sim.camera;
    let mut edited = false;
    if let Some(preset_id) = args.get("preset_id").and_then(Value::as_str) {
        let Some(preset) = bundle.camera_presets.iter().find(|p| p.id == preset_id) else {
            return tool_error(format!("camera preset '{preset_id}' not found"));
        };
        camera = preset.into();
        edited = true;
    }

    if let Some(v) = args.get("target") {
        match parse_vec3(v, "target") {
            Ok(t) => camera.target = t.into(),
            Err(e) => return tool_error(e),
        }
        edited = true;
    }
    if let Some(yaw) = args.get("yaw_rad").and_then(Value::as_f64) {
        camera.yaw_rad = yaw as f32;
        edited = true;
    }
    if let Some(pitch) = args.get("pitch_rad").and_then(Value::as_f64) {
        camera.pitch_rad = (pitch as f32).clamp(-1.45, 1.45);
        edited = true;
    }
    if let Some(h) = args.get("ortho_height_voxels").and_then(Value::as_f64) {
        camera.ortho_height_voxels = (h as f32).clamp(4.0, 2000.0);
        edited = true;
    }

    if edited {
        if let Err(reason) = set_camera(sim, camera) {
            return tool_error(reason);
        }
    }
    tool_text_ok(json!({
        "target": sim.camera.target.to_array(),
        "yaw_rad": sim.camera.yaw_rad,
        "pitch_rad": sim.camera.pitch_rad,
        "ortho_height_voxels": sim.camera.ortho_height_voxels
    }))
}

pub(super) fn call_camera_frame_object(session: &mut McpSession, args: &Value) -> Value {
    let (Some(bundle), Some(sim)) = (session.bundle.as_mut(), session.sim.as_mut()) else {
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
            if ids.is_empty() {
                None
            } else {
                Some(ids)
            }
        }
        None => None,
    };

    let view = placement::Framing::sample(bundle, sim);
    let bundle = view.scene();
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

    let camera = voxlet_sim::CameraState {
        target: center.into(),
        yaw_rad: yaw,
        pitch_rad: pitch,
        ortho_height_voxels: ortho_h,
    };
    if let Err(reason) = set_camera(sim, camera) {
        return tool_error(reason);
    }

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
