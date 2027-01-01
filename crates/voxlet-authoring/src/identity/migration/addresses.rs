use super::Target;
use crate::playback::Particle;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Compilation, Document, Representation, SourceMap};

pub(super) fn patch(p: &Particle) -> &str {
    match p {
        Particle::Point { patch, .. } | Particle::Sample { patch, .. } => patch,
    }
}

/// Exact source address within a patch. Normalize signed zero as in marker lookup.
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Key<'a> {
    Point(&'a str),
    Sample(u32, [u32; 2]),
}

impl<'a> Key<'a> {
    fn sample(section: u32, uv: [f32; 2]) -> Self {
        Self::Sample(section, uv.map(|x| if x == 0. { 0 } else { x.to_bits() }))
    }

    pub fn of(p: &'a Particle) -> Self {
        match p {
            Particle::Point { point_id, .. } => Self::Point(point_id),
            Particle::Sample { section, uv, .. } => Self::sample(*section, *uv),
        }
    }
}

pub(super) struct Index<'a> {
    pub named: bool,
    pub keys: BTreeSet<Key<'a>>,
}

pub(super) struct Snapshot<'a> {
    pub doc: &'a Document,
    pub revision: &'a str,
    pub index: BTreeMap<&'a str, Index<'a>>,
}

impl<'a> Snapshot<'a> {
    pub fn new(
        doc: &'a Document,
        build: &'a Compilation,
        target: &Target<'_>,
    ) -> Result<Self, String> {
        let Some(Representation::Surface(model)) = doc.representations.get(target.surface) else {
            return Err("migration requires a surface representation".into());
        };
        let node = model
            .nodes
            .get(target.part)
            .ok_or("unknown migration part")?;
        let product = build
            .product(target.surface)
            .ok_or("missing migration product")?;
        let SourceMap::Surface { parts } = &product.locations else {
            return Err("missing surface address map".into());
        };
        let map = parts.get(target.part).ok_or("missing compiled part")?;
        let mut index = BTreeMap::new();
        for name in &map.patches {
            if !target.patches.contains(name.as_str()) {
                continue;
            }
            let named = map.point_ids.contains_key(name);
            let mut keys = BTreeSet::new();
            // Inactive socket options have no compiled draw, but named source
            // points still have the same lookup semantics as the identity query.
            if named && map.surfel_id.is_none() {
                let patch = &node.patches[name];
                for id in &map.point_ids[name] {
                    if patch.point(id)?.1 {
                        keys.insert(Key::Point(id));
                    }
                }
            }
            index.insert(name.as_str(), Index { named, keys });
        }
        // Never compare the two draw arrays by index. Density and LOD can
        // reorder even a patch whose own point set hasn't changed.
        for address in &map.points {
            let name = map
                .patches
                .get(address.patch as usize)
                .ok_or("unknown compiled patch")?;
            let Some(entries) = index.get_mut(name.as_str()) else {
                continue;
            };
            let key = if entries.named {
                Key::Point(map.point_id(address).ok_or("missing compiled point name")?)
            } else {
                Key::sample(address.section, address.uv)
            };
            if !entries.keys.insert(key) {
                return Err(format!("{name}: ambiguous compiled particle address"));
            }
        }
        Ok(Self {
            doc,
            revision: build.revision(),
            index,
        })
    }
}
