//! Resolve the reordered source addresses once, independently of the pose.
use super::{Group, Worlds};
use crate::playback::{live_marker, Marker, Particle};
use glam::Vec3;
use std::{
    borrow::Borrow,
    collections::{BTreeMap, BTreeSet},
};
use voxlet_compiler::{
    entity::{Product, SourceMap},
    pipelines::surface::PartMap,
};
use voxlet_format::RigTemplate;

pub(super) struct Part<'a> {
    pub name: String,
    pub bone: usize,
    pub inactive: bool,
    pub surface: Option<&'a PartMap>,
    pub pins: Vec<(String, Pin)>,
    pub position_targets: Vec<usize>,
}

pub(super) enum Pin {
    Joint(Vec3),
    Particle(usize),
    Missing,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Key<'a> {
    Named(u32, &'a str),
    Sample(u32, u32, [u32; 2]),
}

impl<'a> Key<'a> {
    fn sample(patch: u32, section: u32, uv: [f32; 2]) -> Result<Self, String> {
        if !uv.iter().all(|x| x.is_finite()) {
            return Err("non-finite particle UV".into());
        }
        // Match the ordinary equality used by playback, including signed zero.
        let bits = uv.map(|x| if x == 0. { 0 } else { x.to_bits() });
        Ok(Self::Sample(patch, section, bits))
    }

    fn requested(map: &PartMap, particle: &'a Particle) -> Result<Self, String> {
        let patch = match particle {
            Particle::Point { patch, .. } | Particle::Sample { patch, .. } => patch,
        };
        let index = map
            .patches
            .iter()
            .position(|p| p == patch)
            .ok_or_else(|| format!("unknown coordination particle patch {patch}"))?
            as u32;
        match particle {
            Particle::Point { point_id, .. } if map.point_ids.contains_key(patch) => {
                Ok(Self::Named(index, point_id))
            }
            Particle::Sample { section, uv, .. } if !map.point_ids.contains_key(patch) => {
                Self::sample(index, *section, *uv)
            }
            _ => Err(format!(
                "{patch}: use point IDs for raw points and section/UV for generated patches"
            )),
        }
    }
}

/// A query-local union of selected addresses. Only the immutable source
/// lookup is shared across cameras. Visibility, morphs and skinning stay local.
pub(in crate::shape_math::coordination) struct Addresses<'a> {
    parts: BTreeMap<(&'a str, &'a str), PartAddresses<'a>>,
}

struct PartAddresses<'a> {
    map: &'a PartMap,
    wanted: BTreeMap<Key<'a>, (&'a str, Option<usize>)>,
}

impl<'a> PartAddresses<'a> {
    fn scan(&mut self, worlds: &mut Worlds) -> Result<(), String> {
        // Keep scanning after the last match to detect ambiguous addresses.
        let map: &'a PartMap = self.map;
        worlds.charge_addresses(map.points.len())?;
        for (index, address) in map.points.iter().enumerate() {
            let patch = map
                .patches
                .get(address.patch as usize)
                .ok_or("invalid compiled patch")?;
            let key = if let Some(names) = map.point_ids.get(patch) {
                let id = names
                    .get(address.section as usize)
                    .ok_or("invalid compiled point ID")?;
                Key::Named(address.patch, id)
            } else {
                Key::sample(address.patch, address.section, address.uv)?
            };
            if let Some((name, hit)) = self.wanted.get_mut(&key) {
                if hit.replace(index).is_some() {
                    return Err(format!("{name}: ambiguous compiled particle"));
                }
            }
        }
        Ok(())
    }
}

impl<'a> Addresses<'a> {
    pub(in crate::shape_math::coordination) fn new<P: Borrow<Product>>(
        groups: &'a BTreeMap<String, Group>,
        products: &'a BTreeMap<String, P>,
        worlds: &mut Worlds,
    ) -> Result<Self, String> {
        Self::collect(
            groups.values(),
            |rep| products.get(rep).map(Borrow::borrow),
            worlds,
        )
    }

    pub(super) fn collect(
        groups: impl IntoIterator<Item = &'a Group>,
        product: impl Fn(&str) -> Option<&'a Product>,
        worlds: &mut Worlds,
    ) -> Result<Self, String> {
        let mut result = Self {
            parts: BTreeMap::new(),
        };
        for group in groups {
            let source = product(&group.rep).ok_or("missing product")?;
            let SourceMap::Surface { parts } = &source.locations else {
                continue;
            };
            for (name, marker) in &group.markers {
                let Some(particle) = &marker.particle else {
                    continue;
                };
                let map = parts
                    .get(&marker.part)
                    .ok_or_else(|| format!("missing surface part {}", marker.part))?;
                let key = Key::requested(map, particle)?;
                let table = result
                    .parts
                    .entry((&group.rep, &marker.part))
                    .or_insert_with(|| PartAddresses {
                        map,
                        wanted: BTreeMap::new(),
                    });
                table.wanted.entry(key).or_insert((name, None));
            }
        }
        for part in result.parts.values_mut() {
            part.scan(worlds)?;
        }
        Ok(result)
    }

