//! Static structural, animation-continuity, and spatial-budget validator for `.vxpack` & `.vxc`.

use std::collections::HashSet;

use glam::Quat;
use voxlet_format::{
    BoneVisual, LoopMode, PixelCardAsset, RigTemplate, SpatialIssueSeverity, VoxelBrickAsset,
    VoxletAssetPack, VoxletLimits, VoxletWorldBundle, SURFACE_BLOCK_WORDS, SURFACE_EMPTY_CELL,
};

use crate::spatial::inspect_world_bundle;

#[derive(Debug, Default)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

fn validate_asset_catalog<'a>(
    bricks: &'a [VoxelBrickAsset],
    cards: &'a [PixelCardAsset],
    rigs: &'a [RigTemplate],
    limits: &VoxletLimits,
    rep: &mut ValidationReport,
) -> (HashSet<&'a str>, HashSet<&'a str>, HashSet<&'a str>) {
    if bricks.len() > limits.max_bricks {
        rep.errors.push(format!(
            "bricks count {} exceeds limit {}",
            bricks.len(),
            limits.max_bricks
        ));
    }

    let mut brick_ids = HashSet::new();
    for b in bricks {
        if !brick_ids.insert(b.id.as_str()) {
            rep.errors.push(format!("Duplicate brick id '{}'", b.id));
        }
        if b.dims[0] == 0 || b.dims[1] == 0 || b.dims[2] == 0 {
            rep.errors
                .push(format!("Brick '{}' has zero dimension {:?}", b.id, b.dims));
        }
        if b.frames.is_empty() {
            rep.errors
                .push(format!("Brick '{}' has zero voxel frames", b.id));
        }
        let expected = b.voxel_len();
        for f in &b.frames {
            if let Some(sparse) = &f.sparse_surface {
                let expected_macro = (sparse.grid_dims[0] as usize)
                    * (sparse.grid_dims[1] as usize)
                    * (sparse.grid_dims[2] as usize);
                if sparse.macro_cells.len() != expected_macro {
                    rep.errors.push(format!(
                        "Brick '{}' frame '{}' sparse macro_cells len {} != expected {}",
                        b.id,
                        f.name,
                        sparse.macro_cells.len(),
                        expected_macro
                    ));
                }
                for &cell in &sparse.macro_cells {
                    if cell != SURFACE_EMPTY_CELL && (cell as usize) >= sparse.blocks.len() {
                        rep.errors.push(format!(
                            "Brick '{}' frame '{}' sparse macro cell references out-of-range block {}",
                            b.id, f.name, cell
                        ));
                        break;
                    }
                }
                for (bi, blk) in sparse.blocks.iter().enumerate() {
                    if blk.len() != SURFACE_BLOCK_WORDS {
                        rep.errors.push(format!(
                            "Brick '{}' frame '{}' sparse block {} len {} != {}",
                            b.id,
                            f.name,
                            bi,
                            blk.len(),
                            SURFACE_BLOCK_WORDS
                        ));
                    }
                }
            } else {
                if f.voxels.len() != expected {
                    rep.errors.push(format!(
                        "Brick '{}' frame '{}' voxel len {} != expected {}",
                        b.id,
                        f.name,
                        f.voxels.len(),
                        expected
                    ));
                }
                if f.voxels.iter().all(|&v| v == 0) {
                    rep.warnings
                        .push(format!("Brick '{}' frame '{}' is completely empty", b.id, f.name));
                }
            }
        }
    }

    let mut card_ids = HashSet::new();
    for c in cards {
        if !card_ids.insert(c.id.as_str()) {
            rep.errors.push(format!("Duplicate card id '{}'", c.id));
        }
        if c.width == 0 || c.height == 0 {
            rep.errors.push(format!(
                "PixelCard '{}' has zero dimensions {}x{}",
                c.id, c.width, c.height
            ));
        }
        if c.frame_count() == 0 {
            rep.errors
                .push(format!("PixelCard '{}' has zero frames", c.id));
        }
        if c.is_true_color() {
            let expected_rgba = (c.width as usize) * (c.height as usize) * 4;
            for (fi, fr) in c.rgba_frames.iter().enumerate() {
                if fr.len() != expected_rgba {
                    rep.errors.push(format!(
                        "PixelCard '{}' rgba frame {} len {} != expected {}",
                        c.id,
                        fi,
                        fr.len(),
                        expected_rgba
                    ));
                }
            }
        }
    }

    let mut rig_ids = HashSet::new();
    for rig in rigs {
        if !rig_ids.insert(rig.id.as_str()) {
            rep.errors.push(format!("Duplicate rig id '{}'", rig.id));
        }
        for (bi, bone) in rig.bones.iter().enumerate() {
            if let Some(pi) = bone.parent_index {
                if (pi as usize) >= bi {
                    rep.errors.push(format!(
                        "Rig '{}' bone '{}' parent_index {} must precede child index {} (topological order required)",
                        rig.id, bone.id, pi, bi
                    ));
                }
            }
            match &bone.visual {
                BoneVisual::Empty => {}
                BoneVisual::Brick { brick_id, .. } => {
                    if !brick_ids.contains(brick_id.as_str()) {
                        rep.errors.push(format!(
                            "Rig '{}' bone '{}' references unknown brick '{}'",
                            rig.id, bone.id, brick_id
                        ));
                    }
                }
                BoneVisual::PixelCard { card_id, .. } => {
                    if !card_ids.contains(card_id.as_str()) {
                        rep.errors.push(format!(
                            "Rig '{}' bone '{}' references unknown pixel card '{}'",
                            rig.id, bone.id, card_id
                        ));
                    }
                }
                BoneVisual::IkLimb(ik) => {
                    if !brick_ids.contains(ik.upper_brick_id.as_str())
                        || !brick_ids.contains(ik.lower_brick_id.as_str())
                    {
                        rep.errors.push(format!(
                            "Rig '{}' bone '{}' IK limb references unknown upper/lower brick",
                            rig.id, bone.id
                        ));
                    }
                }
            }
        }

        for clip in &rig.clips {
            if clip.duration_ms == 0 {
                rep.errors.push(format!(
                    "Rig '{}' clip '{}' duration_ms must be > 0",
                    rig.id, clip.id
                ));
            }
            if clip.mode == LoopMode::Loop {
                for track in &clip.tracks {
                    if track.keyframes.len() >= 2 {
                        let first = track.keyframes.first().unwrap();
                        let last = track.keyframes.last().unwrap();
                        let q0 = Quat::from_array(first.rotation_quat).normalize();
                        let q1 = Quat::from_array(last.rotation_quat).normalize();
                        if q0.dot(q1).abs() < 0.992 {
                            rep.errors.push(format!(
                                "Rig '{}' loop clip '{}' track '{}' has rotation seam snap between t={} and t={}",
                                rig.id, clip.id, track.bone_id, first.t, last.t
                            ));
                        }
                        let pos_err = (first.translation[0] - last.translation[0]).abs()
                            + (first.translation[1] - last.translation[1]).abs()
                            + (first.translation[2] - last.translation[2]).abs();
                        if pos_err > 0.25 {
                            rep.errors.push(format!(
                                "Rig '{}' loop clip '{}' track '{}' has translation seam jump ({:.3})",
                                rig.id, clip.id, track.bone_id, pos_err
                            ));
                        }
                    }
                }
            }
        }
    }

    (brick_ids, card_ids, rig_ids)
}

