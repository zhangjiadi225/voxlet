//! Owned candidates isolate palette allocation, reference rebasing and limit failures.
use super::*;
use std::collections::BTreeSet;

pub struct Assets {
    palette: Option<MaterialPalette>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<PixelCardAsset>,
    rigs: Vec<RigTemplate>,
    surfels: Vec<SurfelAsset>,
    bindings: Vec<SurfelRigBinding>,
}

impl From<VoxletAssetPack> for Assets {
    fn from(pack: VoxletAssetPack) -> Self {
        Self {
            palette: pack.palette,
            bricks: pack.bricks,
            cards: pack.cards,
            rigs: pack.rigs,
            surfels: pack.surfels,
            bindings: pack.surfel_bindings,
        }
    }
}
impl From<VoxletWorldBundle> for Assets {
    fn from(world: VoxletWorldBundle) -> Self {
        Self {
            palette: Some(world.palette),
            bricks: world.bricks,
            cards: world.cards,
            rigs: world.rigs,
            surfels: world.surfels,
            bindings: world.surfel_bindings,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Imported {
    pub rigs: Vec<String>,
    pub bricks: usize,
    pub cards: usize,
    pub surfels: usize,
    pub remapped_palette_slots: usize,
}

fn check_ids<'a>(
    kind: &str,
    existing: impl Iterator<Item = &'a str>,
    incoming: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let mut ids: BTreeSet<_> = existing.collect();
    for id in incoming {
        if !ids.insert(id) {
            return Err(format!("duplicate {kind} '{id}', choose a distinct prefix"));
        }
    }
    Ok(())
}

impl Assets {
    /// Prefix only asset identities. Local clip, bone, option and socket IDs remain stable.
    pub fn merge(
        mut self,
        mut target: VoxletWorldBundle,
        prefix: &str,
        limits: &VoxletLimits,
    ) -> Result<(VoxletWorldBundle, Imported), String> {
        let prefix_id = |s: &mut String| s.insert_str(0, prefix);
        for b in &mut self.bricks {
            prefix_id(&mut b.id);
        }
        for c in &mut self.cards {
            prefix_id(&mut c.id);
        }
        for s in &mut self.surfels {
            prefix_id(&mut s.id);
        }
        for r in &mut self.rigs {
            prefix_id(&mut r.id);
            if let Some(ext) = &mut r.extensions {
                if let Some(live) = &mut ext.live_layers {
                    for tile in live.layers.iter_mut().flat_map(|l| &mut l.frames) {
                        prefix_id(&mut tile.card_id);
                    }
                }
                for driver in &mut ext.drivers {
                    if let voxlet_format::RigDriverTarget::MorphWeight {
                        surfel_index,
                        target_index,
                    } = &mut driver.target
                    {
                        let local = usize::from(*surfel_index);
                        self.surfels
                            .get(local)
                            .and_then(|s| s.morph_table.as_ref())
                            .and_then(|t| t.targets.get(usize::from(*target_index)))
                            .ok_or_else(|| format!("{}: invalid local shape binding", driver.id))?;
                        *surfel_index = u16::try_from(target.surfels.len() + local)
                            .map_err(|_| "merged surface index exceeds u16")?;
                    }
                }
            }
            let visuals = r.bones.iter_mut().map(|b| &mut b.visual).chain(
                r.sockets
                    .iter_mut()
                    .flat_map(|s| s.allowed_parts.iter_mut().map(|a| &mut a.visual)),
            );
            for visual in visuals {
                use voxlet_format::BoneVisual;
                match visual {
                    BoneVisual::Brick { brick_id, .. } => prefix_id(brick_id),
                    BoneVisual::PixelCard { card_id, .. } => prefix_id(card_id),
                    BoneVisual::IkLimb(limb) => {
                        prefix_id(&mut limb.upper_brick_id);
                        prefix_id(&mut limb.lower_brick_id);
                    }
                    BoneVisual::Empty => {}
                }
            }
        }
        for b in &mut self.bindings {
            prefix_id(&mut b.rig_id);
            prefix_id(&mut b.surfel_id);
        }
        check_ids(
            "brick",
            target.bricks.iter().map(|b| b.id.as_str()),
            self.bricks.iter().map(|b| b.id.as_str()),
        )?;
        check_ids(
            "card",
            target.cards.iter().map(|b| b.id.as_str()),
            self.cards.iter().map(|b| b.id.as_str()),
        )?;
        check_ids(
            "rig",
            target.rigs.iter().map(|b| b.id.as_str()),
            self.rigs.iter().map(|b| b.id.as_str()),
        )?;
        check_ids(
            "surfel",
            target.surfels.iter().map(|b| b.id.as_str()),
            self.surfels.iter().map(|b| b.id.as_str()),
        )?;
        let mut bindings = BTreeSet::new();
        for b in &self.bindings {
            if !self.rigs.iter().any(|r| r.id == b.rig_id)
                || !self.surfels.iter().any(|s| s.id == b.surfel_id)
                || !bindings.insert((&b.rig_id, &b.surfel_id))
            {
                return Err(format!(
                    "unresolved or duplicate particle binding {}/{}",
                    b.rig_id, b.surfel_id
                ));
            }
        }
        let remapped_palette_slots = remap_imported_palette(
            &mut target,
            self.palette.as_ref(),
            &mut self.bricks,
            &mut self.cards,
        )?;
        let report = Imported {
            rigs: self.rigs.iter().map(|r| r.id.clone()).collect(),
            bricks: self.bricks.len(),
            cards: self.cards.len(),
            surfels: self.surfels.len(),
            remapped_palette_slots,
        };
        target.bricks.extend(self.bricks);
        target.cards.extend(self.cards);
        target.rigs.extend(self.rigs);
        target.surfels.extend(self.surfels);
        target.surfel_bindings.extend(self.bindings);
        // Cast actors are assigned only after all asset merges. Validate
        // their staging references with the completed scene.
        let staging = target.environment.staging.take();
        let interactions = std::mem::take(&mut target.environment.interactions);
        target.validate_limits(limits).map_err(|e| e.to_string())?;
        target.environment.staging = staging;
        target.environment.interactions = interactions;
        Ok((target, report))
    }
}

fn is_empty_palette_slot(slot: MaterialSlot) -> bool {
    slot.albedo_rgba[3] == 0 && slot.night_rgba[3] == 0 && slot.emissive == 0
}

fn asset_slots(bricks: &[VoxelBrickAsset], cards: &[PixelCardAsset]) -> [bool; 256] {
    let mut used = [false; 256];
    let brick_frames = bricks.iter().flat_map(|b| &b.frames).map(|f| &f.voxels);
    let card_frames = cards
        .iter()
        .filter(|c| !c.is_true_color())
        .flat_map(|c| &c.frames);
    for &slot in brick_frames.chain(card_frames).flatten() {
        used[usize::from(slot)] = true;
    }
    used
}

fn collect_used_palette_slots(bundle: &VoxletWorldBundle) -> [bool; 256] {
    let mut used = asset_slots(&bundle.bricks, &bundle.cards);
    for &idx in bundle.chunks.iter().flat_map(|c| &c.packed_subblocks) {
        used[usize::from(idx)] = true;
    }
    for actor in &bundle.actors {
        for &(from, to) in &actor.palette_remap {
            used[usize::from(from)] = true;
            used[usize::from(to)] = true;
        }
    }
    used
}

fn remap_imported_palette(
    target: &mut VoxletWorldBundle,
    src_palette: Option<&MaterialPalette>,
    bricks: &mut [VoxelBrickAsset],
    cards: &mut [PixelCardAsset],
) -> Result<usize, String> {
    let Some(src_pal) = src_palette else {
        return Ok(0);
    };
    let src_used = asset_slots(bricks, cards);
    if !src_used[1..].contains(&true) {
        return Ok(0);
    }

    if target.palette.slots.len() < 256 {
        target.palette.slots.resize(256, MaterialSlot::default());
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

        // Prefer the original index when equal. Declared material values
        // and actor remaps are reserved even if no brick uses them yet.
        let mut slots = std::iter::once(src_idx).chain(1..256);
        let dst_idx = slots
            .clone()
            .find(|&i| target.palette.slots[i] == src_slot)
            .or_else(|| {
                slots.find(|&i| !target_used[i] && is_empty_palette_slot(target.palette.slots[i]))
            })
            .ok_or("palette overflow while importing pack: no free material slot")?;
        target.palette.slots[dst_idx] = src_slot;
        target_used[dst_idx] = true;
        remap[src_idx] = dst_idx as u8;
        remapped_count += usize::from(dst_idx != src_idx);
    }
    let brick_frames = bricks
        .iter_mut()
        .flat_map(|b| &mut b.frames)
        .map(|f| &mut f.voxels);
    let card_frames = cards
        .iter_mut()
        .filter(|c| !c.is_true_color())
        .flat_map(|c| &mut c.frames);
    for idx in brick_frames.chain(card_frames).flatten() {
        *idx = remap[usize::from(*idx)];
    }

    Ok(remapped_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use voxlet_format::{AssetPackMeta, VoxelBrickFrame};

    fn pack(id: &str, color: [u8; 4]) -> VoxletAssetPack {
        let mut palette = MaterialPalette::default();
        palette.set_slot(
            1,
            MaterialSlot {
                albedo_rgba: color,
                ..Default::default()
            },
        );
        VoxletAssetPack {
            meta: AssetPackMeta {
                id: id.into(),
                name: id.into(),
                version: "1".into(),
                author: String::new(),
                license: String::new(),
                description: String::new(),
                tags: vec![],
            },
            palette: Some(palette),
            bricks: vec![VoxelBrickAsset {
                id: id.into(),
                dims: [1; 3],
                pivot: [0.; 3],
                frames: vec![VoxelBrickFrame {
                    name: "a".into(),
                    voxels: vec![1],
                    sparse_surface: None,
                }],
            }],
            cards: vec![],
            rigs: vec![],
            surfels: vec![],
            surfel_bindings: vec![],
        }
    }

    #[test]
    fn shape_drivers_follow_imported_and_overlaid_surface_indices() {
        use voxlet_format::{BoneVisual, RigBoneSpec, RigDriverTarget};
        let recipe: SceneRecipeSpec = serde_json::from_value(json!({
            "meta":{"id":"stage","title":"stage","author":"","description":""},
            "environment": EnvironmentSpec::default()
        }))
        .unwrap();
        let mut source = pack("one", [128, 0, 40, 255]);
        source.rigs.push(RigTemplate {
            id: "model".into(),
            bones: vec![RigBoneSpec {
                id: "root".into(), parent_index: None, rest_offset: [0.; 3],
                rest_rotation_quat: [0., 0., 0., 1.], rest_scale: [1.; 3], visual: BoneVisual::Empty,
            }],
            clips: vec![], walk_reference_speed: 1., sockets: vec![],
            extensions: Some(serde_json::from_value(json!({
                "params": [{"id":"a","kind":"scalar","default_value":0.0,"min":0.0,"max":1.0}],
                "drivers": [{"id":"shape","scope":"actor_shared","input":{"param":{"param_index":0}},
                    "target":{"morph_weight":{"surfel_index":0,"target_index":0}},
                    "combine":{"kind":"exclusive"},
                    "samples":[{"input":0.0,"value":{"kind":"scalar","value":0.0}},
                               {"input":1.0,"value":{"kind":"scalar","value":1.0}}]}]
            })).unwrap()),
        });
        source.surfels.push(SurfelAsset {
            id: "shell".into(), bounds_min: [-1.; 3], bounds_max: [1.; 3],
            radius_scale: 1., surface_area: 1., points: vec![[0; 4]].into(),
            skin: None, lod_levels: vec![], outline_enabled: false,
            double_sided: false, unlit_shading: false,
            morph_table: Some(serde_json::from_value(json!({
                "targets":[{"name":"p","max_displacement":1.0,"deltas":[
                    {"point_index":0,"pos_delta":[1,0,0],"normal_delta":[0,0,0],"radius_delta":0.0}
                ]}], "max_influences_per_point":1
            })).unwrap()),
        });
        source.surfel_bindings.push(SurfelRigBinding {
            rig_id: "model".into(),
            surfel_id: "shell".into(),
            root_bone_id: Some("root".into()),
            inverse_bind_matrices: vec![],
        });
        let base = compile_recipe_with_packs(&recipe, std::slice::from_ref(&source));
        let (merged, _) = Assets::from(source.clone())
            .merge(base, "b.", &VoxletLimits::default())
            .unwrap();
        let mut second = source.clone();
        second.rigs[0].id = "b.model".into();
        second.surfels[0].id = "b.shell".into();
        second.surfel_bindings[0].rig_id = "b.model".into();
        second.surfel_bindings[0].surfel_id = "b.shell".into();
        let overlay = compile_recipe_with_packs(&recipe, &[source, second]);
        for bundle in [merged, overlay] {
            for (i, rig) in bundle.rigs.iter().enumerate() {
                let driver = &rig.extensions.as_ref().unwrap().drivers[0];
                assert_eq!(
                    driver.target,
                    RigDriverTarget::MorphWeight {
                        surfel_index: i as u16,
                        target_index: 0,
                    }
                );
            }
        }
    }

    #[test]
    fn file_and_session_import_agree_on_color_and_refuse_replacement() {
        let recipe:SceneRecipeSpec=serde_json::from_value(json!({"meta":{"id":"stage","title":"stage","author":"","description":""},"environment":EnvironmentSpec::default()})).unwrap();
        let a = pack("one", [128, 0, 40, 255]);
        let b = pack("two", [90, 100, 255, 255]);
        let limits = VoxletLimits::default();
        let file =
            try_compile_recipe_with_packs(&recipe, vec![a.clone(), b.clone()], &limits).unwrap();
        let (base, _) = Assets::from(a.clone())
            .merge(compile_recipe(&recipe), "", &limits)
            .unwrap();
        let (live, _) = Assets::from(b).merge(base, "", &limits).unwrap();
        assert_eq!(file.encode_vxc().unwrap(), live.encode_vxc().unwrap());
        assert_eq!(live.bricks[0].frames[0].voxels, [1]);
        assert_eq!(live.bricks[1].frames[0].voxels, [2]);
        assert_eq!(live.palette.slot(2).albedo_rgba, [90, 100, 255, 255]);
        assert!(
            try_compile_recipe_with_packs(&recipe, vec![a.clone(), a.clone()], &limits).is_err()
        );
        assert!(Assets::from(a).merge(live, "", &limits).is_err());
    }
}