    fn pin(&self, rep: &str, marker: &Marker, map: &PartMap) -> Result<Pin, String> {
        if let Some(particle) = &marker.particle {
            let key = Key::requested(map, particle)?;
            let &(_, hit) = self
                .parts
                .get(&(rep, marker.part.as_str()))
                .filter(|table| std::ptr::eq(table.map, map))
                .and_then(|table| table.wanted.get(&key))
                .ok_or("particle not indexed for this source")?;
            return Ok(hit.map_or(Pin::Missing, Pin::Particle));
        }
        let local = match &marker.anchor {
            Some(id) => *map
                .anchors
                .get(id)
                .ok_or_else(|| format!("missing anchor {}/{id}", marker.part))?,
            None => [0.; 3],
        };
        Ok(Pin::Joint(Vec3::from(local)))
    }
}

pub(super) fn bind<'a>(
    group: &Group,
    product: &'a Product,
    rig: &RigTemplate,
    worlds: &mut Worlds,
    addresses: &Addresses<'_>,
    inactive: &BTreeSet<String>,
) -> Result<Vec<Part<'a>>, String> {
    let mut grouped = BTreeMap::<_, Vec<_>>::new();
    for (name, marker) in &group.markers {
        if marker.particle.is_some() && marker.anchor.is_some() {
            return Err(format!("{name}: a particle excludes an anchor"));
        }
        grouped
            .entry(marker.part.as_str())
            .or_default()
            .push((name, marker));
    }
    let mut result = Vec::with_capacity(grouped.len());
    for (part, markers) in grouped {
        let bone = rig
            .bones
            .iter()
            .position(|b| b.id == part)
            .ok_or_else(|| format!("missing coordination bone {part}"))?;
        let (surface, pins) = match &product.locations {
            SourceMap::Surface { parts } => {
                let map = parts
                    .get(part)
                    .ok_or_else(|| format!("missing surface part {part}"))?;
                let mut pins = Vec::with_capacity(markers.len());
                for (name, marker) in markers {
                    pins.push((name.clone(), addresses.pin(&group.rep, marker, map)?));
                }
                (Some(map), pins)
            }
            SourceMap::LiveLayers { canvas, .. } => {
                let mut pins = Vec::with_capacity(markers.len());
                for (name, marker) in markers {
                    if marker.particle.is_some() {
                        return Err(format!("{name}: particle requires a surface"));
                    }
                    let (_, offset) = live_marker(
                        &product.bundle.rigs,
                        &rig.id,
                        *canvas,
                        part,
                        marker.anchor.as_deref(),
                    )?;
                    pins.push((name.clone(), Pin::Joint(offset)));
                }
                (None, pins)
            }
            SourceMap::Pixels { .. } => return Err("baked pixels have no live pose".into()),
        };
        // Only targets that actually displace a watched center can introduce
        // a discontinuity here. A joint or radius-only edit stays unaffected.
        let mut position_targets = Vec::new();
        let table = surface
            .and_then(|s| s.surfel_id.as_ref())
            .and_then(|id| product.bundle.surfels.iter().find(|asset| &asset.id == id))
            .and_then(|asset| asset.morph_table.as_ref());
        if let Some(table) = table {
            let selected = pins
                .iter()
                .filter_map(|(_, p)| match p {
                    Pin::Particle(i) => Some(*i),
                    _ => None,
                })
                .collect::<Vec<_>>();
            worlds.charge_addresses(selected.len().saturating_mul(table.targets.len()))?;
            for (index, target) in table.targets.iter().enumerate() {
                if selected.iter().any(|point| {
                    target
                        .deltas
                        .binary_search_by_key(point, |d| d.point_index as usize)
                        .is_ok_and(|i| target.deltas[i].pos_delta != [0.; 3])
                }) {
                    position_targets.push(index);
                }
            }
        }
        result.push(Part {
            position_targets,
            name: part.to_owned(),
            bone,
            inactive: inactive.contains(part),
            surface,
            pins,
        });
    }
    Ok(result)
}
