use super::Table;
use crate::playback::Particle;
use std::{
    borrow::Borrow,
    collections::{BTreeMap, BTreeSet},
};
use voxlet_compiler::{
    entity::{Change, Edit, Product, SourceMap},
    pipelines::surface::{Effect, Material, Node, Region, Stroke},
};

pub(super) fn materials<P: Borrow<Product>>(
    node: &Node,
    particles: &[Particle],
    part: &str,
    load: impl FnOnce() -> Result<P, String>,
) -> Result<Vec<Material>, String> {
    // Named points are source records. Procedural samples also need proof
    // that the exact section/UV exists, once, at the active sampling density.
    let product = particles
        .iter()
        .any(|p| matches!(p, Particle::Sample { .. }))
        .then(load)
        .transpose()?;
    particles
        .iter()
        .map(|particle| match particle {
            Particle::Point { patch, point_id } => {
                let (_, visible, material) = node
                    .patches
                    .get(patch)
                    .ok_or("missing point patch")?
                    .point(point_id)?;
                visible
                    .then_some(material)
                    .ok_or_else(|| "erased source point".into())
            }
            Particle::Sample { patch, section, uv } => {
                let product: &Product = product.as_ref().ok_or("missing surface product")?.borrow();
                let SourceMap::Surface { parts } = &product.locations else {
                    return Err("missing surface addresses".into());
                };
                particle.resolve(parts.get(part).ok_or("missing surface part")?)?;
                node.patches
                    .get(patch)
                    .ok_or("missing sample patch")?
                    .sample_material(*section, *uv)
            }
        })
        .collect()
}

pub(super) fn paint(
    t: &Table,
    particles: &[Particle],
    materials: &[Material],
    rgb: [u8; 3],
) -> Vec<Edit> {
    // Batch named points only when the non-color material channels agree.
    let mut named = BTreeMap::new();
    let mut ops = Vec::new();
    let mut append = |patch: &str, region, material| {
        let id = format!("identity_{}_{}", t.revision, ops.len());
        ops.push(Edit {
            part: t.part.clone(),
            change: Change::Draw {
                patch: patch.into(),
                stroke: Stroke {
                    id,
                    region,
                    effect: Effect::Paint { material },
                },
            },
        });
    };
    for (particle, &current) in particles.iter().zip(materials) {
        if current.rgb == rgb {
            continue;
        }
        let material = Material { rgb, ..current };
        match particle {
            Particle::Point { patch, point_id } => {
                let channels =
                    [current.metallic, current.roughness, current.emissive].map(f32::to_bits);
                let (_, ids) = named
                    .entry((patch, channels))
                    .or_insert_with(|| (material, BTreeSet::new()));
                ids.insert(point_id.clone());
            }
            Particle::Sample {
                patch,
                section,
                uv: [u, v],
            } => {
                append(
                    patch,
                    Region::Band {
                        section: *section,
                        u: [*u; 2],
                        v: [*v; 2],
                    },
                    material,
                );
            }
        }
    }
    for ((patch, _), (material, ids)) in named {
        append(patch, Region::Points { ids }, material);
    }
    ops
}
