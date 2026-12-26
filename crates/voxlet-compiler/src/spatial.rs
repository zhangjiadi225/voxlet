//! Semantic 3D scene graph builder, declarative spatial placement solver, and auto-framing.
//!
//! All placement/framing rules live in JSON recipes (`SceneRecipeSpec`) so `.vxc` v2 binary
//! layout stays completely unchanged and domain-agnostic.

pub mod clearance;

use std::collections::HashMap;

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_format::{
    ActorBehavior, BoneVisual, CameraFramingReport, CameraPreset, EnvironmentSpec, SceneActorSpec,
    SceneGraphNode, SceneNodeKind, SemanticSceneGraph, SpatialEdge, SpatialInspectReport,
    SpatialIssue, SpatialIssueSeverity, SpatialRelationKind, SurfaceMode, VoxletWorldBundle,
    WorldAabb, CHUNK_SIDE,
};

const SUPPORT_TOLERANCE_VOXELS: f32 = 1.5;
const NEAR_DISTANCE_VOXELS: f32 = 20.0;
const OVERLAP_EDGE_MIN_VOLUME: f32 = 0.5;
const OVERLAP_ISSUE_MIN_VOLUME: f32 = 1.0;
const DEFAULT_CAMERA_ASPECT: f32 = 16.0 / 9.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum SpatialPlacementRule {
    PlaceOnGround,
    PlaceOnDeck {
        deck_id: String,
    },
    RelativeTo {
        anchor_actor_id: String,
        offset: [f32; 3],
        face_anchor: bool,
    },
    AvoidOverlap {
        min_clearance: f32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActorPlacementSpec {
    pub actor_id: String,
    pub rules: Vec<SpatialPlacementRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoFrameCameraRule {
    pub preset_id: String,
    pub name: String,
    #[serde(default)]
    pub target_actor_ids: Vec<String>,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub fill_ratio: f32,
}

#[derive(Debug, Clone, Copy)]
struct CameraBasis {
    right: Vec3,
    forward: Vec3,
    up: Vec3,
}

/// Camera orthonormal basis mirroring `crates/voxlet-gpu/src/camera_uniform.rs`.
fn camera_basis(yaw_rad: f32, pitch_rad: f32) -> CameraBasis {
    let (sin_y, cos_y) = yaw_rad.sin_cos();
    let (sin_p, cos_p) = pitch_rad.sin_cos();
    let right = Vec3::new(cos_y, sin_y, 0.0).normalize();
    let forward = Vec3::new(-sin_y * cos_p, cos_y * cos_p, -sin_p).normalize();
    let up = right.cross(forward).normalize();
    CameraBasis { right, forward, up }
}

fn sample_ground_z(env: &EnvironmentSpec, x: f32, y: f32) -> f32 {
    let [gw, gd] = env.height_grid_dims;
    if gw < 2 || gd < 2 || env.height_grid_z.len() < (gw * gd) as usize {
        return env.base_ground_z;
    }
    let span_x = (env.world_max[0] - env.world_min[0]).max(1e-3);
    let span_y = (env.world_max[1] - env.world_min[1]).max(1e-3);
    let ux = ((x - env.world_min[0]) / span_x).clamp(0.0, 1.0) * (gw - 1) as f32;
    let uy = ((y - env.world_min[1]) / span_y).clamp(0.0, 1.0) * (gd - 1) as f32;

    let x0 = (ux.floor() as u32).min(gw - 1);
    let y0 = (uy.floor() as u32).min(gd - 1);
    let x1 = (x0 + 1).min(gw - 1);
    let y1 = (y0 + 1).min(gd - 1);
    let tx = ux - x0 as f32;
    let ty = uy - y0 as f32;

    let idx = |ix: u32, iy: u32| -> usize { (iy * gw + ix) as usize };
    let z00 = env.height_grid_z[idx(x0, y0)];
    let z10 = env.height_grid_z[idx(x1, y0)];
    let z01 = env.height_grid_z[idx(x0, y1)];
    let z11 = env.height_grid_z[idx(x1, y1)];

    let z0 = z00 + (z10 - z00) * tx;
    let z1 = z01 + (z11 - z01) * tx;
    z0 + (z1 - z0) * ty
}

fn sample_support_surface(
    env: &EnvironmentSpec,
    x: f32,
    y: f32,
    mode: SurfaceMode,
) -> (String, SceneNodeKind, f32) {
    if mode == SurfaceMode::ElevatedOrGround {
        for deck in &env.elevated_decks {
            if let Some(dz) = deck.sample_z(x, y) {
                return (deck.id.clone(), SceneNodeKind::ElevatedDeck, dz);
            }
        }
    }
    (
        "terrain".to_string(),
        SceneNodeKind::Terrain,
        sample_ground_z(env, x, y),
    )
}

fn expand_aabb(acc: &mut Option<WorldAabb>, p: Vec3) {
    match acc {
        Some(b) => {
            b.min[0] = b.min[0].min(p.x);
            b.min[1] = b.min[1].min(p.y);
            b.min[2] = b.min[2].min(p.z);
            b.max[0] = b.max[0].max(p.x);
            b.max[1] = b.max[1].max(p.y);
            b.max[2] = b.max[2].max(p.z);
        }
        None => {
            *acc = Some(WorldAabb {
                min: p.to_array(),
                max: p.to_array(),
            });
        }
    }
}

fn aabb_corners(b: WorldAabb) -> [Vec3; 8] {
    let [x0, y0, z0] = b.min;
    let [x1, y1, z1] = b.max;
    [
        Vec3::new(x0, y0, z0),
        Vec3::new(x1, y0, z0),
        Vec3::new(x0, y1, z0),
        Vec3::new(x1, y1, z0),
        Vec3::new(x0, y0, z1),
        Vec3::new(x1, y0, z1),
        Vec3::new(x0, y1, z1),
        Vec3::new(x1, y1, z1),
    ]
}

fn safe_quat(raw: [f32; 4]) -> Quat {
    let q = Quat::from_array(raw);
    if q.length_squared() > 1e-6 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn estimate_actor_aabb_with_maps(
    bundle: &VoxletWorldBundle,
    actor: &SceneActorSpec,
    brick_map: &HashMap<&str, usize>,
    card_map: &HashMap<&str, usize>,
    rig_map: &HashMap<&str, usize>,
) -> WorldAabb {
    let scale = actor.scale.max(0.01);
    let actor_rot = Quat::from_rotation_z(actor.initial_yaw);
    let actor_pos = Vec3::from_array(actor.initial_position);

    let Some(&rig_idx) = rig_map.get(actor.rig_id.as_str()) else {
        return WorldAabb {
            min: [
                actor_pos.x - 1.5 * scale,
                actor_pos.y - 1.5 * scale,
                actor_pos.z,
            ],
            max: [
                actor_pos.x + 1.5 * scale,
                actor_pos.y + 1.5 * scale,
                actor_pos.z + 4.0 * scale,
            ],
        };
    };
    let rig = &bundle.rigs[rig_idx];

    let mut bone_pos = Vec::with_capacity(rig.bones.len());
    let mut bone_rot = Vec::with_capacity(rig.bones.len());
    let mut bone_scale = Vec::with_capacity(rig.bones.len());
    let mut acc: Option<WorldAabb> = None;

    for (bi, bone) in rig.bones.iter().enumerate() {
        let local_t = Vec3::from_array(bone.rest_offset);
        let local_r = safe_quat(bone.rest_rotation_quat);
        let local_s = Vec3::from_array(bone.rest_scale);

        let (world_p, world_r, world_s) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => {
                let p_idx = pi as usize;
                let ps: Vec3 = bone_scale[p_idx];
                let pr: Quat = bone_rot[p_idx];
                let pp: Vec3 = bone_pos[p_idx];
                (pp + pr * (local_t * ps), pr * local_r, ps * local_s)
            }
            _ => (local_t, local_r, local_s),
        };
        bone_pos.push(world_p);
        bone_rot.push(world_r);
        bone_scale.push(world_s);

        let to_world = |local_v: Vec3| -> Vec3 {
            actor_pos + actor_rot * ((world_p + world_r * (local_v * world_s)) * scale)
        };

        let override_brick = actor
            .visual_overrides
            .iter()
            .find(|ov| ov.bone_id == bone.id)
            .map(|ov| ov.brick_id.as_str());

        let expand_brick = |acc: &mut Option<WorldAabb>, brick_id: &str| {
            if let Some(&b_idx) = brick_map.get(brick_id) {
                let brick = &bundle.bricks[b_idx];
                let dims = Vec3::new(
                    brick.dims[0] as f32,
                    brick.dims[1] as f32,
                    brick.dims[2] as f32,
                );
                let pivot = Vec3::from_array(brick.pivot);
                let bmin = -dims * pivot;
                let bmax = dims * (Vec3::ONE - pivot);
                for corner in aabb_corners(WorldAabb {
                    min: bmin.to_array(),
                    max: bmax.to_array(),
                }) {
                    expand_aabb(acc, to_world(corner));
                }
            }
        };

        if let Some(ov_id) = override_brick {
            expand_brick(&mut acc, ov_id);
            continue;
        }

        match &bone.visual {
            BoneVisual::Empty => {}
            BoneVisual::Brick { brick_id, .. } => {
                expand_brick(&mut acc, brick_id.as_str());
            }
            BoneVisual::PixelCard {
                card_id,
                size_voxels,
            } => {
                let pivot_uv = card_map
                    .get(card_id.as_str())
                    .map(|&ci| bundle.cards[ci].pivot_uv)
                    .unwrap_or([0.5, 0.0]);
                let w = size_voxels[0].max(0.5);
                let h = size_voxels[1].max(0.5);
                let min_x = -w * pivot_uv[0];
                let max_x = w * (1.0 - pivot_uv[0]);
                let min_z = -h * pivot_uv[1];
                let max_z = h * (1.0 - pivot_uv[1]);
                let half_y = 0.5f32;
                for corner in aabb_corners(WorldAabb {
                    min: [min_x, -half_y, min_z],
                    max: [max_x, half_y, max_z],
                }) {
                    expand_aabb(&mut acc, to_world(corner));
                }
            }
            BoneVisual::IkLimb(ik) => {
                let half_pad = [ik.upper_brick_id.as_str(), ik.lower_brick_id.as_str()]
                    .iter()
                    .filter_map(|id| brick_map.get(id))
                    .map(|&bi| {
                        let b = &bundle.bricks[bi];
                        (b.dims[0].min(b.dims[1]) as f32) * 0.5
                    })
                    .fold(0.5f32, f32::max);
                let rest = Vec3::from_array(ik.rest_target);
                let max_reach = (ik.upper_len + ik.lower_len).max(0.5);
                let clamped_target = if rest.length() > max_reach {
                    rest.normalize() * max_reach
                } else {
                    rest
                };
                for anchor in [Vec3::ZERO, clamped_target] {
                    expand_aabb(
                        &mut acc,
                        to_world(anchor + Vec3::new(-half_pad, -half_pad, 0.0)),
                    );
                    expand_aabb(
                        &mut acc,
                        to_world(anchor + Vec3::new(half_pad, half_pad, 0.0)),
                    );
                }
            }
        }
    }

    for binding in &bundle.surfel_bindings {
        if binding.rig_id != rig.id {
            continue;
        }
        let Some(surfel) = bundle.surfels.iter().find(|s| s.id == binding.surfel_id) else {
            continue;
        };
        if let Some(skin) = &surfel.skin {
            if !skin.bone_local_bounds.is_empty() {
                for (lj, &(bmin, bmax)) in skin.bone_local_bounds.iter().enumerate() {
                    let Some(&gi) = skin.joint_palette.get(lj) else {
                        continue;
                    };
                    let bi = gi as usize;
                    if bi >= bone_pos.len() {
                        continue;
                    }
                    let wp = bone_pos[bi];
                    let wr = bone_rot[bi];
                    let ws = bone_scale[bi];
                    for corner in aabb_corners(WorldAabb {
                        min: bmin,
                        max: bmax,
                    }) {
                        let p = actor_pos + actor_rot * ((wp + wr * (corner * ws)) * scale);
                        expand_aabb(&mut acc, p);
                    }
                }
                continue;
            }
        }
        let root_bi = binding
            .root_bone_id
            .as_deref()
            .and_then(|rid| rig.bones.iter().position(|b| b.id == rid))
            .unwrap_or(0);
        let (wp, wr, ws) = if root_bi < bone_pos.len() {
            (bone_pos[root_bi], bone_rot[root_bi], bone_scale[root_bi])
        } else {
            (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)
        };
        for corner in aabb_corners(WorldAabb {
            min: surfel.bounds_min,
            max: surfel.bounds_max,
        }) {
            let p = actor_pos + actor_rot * ((wp + wr * (corner * ws)) * scale);
            expand_aabb(&mut acc, p);
        }
    }

    acc.unwrap_or(WorldAabb {
        min: [
            actor_pos.x - 1.5 * scale,
            actor_pos.y - 1.5 * scale,
            actor_pos.z,
        ],
        max: [
            actor_pos.x + 1.5 * scale,
            actor_pos.y + 1.5 * scale,
            actor_pos.z + 4.0 * scale,
        ],
    })
}

/// Estimates an actor's tight world-space AABB from its rig bones, visual overrides, and scale.
pub fn estimate_actor_aabb(bundle: &VoxletWorldBundle, actor: &SceneActorSpec) -> WorldAabb {
    let brick_map: HashMap<&str, usize> = bundle
        .bricks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();
    let card_map: HashMap<&str, usize> = bundle
        .cards
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.as_str(), i))
        .collect();
    let rig_map: HashMap<&str, usize> = bundle
        .rigs
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i))
        .collect();
    estimate_actor_aabb_with_maps(bundle, actor, &brick_map, &card_map, &rig_map)
}

