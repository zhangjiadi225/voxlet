//! Direct oriented points share the mesh importer's within-tier order and codec.
//! Never prune authored strokes. The permutation is also applied to the source addresses.
use super::{arrange_tiers, pack_surfel_asset, CandidateSurfel};
use crate::pipelines::mesh::types::srgb_to_linear;
use glam::{Mat4, Vec3};
use voxlet_format::{SurfelAsset, SurfelLodLevel, UnpackedSurfel, UnpackedSurfelSkin};

pub(crate) struct OrientedSkin {
    pub palette: Vec<u16>,
    pub inverse_bind: Vec<Mat4>,
    pub influences: Vec<UnpackedSurfelSkin>,
}

pub(crate) fn pack_oriented(
    id: String,
    points: &[UnpackedSurfel],
    ranks: &[u8],
    spacing: f32,
    area: f32,
    double_sided: bool,
    skin: Option<&OrientedSkin>,
) -> (SurfelAsset, Vec<usize>) {
    let mut ordered: Vec<_> = points
        .iter()
        .map(|p| CandidateSurfel {
            rest_pos: Vec3::from(p.pos),
            bind_pos: Vec3::from(p.pos),
            rest_norm: Vec3::from(p.normal),
            bind_norm: Vec3::from(p.normal),
            base_lin: p.rgb.map(|v| srgb_to_linear(f32::from(v) / 255.)),
            metallic: p.metallic,
            roughness: p.roughness,
            emissive: p.emissive,
            skin_joints: [0; 4],
            skin_weights: [1., 0., 0., 0.],
            radius: p.radius,
            sharp_edge_dist: f32::INFINITY,
            target_spacing: spacing,
            is_unlit: false,
            toggle_group: 0,
        })
        .collect();
    if let Some(skin) = skin {
        debug_assert_eq!(skin.influences.len(), ordered.len());
        for (point, influence) in ordered.iter_mut().zip(&skin.influences) {
            point.skin_joints = influence.joints;
            point.skin_weights = influence.weights;
        }
    }
    // A global spatial hash can discard all representatives of a small feature.
    // Subsample each parametric grid in its own coordinates instead. A level
    // halves the density, so the covering radius grows by sqrt(2) per level.
    let n = ordered.len();
    let depth = n.div_ceil(4_000).next_power_of_two().ilog2() as u8;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(ranks[i].min(depth)));
    let mut levels = vec![];
    let mut counts = vec![];
    for rank in 0..=depth {
        let count = order.partition_point(|&i| ranks[i] >= rank);
        if count == 0 || counts.last() == Some(&count) {
            continue;
        }
        counts.push(count);
        levels.push(SurfelLodLevel {
            count: count as u32,
            radius_multiplier: ((1u32 << rank) as f32).sqrt(),
        });
    }
    counts.reverse();
    levels.reverse();
    arrange_tiers(&mut ordered, &mut order, &counts);
    (
        pack_surfel_asset(
            id,
            &ordered,
            area,
            levels,
            skin.map(|s| s.palette.clone()),
            skin.map(|s| s.inverse_bind.as_slice()),
            false,
            double_sided,
            false,
        ),
        order,
    )
}
