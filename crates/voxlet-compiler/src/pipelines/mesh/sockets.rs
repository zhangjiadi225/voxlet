//! Opt-in humanoid socket binding. Infer attachment points in world space and
//! convert them back into the local coordinates of the selected bones.

mod presets;

use std::collections::{HashMap, HashSet};

use glam::{Quat, Vec3};
use voxlet_format::{
    encode_octahedral_normal, BoneVisual, RigSocketSpec, RigTemplate, SocketPartOption,
    SparseSurfaceVolume, VoxelBrickAsset, VoxelBrickFrame, SURFACE_BLOCK_WORDS, SURFACE_EMPTY_CELL,
};

use super::retarget::{classify_humanoid_bone, is_right_hand_bone, is_torso_bone, CanonicalBone};

#[derive(Clone, Copy)]
struct SurfaceVoxel {
    rgb: [u8; 3],
    metallic: f32,
    roughness: f32,
    emissive: f32,
}

/// Lightweight hollow-shell `SparseSurfaceVolume` builder for procedural PBR micro-voxel props.
struct SparseBrickBuilder {
    dims: [u16; 3],
    voxels: HashMap<(u16, u16, u16), SurfaceVoxel>,
}

impl SparseBrickBuilder {
    fn new(dims: [u16; 3]) -> Self {
        Self {
            dims: [
                dims[0].clamp(4, 96),
                dims[1].clamp(4, 96),
                dims[2].clamp(4, 96),
            ],
            voxels: HashMap::new(),
        }
    }

    #[inline]
    fn set(&mut self, x: i32, y: i32, z: i32, vox: SurfaceVoxel) {
        if x >= 0
            && y >= 0
            && z >= 0
            && x < self.dims[0] as i32
            && y < self.dims[1] as i32
            && z < self.dims[2] as i32
        {
            self.voxels.insert((x as u16, y as u16, z as u16), vox);
        }
    }

