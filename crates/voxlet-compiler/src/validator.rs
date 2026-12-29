//! Static structural, animation-continuity, and spatial-budget validator for `.vxpack` & `.vxc`.

use std::collections::HashSet;

use glam::Quat;
use voxlet_format::{
    BoneVisual, LoopMode, PixelCardAsset, RigTemplate, SpatialIssueSeverity, SurfelAsset,
    SurfelRigBinding, VoxelBrickAsset, VoxletAssetPack, VoxletLimits, VoxletWorldBundle,
    SURFACE_BLOCK_WORDS, SURFACE_EMPTY_CELL,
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

fn validate_bone_visual(
    visual: &BoneVisual,
    brick_ids: &HashSet<&str>,
    card_ids: &HashSet<&str>,
    owner_desc: &str,
    rep: &mut ValidationReport,
) {
    match visual {
        BoneVisual::Empty => {}
        BoneVisual::Brick { brick_id, .. } => {
            if !brick_ids.contains(brick_id.as_str()) {
                rep.errors.push(format!(
                    "{owner_desc} references unknown brick '{brick_id}'"
                ));
            }
        }
        BoneVisual::PixelCard { card_id, .. } => {
            if !card_ids.contains(card_id.as_str()) {
                rep.errors.push(format!(
                    "{owner_desc} references unknown pixel card '{card_id}'"
                ));
            }
        }
        BoneVisual::IkLimb(ik) => {
            if !brick_ids.contains(ik.upper_brick_id.as_str())
                || !brick_ids.contains(ik.lower_brick_id.as_str())
            {
                rep.errors.push(format!(
                    "{owner_desc} IK limb references unknown upper/lower brick"
                ));
            }
        }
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
                    rep.warnings.push(format!(
                        "Brick '{}' frame '{}' is completely empty",
                        b.id, f.name
                    ));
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
        let expected_px = (c.width as usize) * (c.height as usize);
        if c.card_palette.len() > 256 {
            rep.errors.push(format!(
                "PixelCard '{}' card_palette len {} exceeds 256",
                c.id,
                c.card_palette.len()
            ));
        }
        if !c.indexed_delta_frames.is_empty() && c.card_palette.is_empty() {
            rep.errors.push(format!(
                "PixelCard '{}' has indexed_delta_frames without card_palette",
                c.id
            ));
        }
        if c.is_indexed_palette() {
            for (fi, fr) in c.indexed_delta_frames.iter().enumerate() {
                if fr.len() != expected_px {
                    rep.errors.push(format!(
                        "PixelCard '{}' indexed delta frame {} len {} != expected {}",
                        c.id,
                        fi,
                        fr.len(),
                        expected_px
                    ));
                }
            }
        }
        if !c.rgba_frames.is_empty() {
            let expected_rgba = expected_px * 4;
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
        if !c.frames.is_empty() {
            for (fi, fr) in c.frames.iter().enumerate() {
                if fr.len() != expected_px {
                    rep.errors.push(format!(
                        "PixelCard '{}' palette frame {} len {} != expected {}",
                        c.id,
                        fi,
                        fr.len(),
                        expected_px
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
        let mut rig_bone_ids = HashSet::with_capacity(rig.bones.len());
        for (bi, bone) in rig.bones.iter().enumerate() {
            rig_bone_ids.insert(bone.id.as_str());
            if let Some(pi) = bone.parent_index {
                if (pi as usize) >= bi {
                    rep.errors.push(format!(
                        "Rig '{}' bone '{}' parent_index {} must precede child index {} (topological order required)",
                        rig.id, bone.id, pi, bi
                    ));
                }
            }
            validate_bone_visual(
                &bone.visual,
                &brick_ids,
                &card_ids,
                &format!("Rig '{}' bone '{}'", rig.id, bone.id),
                rep,
            );
        }

        let mut socket_ids = HashSet::with_capacity(rig.sockets.len());
        for socket in &rig.sockets {
            if !socket_ids.insert(socket.id.as_str()) {
                rep.errors.push(format!(
                    "Rig '{}' has duplicate socket id '{}'",
                    rig.id, socket.id
                ));
            }
            if !rig_bone_ids.contains(socket.bone_id.as_str()) {
                rep.errors.push(format!(
                    "Rig '{}' socket '{}' references unknown bone '{}'",
                    rig.id, socket.id, socket.bone_id
                ));
            }
            let mut part_ids = HashSet::with_capacity(socket.allowed_parts.len());
            for part in &socket.allowed_parts {
                if !part_ids.insert(part.id.as_str()) {
                    rep.errors.push(format!(
                        "Rig '{}' socket '{}' has duplicate part id '{}'",
                        rig.id, socket.id, part.id
                    ));
                }
                validate_bone_visual(
                    &part.visual,
                    &brick_ids,
                    &card_ids,
                    &format!("Rig '{}' socket '{}' part '{}'", rig.id, socket.id, part.id),
                    rep,
                );
            }
            if let Some(default_part) = &socket.default_part_id {
                if !part_ids.contains(default_part.as_str()) {
                    rep.errors.push(format!(
                        "Rig '{}' socket '{}' default_part_id '{}' not found in allowed_parts",
                        rig.id, socket.id, default_part
                    ));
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

fn validate_surfels_and_bindings(
    surfels: &[SurfelAsset],
    bindings: &[SurfelRigBinding],
    rigs: &[RigTemplate],
    limits: &VoxletLimits,
    rep: &mut ValidationReport,
) {
    if surfels.len() > limits.max_surfels {
        rep.errors.push(format!(
            "surfels count {} exceeds limit {}",
            surfels.len(),
            limits.max_surfels
        ));
    }
    let mut surfel_map = std::collections::HashMap::with_capacity(surfels.len());
    for s in surfels {
        if surfel_map.insert(s.id.as_str(), s).is_some() {
            rep.errors.push(format!("Duplicate surfel id '{}'", s.id));
        }
        if s.points.is_empty() {
            rep.warnings
                .push(format!("Surfel '{}' has zero surface particles", s.id));
        }
        if let Err(err) = s.validate(limits) {
            rep.errors.push(err.to_string());
        }
    }
    let rig_map: std::collections::HashMap<&str, &RigTemplate> =
        rigs.iter().map(|r| (r.id.as_str(), r)).collect();
    for b in bindings {
        let Some(surfel) = surfel_map.get(b.surfel_id.as_str()) else {
            rep.errors.push(format!(
                "Surfel binding on rig '{}' references unknown surfel '{}'",
                b.rig_id, b.surfel_id
            ));
            continue;
        };
        let Some(rig) = rig_map.get(b.rig_id.as_str()) else {
            rep.errors.push(format!(
                "Surfel binding for '{}' references unknown rig '{}'",
                b.surfel_id, b.rig_id
            ));
            continue;
        };
        if let Some(skin) = &surfel.skin {
            if !b.inverse_bind_matrices.is_empty()
                && b.inverse_bind_matrices.len() != skin.joint_palette.len()
            {
                rep.errors.push(format!(
                    "Surfel binding '{}' -> '{}' IBM count {} != joint_palette len {}",
                    b.rig_id,
                    b.surfel_id,
                    b.inverse_bind_matrices.len(),
                    skin.joint_palette.len()
                ));
            }
            for &gi in &skin.joint_palette {
                if (gi as usize) >= rig.bones.len() {
                    rep.errors.push(format!(
                        "Surfel '{}' joint palette references bone {} out of rig '{}' bone count {}",
                        surfel.id,
                        gi,
                        rig.id,
                        rig.bones.len()
                    ));
                    break;
                }
            }
        } else if let Some(root_id) = &b.root_bone_id {
            if !rig.bones.iter().any(|bone| bone.id == *root_id) {
                rep.errors.push(format!(
                    "Surfel binding '{}' -> '{}' root_bone_id '{}' not found in rig",
                    b.rig_id, b.surfel_id, root_id
                ));
            }
        }
    }
}

pub fn validate_asset_pack(pack: &VoxletAssetPack, limits: &VoxletLimits) -> ValidationReport {
    let mut rep = ValidationReport::default();
    if let Err(e) = pack.validate_extensions(limits) {
        rep.errors.push(e.to_string());
    }
    if let Some(pal) = &pack.palette {
        if pal.slots.len() < 2 {
            rep.errors
                .push("Asset pack palette must define at least 2 material slots.".into());
        }
    }
    validate_asset_catalog(&pack.bricks, &pack.cards, &pack.rigs, limits, &mut rep);
    validate_surfels_and_bindings(
        &pack.surfels,
        &pack.surfel_bindings,
        &pack.rigs,
        limits,
        &mut rep,
    );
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
    validate_surfels_and_bindings(
        &bundle.surfels,
        &bundle.surfel_bindings,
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

    // Warn if indexed bricks or global-palette cards reference an empty/transparent palette slot.
    let mut warned_slots = [false; 256];
    let mut check_slot = |idx: u8, owner: &str| {
        if idx == 0 || warned_slots[idx as usize] {
            return;
        }
        let slot = bundle.palette.slot(idx);
        if slot.albedo_rgba[3] == 0 && slot.night_rgba[3] == 0 && slot.emissive == 0 {
            warned_slots[idx as usize] = true;
            rep.warnings.push(format!(
                "Asset '{owner}' references empty/transparent palette slot {idx} (possible missing palette merge)"
            ));
        }
    };
    for brick in &bundle.bricks {
        for frame in &brick.frames {
            for &idx in &frame.voxels {
                check_slot(idx, &brick.id);
            }
        }
    }
    for card in &bundle.cards {
        if !card.is_true_color() {
            for frame in &card.frames {
                for &idx in frame {
                    check_slot(idx, &card.id);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{
        AssetPackMeta, CardFacing, RigBoneSpec, RigSocketSpec, SocketPartOption, VoxelBrickFrame,
    };

    #[test]
    fn validates_indexed_delta_cards_and_rig_sockets() {
        let mut valid_card = PixelCardAsset {
            id: "hero_card".into(),
            width: 2,
            height: 2,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: Vec::new(),
            rgba_frames: vec![vec![255, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 255, 255]; 4],
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        };
        valid_card.encode_indexed_delta(255);
        assert!(valid_card.is_indexed_palette());

        let brick = VoxelBrickAsset {
            id: "hat_brick".into(),
            dims: [2, 2, 2],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "f0".into(),
                voxels: vec![1; 8],
                sparse_surface: None,
            }],
        };

        let rig = RigTemplate {
            id: "hero_rig".into(),
            walk_reference_speed: 1.0,
            bones: vec![RigBoneSpec {
                id: "head".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Empty,
            }],
            clips: Vec::new(),
            sockets: vec![RigSocketSpec {
                id: "head_top".into(),
                label: "Head Top".into(),
                bone_id: "head".into(),
                category: "head".into(),
                local_offset: [0.0, 0.0, 2.0],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                local_scale: [1.0; 3],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: vec![SocketPartOption {
                    id: "hat".into(),
                    label: "Hat".into(),
                    visual: BoneVisual::Brick {
                        brick_id: "hat_brick".into(),
                        default_frame: 0,
                    },
                }],
            }],
            extensions: None,
        };

        let mut pack = VoxletAssetPack {
            meta: AssetPackMeta {
                id: "val_test".into(),
                name: "Val Test".into(),
                version: "1.0.0".into(),
                author: "test".into(),
                license: "MIT".into(),
                description: String::new(),
                tags: vec![],
            },
            palette: None,
            bricks: vec![brick],
            cards: vec![valid_card],
            rigs: vec![rig],
            surfels: vec![],
            surfel_bindings: vec![],
        };
        let limits = VoxletLimits::default();
        assert!(validate_asset_pack(&pack, &limits).is_valid());

        // Break indexed delta frame length + palette > 256 + unknown socket bone + unknown part brick.
        pack.cards[0].indexed_delta_frames[0].pop();
        pack.cards[0].card_palette.resize(257, [0, 0, 0, 255]);
        pack.rigs[0].sockets[0].bone_id = "missing_bone".into();
        pack.rigs[0].sockets[0]
            .allowed_parts
            .push(SocketPartOption {
                id: "bad_part".into(),
                label: "Bad".into(),
                visual: BoneVisual::PixelCard {
                    card_id: "missing_card".into(),
                    size_voxels: [4.0, 4.0],
                },
            });
        let bad = validate_asset_pack(&pack, &limits);
        assert!(!bad.is_valid());
        assert!(bad.errors.iter().any(|e| e.contains("exceeds 256")));
        assert!(bad.errors.iter().any(|e| e.contains("indexed delta frame")));
        assert!(bad.errors.iter().any(|e| e.contains("unknown bone")));
        assert!(bad.errors.iter().any(|e| e.contains("unknown pixel card")));
    }
}