pub fn validate_asset_pack(pack: &VoxletAssetPack, limits: &VoxletLimits) -> ValidationReport {
    let mut rep = ValidationReport::default();
    if let Some(pal) = &pack.palette {
        if pal.slots.len() < 2 {
            rep.errors
                .push("Asset pack palette must define at least 2 material slots.".into());
        }
    }
    validate_asset_catalog(&pack.bricks, &pack.cards, &pack.rigs, limits, &mut rep);
    rep
}

pub fn validate_world_bundle(
    bundle: &VoxletWorldBundle,
    limits: &VoxletLimits,
) -> ValidationReport {
    let mut rep = ValidationReport::default();

    if let Err(e) = bundle.validate_limits(limits) {
        rep.errors.push(e.to_string());
    }

    if bundle.palette.slots.len() < 2 {
        rep.errors
            .push("Palette must define at least 2 material slots (slot 0 = air).".into());
    }

    let (brick_ids, card_ids, rig_ids) = validate_asset_catalog(
        &bundle.bricks,
        &bundle.cards,
        &bundle.rigs,
        limits,
        &mut rep,
    );

    for placed in &bundle.placed_cards {
        if !card_ids.contains(placed.card_id.as_str()) {
            rep.errors.push(format!(
                "Placed card references unknown card_id '{}'",
                placed.card_id
            ));
        }
    }

    for actor in &bundle.actors {
        if !rig_ids.contains(actor.rig_id.as_str()) {
            rep.errors.push(format!(
                "Actor '{}' references unknown rig '{}'",
                actor.id, actor.rig_id
            ));
        }
        for ov in &actor.visual_overrides {
            if !brick_ids.contains(ov.brick_id.as_str()) {
                rep.errors.push(format!(
                    "Actor '{}' visual_override on bone '{}' references unknown brick '{}'",
                    actor.id, ov.bone_id, ov.brick_id
                ));
            }
        }
    }

    rep
}

/// Validates spatial placement integrity by delegating to `inspect_world_bundle`.
/// Maps `Error` issues to `errors`; when `strict` is true, `Warning` issues also become `errors`.
pub fn validate_world_spatial(bundle: &VoxletWorldBundle, strict: bool) -> ValidationReport {
    let mut rep = ValidationReport::default();
    let inspect = inspect_world_bundle(bundle);
    for issue in inspect.issues {
        let msg = format!("[{}] {}", issue.code, issue.message);
        match issue.severity {
            SpatialIssueSeverity::Error => rep.errors.push(msg),
            SpatialIssueSeverity::Warning => {
                if strict {
                    rep.errors.push(msg);
                } else {
                    rep.warnings.push(msg);
                }
            }
            SpatialIssueSeverity::Info => {}
        }
    }
    rep
}