    fn fill_box(&mut self, min: [i32; 3], max_incl: [i32; 3], vox: SurfaceVoxel) {
        let x0 = min[0].max(0);
        let y0 = min[1].max(0);
        let z0 = min[2].max(0);
        let x1 = max_incl[0].min(self.dims[0] as i32 - 1);
        let y1 = max_incl[1].min(self.dims[1] as i32 - 1);
        let z1 = max_incl[2].min(self.dims[2] as i32 - 1);
        for z in z0..=z1 {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.voxels.insert((x as u16, y as u16, z as u16), vox);
                }
            }
        }
    }

    fn fill_sphere(&mut self, center: Vec3, radius: f32, vox: SurfaceVoxel) {
        let r2 = radius * radius;
        let x0 = ((center.x - radius).floor() as i32).max(0);
        let y0 = ((center.y - radius).floor() as i32).max(0);
        let z0 = ((center.z - radius).floor() as i32).max(0);
        let x1 = ((center.x + radius).ceil() as i32).min(self.dims[0] as i32 - 1);
        let y1 = ((center.y + radius).ceil() as i32).min(self.dims[1] as i32 - 1);
        let z1 = ((center.z + radius).ceil() as i32).min(self.dims[2] as i32 - 1);
        for z in z0..=z1 {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5);
                    if p.distance_squared(center) <= r2 {
                        self.voxels.insert((x as u16, y as u16, z as u16), vox);
                    }
                }
            }
        }
    }

    fn fill_cylinder_z(
        &mut self,
        cx: f32,
        cy: f32,
        z0: i32,
        z1_incl: i32,
        radius: f32,
        vox: SurfaceVoxel,
    ) {
        let r2 = radius * radius;
        let x0 = ((cx - radius).floor() as i32).max(0);
        let x1 = ((cx + radius).ceil() as i32).min(self.dims[0] as i32 - 1);
        let y0 = ((cy - radius).floor() as i32).max(0);
        let y1 = ((cy + radius).ceil() as i32).min(self.dims[1] as i32 - 1);
        let zs = z0.max(0);
        let ze = z1_incl.min(self.dims[2] as i32 - 1);
        for z in zs..=ze {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let dx = (x as f32 + 0.5) - cx;
                    let dy = (y as f32 + 0.5) - cy;
                    if dx * dx + dy * dy <= r2 {
                        self.voxels.insert((x as u16, y as u16, z as u16), vox);
                    }
                }
            }
        }
    }

    fn into_sparse_brick(self, id: &str, pivot: [f32; 3]) -> VoxelBrickAsset {
        let [dx, dy, dz] = self.dims;
        let gx = dx.div_ceil(8);
        let gy = dy.div_ceil(8);
        let gz = dz.div_ceil(8);
        let total_blocks = (gx as usize) * (gy as usize) * (gz as usize);
        let mut macro_cells = vec![SURFACE_EMPTY_CELL; total_blocks];
        let mut blocks: Vec<Vec<u32>> = Vec::new();

        let has = |x: i32, y: i32, z: i32| -> bool {
            x >= 0
                && y >= 0
                && z >= 0
                && x < dx as i32
                && y < dy as i32
                && z < dz as i32
                && self.voxels.contains_key(&(x as u16, y as u16, z as u16))
        };

        for (&(vx, vy, vz), &vox) in &self.voxels {
            let ix = vx as i32;
            let iy = vy as i32;
            let iz = vz as i32;
            // Keep only exposed surface shell voxels for minimal memory and fast 3D-DDA traversal.
            let is_interior = has(ix - 1, iy, iz)
                && has(ix + 1, iy, iz)
                && has(ix, iy - 1, iz)
                && has(ix, iy + 1, iz)
                && has(ix, iy, iz - 1)
                && has(ix, iy, iz + 1);
            if is_interior {
                continue;
            }

            // Smooth outward normal from empty 3x3x3 neighborhood gradient.
            let mut n = Vec3::ZERO;
            for oz in -1i32..=1 {
                for oy in -1i32..=1 {
                    for ox in -1i32..=1 {
                        if ox == 0 && oy == 0 && oz == 0 {
                            continue;
                        }
                        if !has(ix + ox, iy + oy, iz + oz) {
                            let w = 1.0 / ((ox * ox + oy * oy + oz * oz) as f32);
                            n += Vec3::new(ox as f32, oy as f32, oz as f32) * w;
                        }
                    }
                }
            }
            let unit_n = n.normalize_or(Vec3::Z);

            let mx = (vx / 8) as usize;
            let my = (vy / 8) as usize;
            let mz = (vz / 8) as usize;
            let m_idx = (mz * (gy as usize) + my) * (gx as usize) + mx;
            let blk_id = if macro_cells[m_idx] == SURFACE_EMPTY_CELL {
                let id = blocks.len() as u32;
                macro_cells[m_idx] = id;
                blocks.push(vec![0u32; SURFACE_BLOCK_WORDS]);
                id
            } else {
                macro_cells[m_idx]
            };

            let lx = (vx % 8) as usize;
            let ly = (vy % 8) as usize;
            let lz = (vz % 8) as usize;
            let w_off = ((lz * 8 + ly) * 8 + lx) * 2;

            let meta_a = (255.0 - vox.metallic.clamp(0.0, 1.0) * 254.0)
                .round()
                .clamp(1.0, 255.0) as u8;
            let rgba_u32 = u32::from_le_bytes([vox.rgb[0], vox.rgb[1], vox.rgb[2], meta_a]);
            let oct = encode_octahedral_normal([unit_n.x, unit_n.y, unit_n.z]);
            let rough_u8 = (vox.roughness.clamp(0.04, 1.0) * 255.0).round() as u8;
            let emissive_u8 = (vox.emissive.clamp(0.0, 1.0) * 255.0).round() as u8;
            let norm_u32 = u32::from_le_bytes([oct[0], oct[1], rough_u8, emissive_u8]);

            blocks[blk_id as usize][w_off] = rgba_u32;
            blocks[blk_id as usize][w_off + 1] = norm_u32;
        }

        VoxelBrickAsset {
            id: id.to_string(),
            dims: self.dims,
            pivot,
            frames: vec![VoxelBrickFrame {
                name: "surface_0".into(),
                voxels: Vec::new(),
                sparse_surface: Some(SparseSurfaceVolume {
                    grid_dims: [gx, gy, gz],
                    macro_cells,
                    blocks,
                }),
            }],
        }
    }
}

