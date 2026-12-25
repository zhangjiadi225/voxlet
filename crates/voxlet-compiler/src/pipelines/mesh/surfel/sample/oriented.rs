//! Direct oriented points share the mesh importer's deterministic prefix order and codec.
//! Never prune authored strokes. The permutation is also applied to the source addresses.
use super::{order_progressive_lod, pack_surfel_asset, CandidateSurfel};
use crate::pipelines::mesh::types::srgb_to_linear;
use glam::Vec3;
use voxlet_format::{SurfelAsset, SurfelLodLevel, UnpackedSurfel};

pub(crate) fn pack_oriented(
    id: String,
    points: &[UnpackedSurfel],
    spacing: f32,
    area: f32,
    double_sided: bool,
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
    let (order, tiers) = order_progressive_lod(&mut ordered, spacing);
    // Area per remaining sample grows inversely with the prefix length.
    // Authored full-detail radii stay exact. Coverage is measured separately after packing.
    let levels = tiers
        .into_iter()
        .map(|n| SurfelLodLevel {
            count: n as u32,
            radius_multiplier: (ordered.len() as f32 / n as f32).sqrt(),
        })
        .collect();
    (
        pack_surfel_asset(
            id,
            &ordered,
            area,
            levels,
            None,
            None,
            false,
            double_sided,
            false,
        ),
        order,
    )
}
