//! Bake only used drawing combinations. Surface variants share the decoded
//! points and bone order. Only their rig bindings (draw membership) differ.
use super::{Instance, Provenance, Scene, SourceMap};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::{
    entity::{select_equipment, Document, Product},
    recipe::{Assets, Equipment},
};
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fitting {
    pub selected: Equipment,
    pub map: String,
    pub rig: String,
}

impl Scene {
    pub fn source_map(&self, actor: &str) -> Result<&SourceMap, String> {
        self.stage.source_map(&self.maps, actor)
    }
}

impl super::Stage {
    pub(crate) fn source_map<'a>(
        &self,
        maps: &'a BTreeMap<String, SourceMap>,
        actor: &str,
    ) -> Result<&'a SourceMap, String> {
        let source = self.cast.actors.get(actor).ok_or("unknown actor")?;
        let key = self.fittings.get(actor).map_or(&source.asset, |f| &f.map);
        maps.get(key).ok_or("missing asset map".into())
    }
}

#[derive(Default)]
pub(super) struct Fittings {
    pub actors: BTreeMap<String, Fitting>,
    pub maps: BTreeMap<String, SourceMap>,
}

impl Fittings {
    pub fn add(
        &mut self,
        key: &str,
        product: Product,
        actors: &BTreeMap<String, Instance>,
        source: &Provenance,
        rep: &str,
        document: impl FnOnce() -> Result<Document, String>,
    ) -> Result<Product, String> {
        if source.sockets.is_empty() {
            return Ok(product);
        }
        let mut groups = BTreeMap::<Equipment, Vec<&String>>::new();
        for (id, actor) in actors.iter().filter(|(_, a)| a.asset == key) {
            let selected = select_equipment(&source.sockets, &actor.equipment)
                .map_err(|e| format!("{id}: {e}"))?;
            groups.entry(selected).or_default().push(id);
        }
        let default = select_equipment(&source.sockets, &Equipment::new())?;
        let base = product
            .bundle
            .actors
            .first()
            .ok_or("missing preview actor")?
            .rig_id
            .clone();
        let mut record = |ids: Vec<&String>, selected: Equipment, rig: &str, map: &str| {
            for id in ids {
                self.actors.insert(
                    id.clone(),
                    Fitting {
                        selected: selected.clone(),
                        rig: rig.to_owned(),
                        map: map.to_owned(),
                    },
                );
            }
        };
        if groups.len() == 1 && groups.contains_key(&default) {
            record(groups.remove(&default).unwrap(), default, &base, key);
            return Ok(product);
        }
        let mut doc = document()?;
        if doc.revision()? != source.revision
            || doc.sockets != source.sockets
            || doc.entity_id != source.entity_id
        {
            return Err(format!("{key}: mismatched equipment source"));
        }
        if matches!(
            product.locations,
            SourceMap::Pixels { .. } | SourceMap::LiveLayers { .. }
        ) {
            let mut original = Some(product);
            let mut combined: Option<Product> = None;
            for (i, (selected, ids)) in groups.into_iter().enumerate() {
                let variant = if selected == default {
                    original.take().unwrap()
                } else {
                    for (name, option) in &selected {
                        doc.sockets
                            .get_mut(name)
                            .unwrap()
                            .default
                            .clone_from(option);
                    }
                    doc.encode(rep)?.decode()?
                };
                if let Some(primary) = combined {
                    let prefix = format!("fit{i}.");
                    let rig = format!("{prefix}{base}");
                    let map = format!("{key}.fit.{i}");
                    if self.maps.insert(map.clone(), variant.locations).is_some() {
                        return Err("duplicate variant map".into());
                    }
                    let (bundle, _) = Assets::from(variant.bundle).merge(
                        primary.bundle,
                        &prefix,
                        &VoxletLimits::default(),
                    )?;
                    combined = Some(Product {
                        bundle,
                        locations: primary.locations,
                    });
                    record(ids, selected, &rig, &map);
                } else {
                    combined = Some(variant);
                    record(ids, selected, &base, key);
                }
            }
            return combined.ok_or("missing drawing variant".into());
        }

        // Compile every option in one bone space. A selection never changes
        // point identity or joint indices, including at blended seams.
        let sockets = std::mem::take(&mut doc.sockets);
        let mut all = doc.encode(rep)?.decode()?;
        doc.sockets = sockets;
        let SourceMap::Surface { parts } = &all.locations else {
            return Err("expected a particle source".into());
        };
        let world = &mut all.bundle;
        let rig = world.rigs.pop().ok_or("missing surface rig")?;
        let bindings = std::mem::take(&mut world.surfel_bindings);
        let mut used = BTreeSet::new();
        for (i, (selected, ids)) in groups.into_iter().enumerate() {
            let inactive = doc.inactive_parts(&selected)?;
            let excluded: BTreeSet<_> = inactive
                .iter()
                .filter_map(|part| parts[part].surfel_id.as_ref())
                .collect();
            let mut variant = rig.clone();
            if i > 0 {
                variant.id = format!("fit{i}.{base}");
            }
            record(ids, selected, &variant.id, key);
            let start = world.surfel_bindings.len();
            for binding in &bindings {
                if !excluded.contains(&binding.surfel_id) {
                    let mut b = binding.clone();
                    b.rig_id.clone_from(&variant.id);
                    used.insert(&binding.surfel_id);
                    world.surfel_bindings.push(b);
                }
            }
            if world.surfel_bindings.len() == start {
                return Err("equipment removed every particle draw".into());
            }
            world.rigs.push(variant);
        }
        // Equipment can remove an earlier surface. Rebind each variant's drivers to
        // the compacted stream and omit targets belonging to unequipped parts.
        let mut next = 0usize;
        let slots: Vec<_> = world
            .surfels
            .iter()
            .map(|s| {
                used.contains(&s.id).then(|| {
                    let slot = next;
                    next += 1;
                    slot
                })
            })
            .collect();
        for rig in &mut world.rigs {
            let Some(ext) = &mut rig.extensions else {
                continue;
            };
            let bound: BTreeSet<_> = world
                .surfel_bindings
                .iter()
                .filter(|b| b.rig_id == rig.id)
                .map(|b| &b.surfel_id)
                .collect();
            let targets: BTreeSet<_> = world
                .surfels
                .iter()
                .filter(|s| bound.contains(&s.id))
                .filter_map(|s| s.morph_table.as_ref())
                .flat_map(|table| table.targets.iter().map(|t| &t.name))
                .collect();
            ext.drivers.retain_mut(|driver| {
                let voxlet_format::RigDriverTarget::MorphWeight { surfel_index, .. } =
                    &mut driver.target
                else {
                    return true;
                };
                let i = usize::from(*surfel_index);
                let Some(Some(slot)) = slots.get(i) else {
                    return false;
                };
                *surfel_index = *slot as u16;
                bound.contains(&world.surfels[i].id)
            });
            for clip in ext.clip_extensions.values_mut() {
                clip.morph_tracks
                    .retain(|t| targets.contains(&t.param_name));
            }
        }
        world.surfels.retain(|a| used.contains(&a.id));
        Ok(all)
    }
}