fn brick_world_aabb(
    brick: &VoxelBrickAsset,
    world_pos: Vec3,
    world_rot: Quat,
    world_scale: Vec3,
) -> (Vec3, Vec3) {
    let dims = Vec3::new(
        brick.dims[0] as f32,
        brick.dims[1] as f32,
        brick.dims[2] as f32,
    );
    let pivot = Vec3::from_array(brick.pivot);
    let lmin = -dims * pivot;
    let lmax = dims * (Vec3::ONE - pivot);
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for &x in &[lmin.x, lmax.x] {
        for &y in &[lmin.y, lmax.y] {
            for &z in &[lmin.z, lmax.z] {
                let p = world_pos + world_rot * (Vec3::new(x, y, z) * world_scale);
                bmin = bmin.min(p);
                bmax = bmax.max(p);
            }
        }
    }
    (bmin, bmax)
}

fn safe_quat(raw: [f32; 4]) -> Quat {
    let q = Quat::from_array(raw);
    if q.length_squared() > 1e-6 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// Attach the optional preset to supported bones, leaving each socket empty by default.
/// Returns the number of newly attached sockets.
pub fn attach_modular_sockets_to_rig(
    rig: &mut RigTemplate,
    bricks: &mut Vec<VoxelBrickAsset>,
    overall_dims: [u16; 3],
) -> usize {
    if rig.bones.is_empty() {
        return 0;
    }

    // 1. Compute rest-pose world transforms for every bone.
    let mut world_pos: Vec<Vec3> = Vec::with_capacity(rig.bones.len());
    let mut world_rot: Vec<Quat> = Vec::with_capacity(rig.bones.len());
    let mut world_scale: Vec<Vec3> = Vec::with_capacity(rig.bones.len());

    for (bi, bone) in rig.bones.iter().enumerate() {
        let lt = Vec3::from_array(bone.rest_offset);
        let lr = safe_quat(bone.rest_rotation_quat);
        let ls = Vec3::from_array(bone.rest_scale);
        let (wp, wr, ws) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => {
                let p = pi as usize;
                (
                    world_pos[p] + world_rot[p] * (lt * world_scale[p]),
                    (world_rot[p] * lr).normalize(),
                    world_scale[p] * ls,
                )
            }
            _ => (lt, lr, ls),
        };
        world_pos.push(wp);
        world_rot.push(wr);
        world_scale.push(ws);
    }

    // 2. Classify target attachment bones: Head, RightHand/RightLowerArm, Chest/Torso/Spine.
    let mut head_idx: Option<usize> = None;
    let mut hand_r_idx: Option<usize> = None;
    let mut lower_arm_r_idx: Option<usize> = None;
    let mut upper_arm_r_idx: Option<usize> = None;
    let mut chest_idx: Option<usize> = None;
    let mut torso_idx: Option<usize> = None;
    let mut spine_idx: Option<usize> = None;
    let mut hips_idx: Option<usize> = None;

    for (bi, bone) in rig.bones.iter().enumerate() {
        if is_right_hand_bone(&bone.id) && hand_r_idx.is_none() {
            hand_r_idx = Some(bi);
        }
        if is_torso_bone(&bone.id) && torso_idx.is_none() {
            torso_idx = Some(bi);
        }
        if let Some(canon) = classify_humanoid_bone(&bone.id) {
            match canon {
                CanonicalBone::Head if head_idx.is_none() => head_idx = Some(bi),
                CanonicalBone::RightLowerArm if lower_arm_r_idx.is_none() => {
                    lower_arm_r_idx = Some(bi)
                }
                CanonicalBone::RightUpperArm if upper_arm_r_idx.is_none() => {
                    upper_arm_r_idx = Some(bi)
                }
                CanonicalBone::Chest if chest_idx.is_none() => chest_idx = Some(bi),
                CanonicalBone::Spine if spine_idx.is_none() => spine_idx = Some(bi),
                CanonicalBone::Hips if hips_idx.is_none() => hips_idx = Some(bi),
                _ => {}
            }
        }
    }

    let resolved_hand_r = hand_r_idx.or(lower_arm_r_idx).or(upper_arm_r_idx);
    let resolved_back = chest_idx.or(torso_idx).or(spine_idx).or(hips_idx);
    if head_idx.is_none() && resolved_hand_r.is_none() && resolved_back.is_none() {
        return 0;
    }

    // 3. Compute per-bone and whole-character world AABBs from existing bricks.
    let brick_lookup: HashMap<String, usize> = bricks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.clone(), i))
        .collect();
    let mut bone_aabbs: Vec<Option<(Vec3, Vec3)>> = vec![None; rig.bones.len()];
    let mut char_min = Vec3::splat(f32::INFINITY);
    let mut char_max = Vec3::splat(f32::NEG_INFINITY);

    for (bi, bone) in rig.bones.iter().enumerate() {
        if let BoneVisual::Brick { brick_id, .. } = &bone.visual {
            if let Some(&bidx) = brick_lookup.get(brick_id) {
                let (bmin, bmax) =
                    brick_world_aabb(&bricks[bidx], world_pos[bi], world_rot[bi], world_scale[bi]);
                bone_aabbs[bi] = Some((bmin, bmax));
                char_min = char_min.min(bmin);
                char_max = char_max.max(bmax);
            }
        }
    }
    if !char_min.x.is_finite() {
        let hx = overall_dims[0].max(8) as f32 * 0.5;
        let hy = overall_dims[1].max(8) as f32 * 0.5;
        let hz = overall_dims[2].max(16) as f32;
        char_min = Vec3::new(-hx, -hy, 0.0);
        char_max = Vec3::new(hx, hy, hz);
    }

    let rig_h = (char_max.z - char_min.z)
        .max(overall_dims[2] as f32)
        .max(16.0);
    let gap = (rig_h * 0.015).clamp(0.5, 2.0);
    let char_center_x = 0.5 * (char_min.x + char_max.x);

    let to_bone_local =
        |bi: usize, world_anchor: Vec3, desired_world_rot: Quat| -> ([f32; 3], [f32; 4]) {
            let r_inv = world_rot[bi].inverse();
            let s = world_scale[bi];
            let rel = r_inv * (world_anchor - world_pos[bi]);
            let local_offset = [
                if s.x.abs() > 1e-4 { rel.x / s.x } else { rel.x },
                if s.y.abs() > 1e-4 { rel.y / s.y } else { rel.y },
                if s.z.abs() > 1e-4 { rel.z / s.z } else { rel.z },
            ];
            let local_rot = (r_inv * desired_world_rot).normalize().to_array();
            (local_offset, local_rot)
        };

    let mut existing_brick_ids: HashSet<String> = bricks.iter().map(|b| b.id.clone()).collect();
    let mut existing_socket_ids: HashSet<String> =
        rig.sockets.iter().map(|s| s.id.clone()).collect();
    let mut bind = |part: presets::Part| {
        let brick_id = part.brick.id.clone();
        if existing_brick_ids.insert(brick_id.clone()) {
            bricks.push(part.brick);
        }
        SocketPartOption {
            id: part.id.into(),
            label: part.label.into(),
            visual: BoneVisual::Brick {
                brick_id,
                default_frame: 0,
            },
        }
    };

    let mut attached = 0usize;

    if let Some(hi) = head_idx {
        if existing_socket_ids.insert("head_top".to_string()) {
            let world_anchor = if let Some((hmin, hmax)) = bone_aabbs[hi] {
                Vec3::new(
                    0.5 * (hmin.x + hmax.x),
                    0.5 * (hmin.y + hmax.y),
                    hmax.z + gap,
                )
            } else {
                Vec3::new(world_pos[hi].x, world_pos[hi].y, char_max.z + gap)
            };
            let (local_offset, local_rotation_quat) =
                to_bone_local(hi, world_anchor, Quat::IDENTITY);

            rig.sockets.push(RigSocketSpec {
                id: "head_top".into(),
                label: "Head Top".into(),
                bone_id: rig.bones[hi].id.clone(),
                category: "head".into(),
                local_offset,
                local_rotation_quat,
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: presets::head(rig_h).into_iter().map(&mut bind).collect(),
            });
            attached += 1;
        }
    }

    if let Some(ri) = resolved_hand_r {
        if existing_socket_ids.insert("hand_r".to_string()) {
            let parts = presets::hand(rig_h);
            let max_prop_half_x =
                parts.iter().map(|p| p.brick.dims[0]).max().unwrap_or(0) as f32 * 0.5;

            let side_sign = if (world_pos[ri].x - char_center_x) <= 0.0 {
                -1.0
            } else {
                1.0
            };
            let ref_aabb = bone_aabbs[ri].or_else(|| {
                rig.bones[ri]
                    .parent_index
                    .and_then(|pi| bone_aabbs.get(pi as usize).copied().flatten())
            });
            let world_anchor = if let Some((rmin, rmax)) = ref_aabb {
                let ax = if side_sign < 0.0 {
                    rmin.x - max_prop_half_x - gap
                } else {
                    rmax.x + max_prop_half_x + gap
                };
                Vec3::new(
                    ax,
                    0.5 * (rmin.y + rmax.y) - gap * 0.5,
                    rmin.z + (rmax.z - rmin.z) * 0.35,
                )
            } else {
                Vec3::new(
                    world_pos[ri].x + side_sign * (max_prop_half_x + gap),
                    world_pos[ri].y - gap,
                    world_pos[ri].z,
                )
            };
            let (local_offset, local_rotation_quat) =
                to_bone_local(ri, world_anchor, Quat::from_rotation_x(-0.18));

            rig.sockets.push(RigSocketSpec {
                id: "hand_r".into(),
                label: "Right Hand".into(),
                bone_id: rig.bones[ri].id.clone(),
                category: "hand".into(),
                local_offset,
                local_rotation_quat,
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: parts.into_iter().map(&mut bind).collect(),
            });
            attached += 1;
        }
    }

    if let Some(bi) = resolved_back {
        if existing_socket_ids.insert("back".to_string()) {
            let world_anchor = if let Some((cmin, cmax)) = bone_aabbs[bi] {
                Vec3::new(
                    0.5 * (cmin.x + cmax.x),
                    cmax.y + gap,
                    cmin.z + (cmax.z - cmin.z) * 0.55,
                )
            } else {
                Vec3::new(world_pos[bi].x, char_max.y + gap, world_pos[bi].z)
            };
            let (local_offset, local_rotation_quat) =
                to_bone_local(bi, world_anchor, Quat::IDENTITY);

            rig.sockets.push(RigSocketSpec {
                id: "back".into(),
                label: "Back Pack".into(),
                bone_id: rig.bones[bi].id.clone(),
                category: "back".into(),
                local_offset,
                local_rotation_quat,
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: presets::back(rig_h).into_iter().map(&mut bind).collect(),
            });
            attached += 1;
        }
    }

    attached
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipelines::mesh::showroom::build_showroom_from_parts;
    use crate::pipelines::mesh::types::BakeMeshReport;
    use crate::validator::{validate_asset_pack, validate_world_bundle, validate_world_spatial};
    use voxlet_format::{RigBoneSpec, VoxletLimits};

    fn make_box_sparse_brick(id: &str, dims: [u16; 3], pivot: [f32; 3]) -> VoxelBrickAsset {
        let mut b = SparseBrickBuilder::new(dims);
        b.fill_box(
            [0, 0, 0],
            [dims[0] as i32 - 1, dims[1] as i32 - 1, dims[2] as i32 - 1],
            SurfaceVoxel {
                rgb: [140, 160, 200],
                metallic: 0.1,
                roughness: 0.6,
                emissive: 0.0,
            },
        );
        b.into_sparse_brick(id, pivot)
    }

    #[test]
    fn attaches_three_non_overlapping_sockets_and_passes_strict_spatial_validation() {
        let mut bricks = vec![
            make_box_sparse_brick("hero_chest", [20, 14, 24], [0.5, 0.5, 0.0]),
            make_box_sparse_brick("hero_head", [14, 14, 16], [0.5, 0.5, 0.0]),
            make_box_sparse_brick("hero_rarm", [8, 8, 20], [0.5, 0.5, 1.0]),
        ];
        let mut rig = RigTemplate {
            id: "hero_rig".into(),
            walk_reference_speed: 1.0,
            bones: vec![
                RigBoneSpec {
                    id: "mixamorig:Spine2".into(),
                    parent_index: None,
                    rest_offset: [0.0, 0.0, 28.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "hero_chest".into(),
                        default_frame: 0,
                    },
                },
                RigBoneSpec {
                    id: "mixamorig:Head".into(),
                    parent_index: Some(0),
                    rest_offset: [0.0, 0.0, 24.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "hero_head".into(),
                        default_frame: 0,
                    },
                },
                RigBoneSpec {
                    id: "mixamorig:RightForeArm".into(),
                    parent_index: Some(0),
                    rest_offset: [-14.0, 0.0, 18.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "hero_rarm".into(),
                        default_frame: 0,
                    },
                },
            ],
            clips: Vec::new(),
            sockets: Vec::new(),
            extensions: None,
        };

        let attached = attach_modular_sockets_to_rig(&mut rig, &mut bricks, [36, 20, 68]);
        assert_eq!(attached, 3);
        assert_eq!(rig.sockets.len(), 3);
        assert_eq!(bricks.len(), 3 + 6);

        let socket_ids: Vec<&str> = rig.sockets.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(socket_ids, vec!["head_top", "hand_r", "back"]);
        for s in &rig.sockets {
            assert!(
                s.default_part_id.is_none(),
                "socket '{}' default_part_id must be None",
                s.id
            );
        }

        // Verify all 6 generated socket bricks carry valid non-empty SparseSurfaceVolume shells.
        for expected_id in [
            "socket_crown",
            "socket_halo",
            "socket_antenna",
            "socket_blade",
            "socket_staff",
            "socket_jetpack",
        ] {
            let brick = bricks
                .iter()
                .find(|b| b.id == expected_id)
                .unwrap_or_else(|| panic!("missing socket brick '{expected_id}'"));
            let sparse = brick.frames[0]
                .sparse_surface
                .as_ref()
                .expect("socket brick must use SparseSurfaceVolume");
            assert!(
                sparse.active_voxel_count() > 0,
                "socket brick '{expected_id}' must have active surface voxels"
            );
        }

        // Verify head_top sits strictly above head brick (local_offset.z > head height 16.0)
        // and back sits strictly behind chest brick (local_offset.y > chest half-depth 7.0).
        let head_sock = rig.sockets.iter().find(|s| s.id == "head_top").unwrap();
        assert!(head_sock.local_offset[2] > 16.0);
        let back_sock = rig.sockets.iter().find(|s| s.id == "back").unwrap();
        assert!(back_sock.local_offset[1] > 7.0);

        let report = BakeMeshReport {
            brick_dims: [36, 20, 68],
            macro_grid_dims: [5, 3, 9],
            occupied_blocks: 10,
            total_blocks: 135,
            active_voxels: 500,
            occupancy_ratio: 0.08,
            surfel_count: 0,
            surfel_skinned_joints: 0,
            surfel_vram_bytes: 0,
            surfel_lod_tiers: 0,
            surfel_coverage_ratio: 0.0,
            anim_report: None,
        };
        let (pack, bundle) = build_showroom_from_parts(bricks, rig, &report, "hero");
        let limits = VoxletLimits::default();
        let pack_val = validate_asset_pack(&pack, &limits);
        assert!(pack_val.is_valid(), "pack errors: {:?}", pack_val.errors);
        let bundle_val = validate_world_bundle(&bundle, &limits);
        assert!(
            bundle_val.is_valid(),
            "bundle errors: {:?}",
            bundle_val.errors
        );
        let spatial_val = validate_world_spatial(&bundle, true);
        assert!(
            spatial_val.is_valid(),
            "strict spatial errors: {:?}",
            spatial_val.errors
        );
    }

    #[test]
    fn non_humanoid_rig_attaches_zero_sockets() {
        let mut bricks = vec![make_box_sparse_brick(
            "wheel",
            [12, 12, 12],
            [0.5, 0.5, 0.0],
        )];
        let mut rig = RigTemplate {
            id: "car_rig".into(),
            walk_reference_speed: 1.0,
            bones: vec![RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Brick {
                    brick_id: "wheel".into(),
                    default_frame: 0,
                },
            }],
            clips: Vec::new(),
            sockets: Vec::new(),
            extensions: None,
        };
        assert_eq!(
            attach_modular_sockets_to_rig(&mut rig, &mut bricks, [12, 12, 12]),
            0
        );
        assert!(rig.sockets.is_empty());
        assert_eq!(bricks.len(), 1);
    }
}
