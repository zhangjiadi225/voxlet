//! Continuous patch-local deformation for named point surface identities.
use crate::guard::Mutation;
use crate::identity::{Group, SurfaceDeform, Table};
use crate::playback::Particle;
use crate::shape_math::{charge_edit_bytes, map_disc};
use glam::{DMat3, DVec3};
use std::collections::{hash_map::Entry, HashMap, HashSet};
use voxlet_compiler::entity::{Change, Document, Edit, Representation};
use voxlet_compiler::pipelines::surface::{OrientedPoint, Shape};
use voxlet_format::VoxletLimits;

/// Plan raw patch-local point updates for one named surface identity group.
pub(super) fn plan(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &SurfaceDeform,
) -> Result<(Mutation, usize), String> {
    if !control.delta.iter().all(|v| v.is_finite()) || !control.shear_x.is_finite() {
        return Err("surface deformation requires finite delta and shear_x".into());
    }
    let Some(Representation::Surface(model)) = doc.representations.get(&table.surface) else {
        return Err("expected a particle representation".into());
    };
    let node = model.nodes.get(&table.part).ok_or("missing surface part")?;
    let patch_name = match group.particles.first() {
        Some(Particle::Point { patch, .. }) => patch.as_str(),
        Some(_) => return Err("surface deformation only supports named points".into()),
        None => return Err("surface deformation requires at least one named point".into()),
    };
    let patch = node.patches.get(patch_name).ok_or("missing point patch")?;
    let Shape::Points { points } = &patch.shape else {
        return Err("requires an explicit point patch".into());
    };

    let mut selected_ids = HashSet::with_capacity(group.particles.len());
    let mut selected: Vec<(&str, &OrientedPoint)> = Vec::with_capacity(group.particles.len());
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for particle in &group.particles {
        let Particle::Point {
            patch: member_patch,
            point_id,
        } = particle
        else {
            return Err("surface deformation only supports named points".into());
        };
        if member_patch != patch_name {
            return Err("surface deformation requires all selected points on one patch".into());
        }
        let point_id = point_id.as_str();
        if !selected_ids.insert(point_id) {
            return Err("duplicate point in surface deformation group".into());
        }
        let (point, visible, _) = patch.point(point_id)?;
        if !visible {
            return Err("erased source point".into());
        }
        if !point.pos.iter().all(|v| v.is_finite()) {
            return Err("expected finite source point position".into());
        }
        if !point.normal.iter().all(|v| v.is_finite()) {
            return Err("expected finite source point normal".into());
        }
        if !point.radius.is_finite() {
            return Err("expected finite source point radius".into());
        }
        min_z = min_z.min(point.pos[2]);
        max_z = max_z.max(point.pos[2]);
        selected.push((point_id, point));
    }

    let max_z = f64::from(max_z);
    let height = max_z - f64::from(min_z);
    if !height.is_finite() {
        return Err("non-finite surface deformation height".into());
    }
    if control.shear_x != 0.0 && height == 0.0 {
        return Err("surface shear_x requires nonzero selected height".into());
    }
    // Shear displacement grows linearly as z decreases from max_z, so d(x')/dz = -shear_x / height.
    let shear_jac = if control.shear_x != 0.0 {
        let slope = -f64::from(control.shear_x) / height;
        if !slope.is_finite() {
            return Err("non-finite surface deformation shear slope".into());
        }
        Some(DMat3::from_cols(
            DVec3::X,
            DVec3::Y,
            DVec3::new(slope, 0.0, 1.0),
        ))
    } else {
        None
    };

    // Map each selected destination position back to its source position so we can
    // reject overlaps and later stream unselected points without allocating a set of them.
    let mut occupied: HashMap<[u32; 3], [u32; 3]> = HashMap::with_capacity(selected.len());
    let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
    let mut ops = Vec::new();
    let mut any_moved = false;
    for (point_id, point) in selected {
        let old_key = pos_key(point.pos);
        let shear = if control.shear_x == 0.0 {
            0.0
        } else {
            let ratio = (max_z - f64::from(point.pos[2])) / height;
            f64::from(control.shear_x) * ratio
        };
        let next_pos = [
            (f64::from(point.pos[0]) + f64::from(control.delta[0]) + shear) as f32,
            (f64::from(point.pos[1]) + f64::from(control.delta[1])) as f32,
            (f64::from(point.pos[2]) + f64::from(control.delta[2])) as f32,
        ];
        if !next_pos.iter().all(|v| v.is_finite()) {
            return Err("surface deformation produced a non-finite position".into());
        }
        let next_pos = canonical_pos(next_pos);
        let next_key = next_pos.map(f32::to_bits);
        let moved = next_key != old_key;
        any_moved |= moved;
        match occupied.entry(next_key) {
            Entry::Vacant(slot) => {
                slot.insert(old_key);
            }
            Entry::Occupied(existing) if *existing.get() != old_key => {
                return Err("surface deformation would overlap distinct points".into());
            }
            Entry::Occupied(_) => {}
        }

        // Skip disc mapping for pure translation or normals with x == 0, which the
        // shear cofactor leaves fixed, so their original bytes stay untouched.
        let (next_normal, next_radius) = match shear_jac {
            Some(jac) if point.normal[0] != 0.0 => {
                if point.radius <= 0.0 {
                    return Err(format!("{point_id}: expected positive source point radius"));
                }
                let unit_normal = DVec3::from(point.normal.map(f64::from))
                    .try_normalize()
                    .ok_or_else(|| format!("{point_id}: invalid source normal"))?;
                let (mapped_normal, mapped_radius) =
                    map_disc(point_id, unit_normal, f64::from(point.radius), jac)?;
                let mapped_normal = mapped_normal.as_vec3().to_array();
                let mapped_radius = mapped_radius as f32;
                if !mapped_normal.iter().all(|v| v.is_finite())
                    || !mapped_radius.is_finite()
                    || mapped_radius <= 0.0
                {
                    return Err("surface deformation produced a non-finite normal or radius".into());
                }
                (mapped_normal, mapped_radius)
            }
            _ => (point.normal, point.radius),
        };

        let normal_changed = next_normal != point.normal;
        let radius_changed = next_radius != point.radius;
        if moved || normal_changed || radius_changed {
            charge_edit_bytes(
                &mut remaining,
                std::mem::size_of::<Edit>() + table.part.len() + patch_name.len() + point_id.len(),
            )?;
            let mut updated = point.clone();
            if moved {
                updated.pos = next_pos;
            }
            if normal_changed {
                updated.normal = next_normal;
            }
            if radius_changed {
                updated.radius = next_radius;
            }
            ops.push(Edit {
                part: table.part.clone(),
                change: Change::UpdatePoint {
                    patch: patch_name.to_owned(),
                    point_id: point_id.to_owned(),
                    point: updated,
                },
            });
        }
    }

    if !any_moved {
        return Err("surface deformation moved no points".into());
    }
    for (id, point) in points {
        if selected_ids.contains(id.as_str()) {
            continue;
        }
        let key = pos_key(point.pos);
        if occupied.get(&key).is_some_and(|&origin| origin != key) {
            return Err("surface deformation collides with an unselected point".into());
        }
    }
    let changed_count = ops.len();
    Ok((
        Mutation {
            rep: table.surface.clone(),
            ops,
        },
        changed_count,
    ))
}

fn canonical_pos(pos: [f32; 3]) -> [f32; 3] {
    pos.map(|v| if v == 0.0 { 0.0 } else { v })
}

fn pos_key(pos: [f32; 3]) -> [u32; 3] {
    canonical_pos(pos).map(f32::to_bits)
}
