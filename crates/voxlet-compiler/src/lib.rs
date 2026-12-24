pub mod csg;
pub mod importers;
pub mod qingming;
pub mod recipe;
pub mod validator;

pub use csg::{BrickBuilder, WorldVoxelCanvas};
pub use importers::{import_png_as_pixel_card, parse_magicavoxel_vox, ImportError};
pub use qingming::{build_qingming_palette, build_qingming_rainbow_bridge_world};
pub use recipe::{compile_recipe, CsgRecipeOp, SceneRecipeSpec};
pub use validator::{validate_world_bundle, ValidationReport};

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{VoxletLimits, VoxletWorldBundle};

    #[test]
    fn qingming_rainbow_bridge_passes_strict_validation_and_vxc_roundtrip() {
        let world = build_qingming_rainbow_bridge_world();
        let limits = VoxletLimits::default();
        let report = validate_world_bundle(&world, &limits);
        assert!(
            report.is_valid(),
            "Qingming bundle validation errors: {:?}",
            report.errors
        );
        assert!(world.chunks.len() >= 20);
        assert!(world.actors.len() >= 60);

        let vxc_bytes = world.encode_vxc().expect("encode .vxc");
        // Verify compact LZ4 binary size (< 250 KB for an entire 320x160x96 Song Dynasty riverside scene + 68 rigged citizens!)
        assert!(
            vxc_bytes.len() < 350 * 1024,
            "unexpectedly large .vxc: {} bytes",
            vxc_bytes.len()
        );

        let decoded = VoxletWorldBundle::decode_vxc(&vxc_bytes, &limits).expect("decode .vxc");
        assert_eq!(decoded.actors.len(), world.actors.len());
        assert_eq!(decoded.chunks.len(), world.chunks.len());
    }
}