/// Deterministically resolves declarative placement rules and auto-framed camera presets.
pub fn resolve_recipe_spatial_rules(
    bundle: &mut VoxletWorldBundle,
    placements: &[ActorPlacementSpec],
    auto_cameras: &[AutoFrameCameraRule],
) {
    if !placements.is_empty() {
        let actor_indices: HashMap<String, usize> = bundle
            .actors
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.clone(), i))
            .collect();

        for spec in placements {
            let Some(&idx) = actor_indices.get(&spec.actor_id) else {
                continue;
            };
            for rule in &spec.rules {
                match rule {
                    SpatialPlacementRule::PlaceOnGround => {
                        let [x, y, _] = bundle.actors[idx].initial_position;
                        let z = sample_ground_z(&bundle.environment, x, y);
                        bundle.actors[idx].initial_position[2] = z;
                    }
                    SpatialPlacementRule::PlaceOnDeck { deck_id } => {
                        if let Some(deck) = bundle
                            .environment
                            .elevated_decks
                            .iter()
                            .find(|d| d.id == *deck_id)
                        {
                            let [x, y, _] = bundle.actors[idx].initial_position;
                            let cx = x.clamp(deck.x_min, deck.x_max);
                            let cy = y.clamp(deck.y_min, deck.y_max);
                            let cz = deck.sample_z(cx, cy).unwrap_or(deck.edge_z);
                            bundle.actors[idx].initial_position = [cx, cy, cz];
                        }
                    }
                    SpatialPlacementRule::RelativeTo {
                        anchor_actor_id,
                        offset,
                        face_anchor,
                    } => {
                        if let Some(&anchor_idx) = actor_indices.get(anchor_actor_id) {
                            let anchor_pos = bundle.actors[anchor_idx].initial_position;
                            let new_pos = [
                                anchor_pos[0] + offset[0],
                                anchor_pos[1] + offset[1],
                                anchor_pos[2] + offset[2],
                            ];
                            bundle.actors[idx].initial_position = new_pos;
                            if *face_anchor {
                                let dx = anchor_pos[0] - new_pos[0];
                                let dy = anchor_pos[1] - new_pos[1];
                                if dx * dx + dy * dy > 1e-6 {
                                    bundle.actors[idx].initial_yaw = dy.atan2(dx);
                                }
                            }
                        }
                    }
                    SpatialPlacementRule::AvoidOverlap { min_clearance } => {
                        let clearance = min_clearance.max(0.0);
                        for _ in 0..4 {
                            let mut moved = false;
                            let my_aabb = estimate_actor_aabb(bundle, &bundle.actors[idx]);
                            let my_size = my_aabb.size();
                            let my_center = my_aabb.center();

                            for other_idx in 0..bundle.actors.len() {
                                if other_idx == idx {
                                    continue;
                                }
                                let other_aabb =
                                    estimate_actor_aabb(bundle, &bundle.actors[other_idx]);
                                let other_size = other_aabb.size();
                                let other_center = other_aabb.center();

                                let z_overlap = my_aabb.min[2] < other_aabb.max[2]
                                    && my_aabb.max[2] > other_aabb.min[2];
                                if !z_overlap {
                                    continue;
                                }
                                let dx = my_center[0] - other_center[0];
                                let dy = my_center[1] - other_center[1];
                                let req_x = (my_size[0] + other_size[0]) * 0.5 + clearance;
                                let req_y = (my_size[1] + other_size[1]) * 0.5 + clearance;
                                let pen_x = req_x - dx.abs();
                                let pen_y = req_y - dy.abs();

                                if pen_x > 0.0 && pen_y > 0.0 {
                                    if pen_x <= pen_y {
                                        let dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                                        bundle.actors[idx].initial_position[0] += dir * pen_x;
                                    } else {
                                        let dir = if dy >= 0.0 { 1.0 } else { -1.0 };
                                        bundle.actors[idx].initial_position[1] += dir * pen_y;
                                    }
                                    moved = true;
                                }
                            }
                            if !moved {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    if !auto_cameras.is_empty() {
        let brick_map: HashMap<&str, usize> = bundle
            .bricks
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let card_map: HashMap<&str, usize> = bundle
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.as_str(), i))
            .collect();
        let rig_map: HashMap<&str, usize> = bundle
            .rigs
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), i))
            .collect();

        for cam_rule in auto_cameras {
            let mut union_aabb: Option<WorldAabb> = None;
            for actor in &bundle.actors {
                let selected = cam_rule.target_actor_ids.is_empty()
                    || cam_rule.target_actor_ids.iter().any(|id| id == &actor.id);
                if selected {
                    let b = estimate_actor_aabb_with_maps(
                        bundle, actor, &brick_map, &card_map, &rig_map,
                    );
                    union_aabb = Some(match union_aabb {
                        Some(acc) => acc.union(&b),
                        None => b,
                    });
                }
            }

            let target_box = union_aabb.unwrap_or(WorldAabb {
                min: bundle.environment.world_min,
                max: bundle.environment.world_max,
            });
            let basis = camera_basis(cam_rule.yaw_rad, cam_rule.pitch_rad);
            let center = Vec3::from_array(target_box.center());
            let mut min_u = f32::INFINITY;
            let mut max_u = f32::NEG_INFINITY;
            let mut min_v = f32::INFINITY;
            let mut max_v = f32::NEG_INFINITY;
            for corner in aabb_corners(target_box) {
                let rel = corner - center;
                let u = rel.dot(basis.right);
                let v = rel.dot(basis.up);
                min_u = min_u.min(u);
                max_u = max_u.max(u);
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
            let span_u = (max_u - min_u).max(1.0);
            let span_v = (max_v - min_v).max(1.0);
            let fill = cam_rule.fill_ratio.clamp(0.1, 0.98);
            let need_v = span_v / fill;
            let ortho_h = need_v
                .max(span_u / (fill * DEFAULT_CAMERA_ASPECT))
                .clamp(16.0, 1200.0);

            let preset = CameraPreset {
                id: cam_rule.preset_id.clone(),
                name: cam_rule.name.clone(),
                target: center.to_array(),
                yaw_rad: cam_rule.yaw_rad,
                pitch_rad: cam_rule.pitch_rad,
                ortho_height_voxels: ortho_h,
            };

            if let Some(existing) = bundle.camera_presets.iter_mut().find(|p| p.id == preset.id) {
                *existing = preset;
            } else {
                bundle.camera_presets.push(preset);
            }
        }
    }
}

fn active_clip_name(behavior: &ActorBehavior) -> Option<String> {
    match behavior {
        ActorBehavior::Stationary { clip_id, .. } => Some(clip_id.clone()),
        ActorBehavior::SplinePatrol { walk_clip_id, .. } => Some(walk_clip_id.clone()),
        ActorBehavior::FormationFollow { active_clip_id, .. } => Some(active_clip_id.clone()),
    }
}

fn is_stationary(actor: &SceneActorSpec) -> bool {
    matches!(actor.behavior, ActorBehavior::Stationary { .. })
}

fn project_aabb_rect(
    aabb: WorldAabb,
    origin: Vec3,
    basis: CameraBasis,
) -> (f32, f32, f32, f32, f32) {
    let mut u_min = f32::INFINITY;
    let mut u_max = f32::NEG_INFINITY;
    let mut v_min = f32::INFINITY;
    let mut v_max = f32::NEG_INFINITY;
    for c in aabb_corners(aabb) {
        let rel = c - origin;
        let u = rel.dot(basis.right);
        let v = rel.dot(basis.up);
        u_min = u_min.min(u);
        u_max = u_max.max(u);
        v_min = v_min.min(v);
        v_max = v_max.max(v);
    }
    let depth = (Vec3::from_array(aabb.center()) - origin).dot(basis.forward);
    (u_min, u_max, v_min, v_max, depth)
}

/// Builds a semantic scene graph, detects spatial issues, and evaluates camera framing.
pub fn inspect_world_bundle(bundle: &VoxletWorldBundle) -> SpatialInspectReport {
    let env = &bundle.environment;
    let brick_map: HashMap<&str, usize> = bundle
        .bricks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();
    let card_map: HashMap<&str, usize> = bundle
        .cards
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.as_str(), i))
        .collect();
    let rig_map: HashMap<&str, usize> = bundle
        .rigs
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.as_str(), i))
        .collect();

    let mut nodes: Vec<SceneGraphNode> = Vec::new();
    let mut edges: Vec<SpatialEdge> = Vec::new();
    let mut issues: Vec<SpatialIssue> = Vec::new();

    if !bundle.chunks.is_empty() {
        let side = CHUNK_SIDE as f32;
        let mut terrain_aabb: Option<WorldAabb> = None;
        for ch in &bundle.chunks {
            let min = [
                ch.coord[0] as f32 * side,
                ch.coord[1] as f32 * side,
                ch.coord[2] as f32 * side,
            ];
            let max = [min[0] + side, min[1] + side, min[2] + side];
            let cb = WorldAabb { min, max };
            terrain_aabb = Some(match terrain_aabb {
                Some(acc) => acc.union(&cb),
                None => cb,
            });
        }
        if let Some(aabb) = terrain_aabb {
            nodes.push(SceneGraphNode {
                id: "terrain".to_string(),
                kind: SceneNodeKind::Terrain,
                role_tag: "world_terrain".to_string(),
                aabb,
                position: aabb.center(),
                yaw_rad: 0.0,
                active_clip: None,
            });
        }
    }

    let mut deck_aabbs: Vec<WorldAabb> = Vec::with_capacity(env.elevated_decks.len());
    for deck in &env.elevated_decks {
        let aabb = WorldAabb {
            min: [deck.x_min, deck.y_min, deck.edge_z],
            max: [
                deck.x_max,
                deck.y_max,
                deck.edge_z + deck.crown_rise_z.max(0.5),
            ],
        };
        deck_aabbs.push(aabb);
        nodes.push(SceneGraphNode {
            id: deck.id.clone(),
            kind: SceneNodeKind::ElevatedDeck,
            role_tag: "elevated_deck".to_string(),
            aabb,
            position: aabb.center(),
            yaw_rad: 0.0,
            active_clip: None,
        });
    }

    if let Some(w) = &env.water {
        let aabb = WorldAabb {
            min: [w.x_min, w.y_min, w.surface_z - 1.0],
            max: [w.x_max, w.y_max, w.surface_z],
        };
        nodes.push(SceneGraphNode {
            id: "water".to_string(),
            kind: SceneNodeKind::Water,
            role_tag: "water_surface".to_string(),
            aabb,
            position: aabb.center(),
            yaw_rad: 0.0,
            active_clip: None,
        });
    }

    for (i, light) in env.lights.iter().enumerate() {
        nodes.push(SceneGraphNode {
            id: format!("light_{i}"),
            kind: SceneNodeKind::PointLight,
            role_tag: "point_light".to_string(),
            aabb: WorldAabb::from_center_size(light.position, [1.0, 1.0, 1.0]),
            position: light.position,
            yaw_rad: 0.0,
            active_clip: None,
        });
    }

    for (i, pc) in bundle.placed_cards.iter().enumerate() {
        let pivot_uv = card_map
            .get(pc.card_id.as_str())
            .map(|&ci| bundle.cards[ci].pivot_uv)
            .unwrap_or([0.5, 0.0]);
        let w = pc.size_voxels[0].max(0.5);
        let h = pc.size_voxels[1].max(0.5);
        let aabb = WorldAabb {
            min: [
                pc.position[0] - w * pivot_uv[0],
                pc.position[1] - 0.5,
                pc.position[2] - h * pivot_uv[1],
            ],
            max: [
                pc.position[0] + w * (1.0 - pivot_uv[0]),
                pc.position[1] + 0.5,
                pc.position[2] + h * (1.0 - pivot_uv[1]),
            ],
        };
        nodes.push(SceneGraphNode {
            id: format!("placed_card_{i}_{}", pc.card_id),
            kind: SceneNodeKind::PlacedCard,
            role_tag: "placed_card".to_string(),
            aabb,
            position: pc.position,
            yaw_rad: pc.yaw,
            active_clip: None,
        });
    }

    let mut actor_aabbs: Vec<WorldAabb> = Vec::with_capacity(bundle.actors.len());
    for actor in &bundle.actors {
        let aabb = estimate_actor_aabb_with_maps(bundle, actor, &brick_map, &card_map, &rig_map);
        actor_aabbs.push(aabb);

        nodes.push(SceneGraphNode {
            id: actor.id.clone(),
            kind: SceneNodeKind::Actor,
            role_tag: actor.role_tag.clone(),
            aabb,
            position: actor.initial_position,
            yaw_rad: actor.initial_yaw,
            active_clip: active_clip_name(&actor.behavior),
        });

        let pos = actor.initial_position;
        if pos[0] < env.world_min[0]
            || pos[0] > env.world_max[0]
            || pos[1] < env.world_min[1]
            || pos[1] > env.world_max[1]
            || pos[2] < env.world_min[2]
            || pos[2] > env.world_max[2]
        {
            issues.push(SpatialIssue {
                severity: SpatialIssueSeverity::Error,
                code: "out_of_bounds".to_string(),
                actor_id: Some(actor.id.clone()),
                message: format!(
                    "actor '{}' at [{:.2}, {:.2}, {:.2}] is outside world bounds [{:.1}..{:.1}, {:.1}..{:.1}, {:.1}..{:.1}]",
                    actor.id,
                    pos[0],
                    pos[1],
                    pos[2],
                    env.world_min[0],
                    env.world_max[0],
                    env.world_min[1],
                    env.world_max[1],
                    env.world_min[2],
                    env.world_max[2],
                ),
            });
        }

        if matches!(
            actor.surface_mode,
            SurfaceMode::Free3D | SurfaceMode::WaterBuoyant
        ) {
            continue;
        }

        let (support_id, support_kind, support_z) =
            sample_support_surface(env, pos[0], pos[1], actor.surface_mode);
        let foot_z = aabb.min[2];
        let delta_z = foot_z - support_z;

        if delta_z > SUPPORT_TOLERANCE_VOXELS {
            edges.push(SpatialEdge {
                from_id: actor.id.clone(),
                to_id: support_id.clone(),
                relation: SpatialRelationKind::FloatingAbove,
                distance: delta_z,
            });
            if is_stationary(actor) {
                issues.push(SpatialIssue {
                    severity: SpatialIssueSeverity::Warning,
                    code: "floating_above".to_string(),
                    actor_id: Some(actor.id.clone()),
                    message: format!(
                        "actor '{}' foot_z={:.2} floats {:.2} voxels above '{}' (z={:.2})",
                        actor.id, foot_z, delta_z, support_id, support_z
                    ),
                });
            }
        } else if delta_z < -SUPPORT_TOLERANCE_VOXELS {
            edges.push(SpatialEdge {
                from_id: actor.id.clone(),
                to_id: support_id.clone(),
                relation: SpatialRelationKind::BuriedIn,
                distance: -delta_z,
            });
            if is_stationary(actor) {
                issues.push(SpatialIssue {
                    severity: SpatialIssueSeverity::Warning,
                    code: "buried_in".to_string(),
                    actor_id: Some(actor.id.clone()),
                    message: format!(
                        "actor '{}' foot_z={:.2} is buried {:.2} voxels below '{}' (z={:.2})",
                        actor.id, foot_z, -delta_z, support_id, support_z
                    ),
                });
            }
        } else {
            let rel = match support_kind {
                SceneNodeKind::ElevatedDeck => SpatialRelationKind::OnDeck,
                _ => SpatialRelationKind::OnGround,
            };
            edges.push(SpatialEdge {
                from_id: actor.id.clone(),
                to_id: support_id,
                relation: rel,
                distance: delta_z.abs(),
            });
        }
    }

    for i in 0..bundle.actors.len() {
        let ci = Vec3::from_array(actor_aabbs[i].center());
        for j in (i + 1)..bundle.actors.len() {
            let cj = Vec3::from_array(actor_aabbs[j].center());
            let dist = ci.distance(cj);
            if dist <= NEAR_DISTANCE_VOXELS {
                edges.push(SpatialEdge {
                    from_id: bundle.actors[i].id.clone(),
                    to_id: bundle.actors[j].id.clone(),
                    relation: SpatialRelationKind::Near,
                    distance: dist,
                });
            }

            let both_stationary_or_free =
                is_stationary(&bundle.actors[i]) && is_stationary(&bundle.actors[j]);
            if both_stationary_or_free {
                let vol = actor_aabbs[i].overlap_volume(&actor_aabbs[j]);
                if vol > OVERLAP_EDGE_MIN_VOLUME {
                    edges.push(SpatialEdge {
                        from_id: bundle.actors[i].id.clone(),
                        to_id: bundle.actors[j].id.clone(),
                        relation: SpatialRelationKind::Overlaps,
                        distance: 0.0,
                    });
                    if vol > OVERLAP_ISSUE_MIN_VOLUME {
                        issues.push(SpatialIssue {
                            severity: SpatialIssueSeverity::Warning,
                            code: "actor_overlap".to_string(),
                            actor_id: Some(bundle.actors[i].id.clone()),
                            message: format!(
                                "actors '{}' and '{}' overlap with volume {:.1} vox^3",
                                bundle.actors[i].id, bundle.actors[j].id, vol
                            ),
                        });
                        issues.push(SpatialIssue {
                            severity: SpatialIssueSeverity::Warning,
                            code: "actor_overlap".to_string(),
                            actor_id: Some(bundle.actors[j].id.clone()),
                            message: format!(
                                "actors '{}' and '{}' overlap with volume {:.1} vox^3",
                                bundle.actors[j].id, bundle.actors[i].id, vol
                            ),
                        });
                    }
                }
            }
        }
    }

    let mut camera_framing = Vec::with_capacity(bundle.camera_presets.len());
    for preset in &bundle.camera_presets {
        let basis = camera_basis(preset.yaw_rad, preset.pitch_rad);
        let origin = Vec3::from_array(preset.target);
        let half_h = preset.ortho_height_voxels.max(1.0) * 0.5;
        let half_w = half_h * DEFAULT_CAMERA_ASPECT;

        let mut visible_actors = 0usize;
        let mut primary_rect: Option<(f32, f32, f32, f32, f32)> = None;
        let mut actor_rects: Vec<(f32, f32, f32, f32, f32)> = Vec::with_capacity(actor_aabbs.len());

        for (idx, aabb) in actor_aabbs.iter().enumerate() {
            let rect = project_aabb_rect(*aabb, origin, basis);
            let (u_min, u_max, v_min, v_max, _) = rect;
            if u_max >= -half_w && u_min <= half_w && v_max >= -half_h && v_min <= half_h {
                visible_actors += 1;
            }
            if idx == 0 {
                primary_rect = Some(rect);
            }
            actor_rects.push(rect);
        }

        let (primary_coverage_ratio, occluded) =
            if let Some((pu0, pu1, pv0, pv1, pdepth)) = primary_rect {
                let p_height = (pv1 - pv0).max(0.0);
                let coverage = (p_height / preset.ortho_height_voxels.max(1.0)).clamp(0.0, 2.0);
                let p_area = ((pu1 - pu0).max(0.0) * p_height).max(1e-3);

                let check_occluder = |r: (f32, f32, f32, f32, f32)| -> bool {
                    if r.4 >= pdepth - 1.0 {
                        return false;
                    }
                    let ou = (pu1.min(r.1) - pu0.max(r.0)).max(0.0);
                    let ov = (pv1.min(r.3) - pv0.max(r.2)).max(0.0);
                    (ou * ov) / p_area > 0.5
                };

                let occ_actor = actor_rects.iter().skip(1).any(|&r| check_occluder(r));
                let occ_deck = deck_aabbs
                    .iter()
                    .map(|&db| project_aabb_rect(db, origin, basis))
                    .any(check_occluder);

                (coverage, occ_actor || occ_deck)
            } else {
                (0.0, false)
            };

        camera_framing.push(CameraFramingReport {
            preset_id: preset.id.clone(),
            visible_actors,
            total_actors: bundle.actors.len(),
            primary_coverage_ratio,
            occluded,
        });
    }

    SpatialInspectReport {
        scene_graph: SemanticSceneGraph {
            bundle_id: bundle.meta.id.clone(),
            world_min: env.world_min,
            world_max: env.world_max,
            nodes,
            edges,
        },
        issues,
        camera_framing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{
        BoneVisual, BundleMetadata, ElevatedDeckSpan, LoopMode, MaterialPalette, MotionClip3D,
        RigBoneSpec, RigTemplate, VoxelBrickAsset, VoxelBrickFrame,
    };

    fn make_test_bundle() -> VoxletWorldBundle {
        let brick = VoxelBrickAsset {
            id: "box4".into(),
            dims: [4, 4, 8],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "idle".into(),
                voxels: vec![1; 4 * 4 * 8],
                sparse_surface: None,
            }],
        };
        let rig = RigTemplate {
            id: "box_rig".into(),
            walk_reference_speed: 5.0,
            bones: vec![RigBoneSpec {
                id: "body".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::Brick {
                    brick_id: "box4".into(),
                    default_frame: 0,
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 12,
                tracks: vec![],
            }],
            sockets: Vec::new(),
            extensions: None,
        };

        VoxletWorldBundle {
            meta: BundleMetadata {
                id: "spatial-test".into(),
                title: "Spatial Test".into(),
                author: "unit".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec {
                world_min: [-50.0, -50.0, 0.0],
                world_max: [50.0, 50.0, 50.0],
                base_ground_z: 10.0,
                elevated_decks: vec![ElevatedDeckSpan {
                    id: "bridge".into(),
                    x_min: -10.0,
                    x_max: 10.0,
                    y_min: -10.0,
                    y_max: 10.0,
                    edge_z: 12.0,
                    crown_rise_z: 4.0,
                    arch_axis: 0,
                }],
                ..EnvironmentSpec::default()
            },
            chunks: vec![],
            bricks: vec![brick],
            cards: vec![],
            placed_cards: vec![],
            rigs: vec![rig],
            splines: vec![],
            actors: vec![],
            director_cues: vec![],
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: vec![],
            surfels: vec![],
            surfel_bindings: vec![],
        }
    }

    fn make_actor(id: &str, pos: [f32; 3], mode: SurfaceMode) -> SceneActorSpec {
        SceneActorSpec {
            id: id.into(),
            role_tag: "test".into(),
            rig_id: "box_rig".into(),
            initial_position: pos,
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: mode,
            outline_group: 1,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }
    }

    #[test]
    fn detects_floating_buried_and_overlapping_actors() {
        let mut bundle = make_test_bundle();
        bundle.actors = vec![
            make_actor("floater", [-25.0, 0.0, 15.0], SurfaceMode::Ground),
            make_actor("buried", [25.0, 0.0, 5.0], SurfaceMode::Ground),
            make_actor("ov_a", [20.0, 20.0, 10.0], SurfaceMode::Ground),
            make_actor("ov_b", [21.0, 20.0, 10.0], SurfaceMode::Ground),
            make_actor("oob", [90.0, 0.0, 10.0], SurfaceMode::Free3D),
        ];

        let report = inspect_world_bundle(&bundle);
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.code == "floating_above" && i.actor_id.as_deref() == Some("floater")),
            "expected floating_above issue"
        );
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.code == "buried_in" && i.actor_id.as_deref() == Some("buried")),
            "expected buried_in issue"
        );
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.code == "actor_overlap" && i.actor_id.as_deref() == Some("ov_a")),
            "expected actor_overlap issue for ov_a"
        );
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.code == "actor_overlap" && i.actor_id.as_deref() == Some("ov_b")),
            "expected symmetric actor_overlap issue for ov_b"
        );
        assert!(
            report.issues.iter().any(|i| i.code == "out_of_bounds"
                && i.severity == SpatialIssueSeverity::Error
                && i.actor_id.as_deref() == Some("oob")),
            "expected out_of_bounds error"
        );
        assert!(report
            .scene_graph
            .edges
            .iter()
            .any(|e| e.relation == SpatialRelationKind::Overlaps));
    }

    #[test]
    fn resolves_relative_to_and_auto_frame_camera_rules() {
        let mut bundle = make_test_bundle();
        bundle.actors = vec![
            make_actor("anchor", [0.0, 0.0, 20.0], SurfaceMode::Ground),
            make_actor("follower", [0.0, 0.0, 0.0], SurfaceMode::Ground),
        ];

        let placements = vec![
            ActorPlacementSpec {
                actor_id: "anchor".into(),
                rules: vec![SpatialPlacementRule::PlaceOnGround],
            },
            ActorPlacementSpec {
                actor_id: "follower".into(),
                rules: vec![
                    SpatialPlacementRule::RelativeTo {
                        anchor_actor_id: "anchor".into(),
                        offset: [10.0, 0.0, 0.0],
                        face_anchor: true,
                    },
                    SpatialPlacementRule::AvoidOverlap { min_clearance: 2.0 },
                ],
            },
        ];
        let auto_cams = vec![AutoFrameCameraRule {
            preset_id: "hero_fit".into(),
            name: "Hero Fit".into(),
            target_actor_ids: vec!["anchor".into(), "follower".into()],
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            fill_ratio: 0.5,
        }];

        resolve_recipe_spatial_rules(&mut bundle, &placements, &auto_cams);

        assert!((bundle.actors[0].initial_position[2] - 10.0).abs() < 1e-4);
        assert!((bundle.actors[1].initial_position[0] - 10.0).abs() < 1e-4);
        assert!((bundle.actors[1].initial_position[2] - 10.0).abs() < 1e-4);
        assert!((bundle.actors[1].initial_yaw - std::f32::consts::PI).abs() < 1e-4);

        let cam = bundle
            .camera_presets
            .iter()
            .find(|p| p.id == "hero_fit")
            .expect("hero_fit camera created");
        assert!((cam.target[0] - 5.0).abs() < 1e-4);
        assert!((cam.target[2] - 14.0).abs() < 1e-4);
        assert!((cam.ortho_height_voxels - 16.0).abs() < 1e-4);

        // Wide horizontal subject must expand ortho_height_voxels via span_u / (fill * aspect).
        let mut wide_bundle = make_test_bundle();
        wide_bundle.actors = vec![
            make_actor("left", [-20.0, 0.0, 10.0], SurfaceMode::Ground),
            make_actor("right", [20.0, 0.0, 10.0], SurfaceMode::Ground),
        ];
        let wide_cams = vec![AutoFrameCameraRule {
            preset_id: "wide_fit".into(),
            name: "Wide Fit".into(),
            target_actor_ids: vec!["left".into(), "right".into()],
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            fill_ratio: 0.5,
        }];
        resolve_recipe_spatial_rules(&mut wide_bundle, &[], &wide_cams);
        let wide_cam = wide_bundle
            .camera_presets
            .iter()
            .find(|p| p.id == "wide_fit")
            .expect("wide_fit camera created");
        // span_u = 44.0 (from -22 to +22), span_v = 8.0 -> need_u = 44 / (0.5 * 16/9) = 49.5
        let expected_h = 44.0 / (0.5 * DEFAULT_CAMERA_ASPECT);
        assert!(
            (wide_cam.ortho_height_voxels - expected_h).abs() < 1e-3,
            "expected wide ortho_h={expected_h}, got {}",
            wide_cam.ortho_height_voxels
        );
    }

    #[test]
    fn scene_graph_edges_and_framing_report_populated() {
        let mut bundle = make_test_bundle();
        bundle.actors = vec![
            make_actor(
                "deck_actor",
                [0.0, 0.0, 16.0],
                SurfaceMode::ElevatedOrGround,
            ),
            make_actor("ground_actor", [-20.0, 0.0, 10.0], SurfaceMode::Ground),
        ];
        bundle.camera_presets = vec![CameraPreset {
            id: "main".into(),
            name: "Main".into(),
            target: [0.0, 0.0, 18.0],
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            ortho_height_voxels: 40.0,
        }];

        let report = inspect_world_bundle(&bundle);
        assert!(report
            .scene_graph
            .nodes
            .iter()
            .any(|n| n.kind == SceneNodeKind::ElevatedDeck && n.id == "bridge"));
        assert!(report
            .scene_graph
            .edges
            .iter()
            .any(|e| e.from_id == "deck_actor" && e.relation == SpatialRelationKind::OnDeck));
        assert!(report
            .scene_graph
            .edges
            .iter()
            .any(|e| e.from_id == "ground_actor" && e.relation == SpatialRelationKind::OnGround));
        assert_eq!(report.camera_framing.len(), 1);
        assert_eq!(report.camera_framing[0].visible_actors, 2);
        assert!((report.camera_framing[0].primary_coverage_ratio - 0.2).abs() < 1e-3);
        assert!(!report.camera_framing[0].occluded);
    }
}
