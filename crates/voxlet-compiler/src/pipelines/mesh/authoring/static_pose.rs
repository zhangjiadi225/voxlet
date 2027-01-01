//! Default-pose geometry checks for the explicit rigid copy. Ordinary playback
//! retains the original source skin, animation and fallback behavior.
use super::super::{glb::gltf_to_voxlet_vec, BakedTriangle, SkinnedBakedTriangle};
use glam::{Mat3, Mat4, Vec3};
use serde_json::Value;

// Playback tolerates missing joints and fallback identity transforms. Do not
// freeze such substitutes as authored rest geometry.
pub fn prepare_skin(
    doc: &Value,
    skin: &Value,
    ibm_count: usize,
    visited: &[bool],
    local: &[SkinnedBakedTriangle],
    world: &mut [BakedTriangle],
    joint_mats: &[Mat4],
) -> Result<(), &'static str> {
    let joints = skin["joints"].as_array().ok_or("missing skin joints")?;
    if joints
        .iter()
        .any(|id| id.as_u64().and_then(|i| visited.get(i as usize)) != Some(&true))
    {
        return Err("missing default-pose joint");
    }
    if let Some(ibm) = skin.get("inverseBindMatrices") {
        let acc = &doc["accessors"][ibm.as_u64().unwrap_or(u64::MAX) as usize];
        if !super::static_parts::embedded_view(doc, acc) {
            return Err("inverse bind matrices must use the GLB binary buffer");
        }
        if ibm_count < joints.len()
            || acc["type"] != "MAT4"
            || acc["componentType"] != 5126
            || acc.get("sparse").is_some()
        {
            return Err("incomplete or unsupported inverse bind matrices");
        }
    }
    correct_normals(doc, local, world, joint_mats)
}

// Test relative to the linear scale: millimetre units give det = 1e-9
// even for a perfectly conditioned uniform scale and rotation.
fn reflected(linear: Mat3) -> Option<bool> {
    let scale = linear
        .x_axis
        .length()
        .max(linear.y_axis.length())
        .max(linear.z_axis.length());
    let det = linear.determinant();
    if !det.is_finite() || det.abs() <= 1e-8 * scale.powi(3) {
        return None;
    }
    Some(det < 0.)
}

pub fn normal_matrix(m: Mat4) -> Option<(Mat3, bool)> {
    let linear = Mat3::from_mat4(m);
    let flipped = reflected(linear)?;
    let normal = linear.inverse().transpose();
    normal.is_finite().then_some((normal, flipped))
}

// Only the authoring base mesh needs these normals. Playback and the original
// editable classifier use their original skin and source triangles.
fn correct_normals(
    doc: &Value,
    local: &[SkinnedBakedTriangle],
    world: &mut [BakedTriangle],
    joint_mats: &[Mat4],
) -> Result<(), &'static str> {
    let normals: Vec<_> = joint_mats.iter().copied().map(normal_matrix).collect();
    for (src, dst) in local.iter().zip(world) {
        let id = src.tri.provenance.ok_or("missing source triangle")?;
        let authored = doc["meshes"][id.mesh_idx]["primitives"][id.primitive_idx]["attributes"]
            .get("NORMAL")
            .is_some();
        let mut mirrored = None;
        for k in 0..3 {
            let mut n = Vec3::ZERO;
            let weights = src.weights[k];
            let sum = weights.iter().sum::<f32>();
            if !sum.is_finite() || sum <= 1e-5 {
                return Err("invalid skin weight sum");
            }
            let inv_sum = sum.recip();
            let mut blended = Mat3::ZERO;
            let mut active = 0;
            for (j, w) in src.joints[k].into_iter().zip(weights) {
                if !w.is_finite() || w < 0. || (w > 0. && j as usize >= normals.len()) {
                    return Err("invalid joint indices or weights");
                }
                if w <= 1e-5 {
                    continue;
                }
                let (matrix, flipped) = normals[j as usize].ok_or("singular skin transform")?;
                if mirrored
                    .replace(flipped)
                    .is_some_and(|prev| prev != flipped)
                {
                    return Err("mixed skin reflection directions");
                }
                // Match bake_with_sources: each joint acts on the normal by its
                // inverse transpose before blending. Axis conversion is last.
                n += (matrix * src.tri.norm[k]) * (w * inv_sum);
                blended += Mat3::from_mat4(joint_mats[j as usize]) * (w * inv_sum);
                active += 1;
            }
            // Two individually invertible joint transforms can cancel each other.
            if active == 0 || (active > 1 && reflected(blended) != mirrored) {
                return Err("singular or orientation-reversing skin blend");
            }
            if authored {
                dst.norm[k] = gltf_to_voxlet_vec(n)
                    .try_normalize()
                    .ok_or("invalid skinned normal")?;
            }
        }
        if mirrored == Some(true) {
            dst.pos.swap(1, 2);
            dst.norm.swap(1, 2);
            dst.uv.swap(1, 2);
            dst.color.swap(1, 2);
            if let Some(src) = &mut dst.provenance {
                src.vertex_indices.swap(1, 2);
            }
        }
        if !authored {
            let [a, b, c] = dst.pos;
            let face = (b - a)
                .cross(c - a)
                .try_normalize()
                .ok_or("degenerate skinned face without normals")?;
            dst.norm = [face; 3];
        }
    }
    Ok(())
}
