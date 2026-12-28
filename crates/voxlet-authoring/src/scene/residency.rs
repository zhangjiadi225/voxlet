//! A runtime view over a verified cast. The full pinned source, its camera
//! fit and acceptance receipt never change when the window moves.
use super::{Cast, Scene};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use voxlet_format::{RigDriverTarget, VoxletLimits, VoxletWorldBundle};

pub(super) fn namespace(alias: &str) -> String {
    format!("{}_{}.", alias.len(), alias)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRegion {
    pub min: [f32; 3],
    pub max: [f32; 3],
    #[serde(default)]
    pub always_loaded: BTreeSet<String>,
}

impl WorldRegion {
    /// Adjacent windows do not double-claim an actor on the boundary.
    pub(crate) fn contains(&self, point: [f32; 3]) -> bool {
        (0..3).all(|i| point[i] >= self.min[i] && point[i] < self.max[i])
    }

    /// Keep an entire actor (including its alternate visuals, live layers,
    /// socket parts and morphs) when its authored pivot lies in the window.
    pub fn select(&self, scene: Scene) -> Result<(Cast, VoxletWorldBundle), String> {
        let mut cast = scene.stage.cast;
        let mut world = scene.world;
        let prefixes = self.filter_actors(&mut cast, &mut world)?;
        Self::filter_assets(&mut world, &prefixes)?;
        Ok((cast, world))
    }

    /// Called only on a previously verified, immutable archive. Cast-only
    /// particle worlds can page individual clip and surface chunks directly.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn refocus(
        &self,
        source: &super::Archive,
    ) -> Result<(Cast, VoxletWorldBundle), String> {
        let limits = VoxletLimits::default();
        if let Ok(core) = voxlet_format::chunks::VxcCoreArchive::open(&source.bytes, &limits) {
            let m = core.decode_manifest().map_err(|e| e.to_string())?;
            let mut world = m.world;
            if world.cards.is_empty() && world.bricks.is_empty() {
                let mut cast = source.cast().clone();
                let prefixes = self.filter_actors(&mut cast, &mut world)?;
                let resident = |id: &str| prefixes.iter().any(|p| id.starts_with(p));
                for (i, rig) in world.rigs.iter_mut().enumerate() {
                    if resident(&rig.id) {
                        for j in 0..m.rig_clip_counts[i] {
                            rig.clips.push(
                                core.decode_rig_clip(i as u32, j)
                                    .map_err(|e| e.to_string())?,
                            );
                        }
                    }
                }
                for (i, asset) in m.surfels.iter().enumerate() {
                    if resident(&asset.id) {
                        world.surfels.push(
                            core.decode_surfel_up_to_lod(i as u32, u32::MAX)
                                .map_err(|e| e.to_string())?,
                        );
                    }
                }
                Self::filter_assets(&mut world, &prefixes)?;
                return Ok((cast, world));
            }
        }
        // Extensions (including global morph indices and staging) must be
        // interpreted as a whole before deriving a smaller resident bundle.
        self.select(source.decode()?)
    }

    fn filter_actors(
        &self,
        cast: &mut Cast,
        world: &mut VoxletWorldBundle,
    ) -> Result<Vec<String>, String> {
        if !(0..3).all(|i| {
            self.min[i].is_finite() && self.max[i].is_finite() && self.min[i] < self.max[i]
        }) {
            return Err("expected finite region bounds with min < max".into());
        }
        if let Some(id) = self
            .always_loaded
            .iter()
            .find(|id| !cast.actors.contains_key(*id))
        {
            return Err(format!("unknown always_loaded actor {id}"));
        }
        let backdrop = world
            .environment
            .staging
            .as_ref()
            .and_then(|s| s.backdrop.as_ref());
        let resident = |id: &String, a: &super::Instance| {
            self.contains(a.position)
                || self.always_loaded.contains(id)
                || backdrop.is_some_and(|b| b.actor == *id)
        };
        let links = &world.environment.interactions;
        if links.is_empty() {
            cast.actors.retain(|id, a| resident(id, a));
        } else {
            // A follower's authored root may be outside the region while its
            // visible root is attached to an actor inside it. Page connected
            // actors together, keeping all of each receiver's sensor inputs.
            let mut adjacent = std::collections::BTreeMap::<&str, Vec<&str>>::new();
            for (a, b) in links
                .follows
                .iter()
                .map(|f| (&f.source.actor, &f.target.actor))
                .chain(links.contacts.iter().flat_map(|c| {
                    [
                        (&c.source.actor, &c.response.actor),
                        (&c.target.actor, &c.response.actor),
                    ]
                }))
            {
                adjacent.entry(a).or_default().push(b);
                adjacent.entry(b).or_default().push(a);
            }
            let mut queue: Vec<_> = cast
                .actors
                .iter()
                .filter(|(id, a)| resident(id, a))
                .map(|(id, _)| id.as_str())
                .collect();
            let mut keep = BTreeSet::new();
            while let Some(id) = queue.pop() {
                if keep.insert(id.to_owned()) {
                    queue.extend(adjacent.remove(id).into_iter().flatten());
                }
            }
            cast.actors.retain(|id, _| keep.contains(id));
            world
                .environment
                .interactions
                .retain(|id| keep.contains(id));
            if let Some(env) = &mut cast.environment {
                env.interactions.retain(|id| keep.contains(id));
            }
        }
        // An off-window occupant still reserves its site in the full cast.
        cast.sites
            .retain(|_, site| cast.actors.contains_key(&site.actor));
        world.actors.retain(|a| cast.actors.contains_key(&a.id));
        if let Some(staging) = &mut world.environment.staging {
            staging
                .surfaces
                .retain(|s| cast.actors.contains_key(&s.actor));
        }

        let aliases: BTreeSet<_> = cast.actors.values().map(|a| a.asset.as_str()).collect();
        cast.assets.retain(|id, _| aliases.contains(id.as_str()));
        Ok(aliases.into_iter().map(namespace).collect())
    }

    fn filter_assets(world: &mut VoxletWorldBundle, prefixes: &[String]) -> Result<(), String> {
        let resident = |id: &str| prefixes.iter().any(|p| id.starts_with(p));
        world.cards.retain(|a| resident(&a.id));
        world.rigs.retain(|a| resident(&a.id));
        world.surfel_bindings.retain(|b| resident(&b.rig_id));
        let mut remap = Vec::with_capacity(world.surfels.len());
        let mut index = 0usize;
        world.surfels.retain(|s| {
            let keep = resident(&s.id);
            remap.push(keep.then_some(index));
            index += usize::from(keep);
            keep
        });
        // The compiler rebases local morph targets to absolute surface slots.
        // Unloading an earlier alias shifts those slots in the resident view.
        for ext in world.rigs.iter_mut().filter_map(|r| r.extensions.as_mut()) {
            for driver in &mut ext.drivers {
                if let RigDriverTarget::MorphWeight { surfel_index, .. } = &mut driver.target {
                    let remapped = remap
                        .get(usize::from(*surfel_index))
                        .copied()
                        .flatten()
                        .ok_or("unloaded morph target")?;
                    *surfel_index = u16::try_from(remapped).map_err(|e| e.to_string())?;
                }
            }
        }
        let report = voxlet_compiler::validate_world_bundle(world, &VoxletLimits::default());
        if !report.is_valid() {
            return Err(report.errors.join(", "));
        }
        Ok(())
    }
}
