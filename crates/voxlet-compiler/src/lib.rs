pub mod csg;
pub mod entity;
pub mod importers;
pub mod media;
pub mod pack;
pub mod pipelines;
pub mod recipe;
pub mod spatial;
pub mod validator;

// Stable facade aliases preserving direct module paths.
pub use pipelines::mesh as mesh_baker;
pub use pipelines::sprite as sprite_dissector;

pub use csg::{BrickBuilder, RiverEmbankmentSpec, WorldVoxelCanvas};
pub use entity::{
    compile_entity_manifest, load_entity_manifest, scaffold_entity_manifest,
    CompiledRepresentation, EntityBuildReport, EntityManifest, EntityRepresentationSpec,
    ENTITY_SCHEMA_VERSION,
};
pub use importers::{
    encode_magicavoxel_vox, encode_pixel_card_png, import_png_as_pixel_card,
    import_png_as_rgba_card, parse_magicavoxel_vox, slice_rgba_spritesheet, ImportError,
};
pub use pack::{
    compile_asset_pack_from_dir, load_asset_pack, AssetPackManifest, BrickManifestEntry,
    CardManifestEntry, CompileError, PaletteManifestSpec, PaletteSlotEntry,
};
pub use pipelines::mesh::{
    bake_animated_glb_to_surfel, bake_mesh_assets, bake_mesh_file_to_outputs,
    bake_mesh_file_with_anim_options,
    bake_mesh_to_sparse_brick, bake_mesh_to_surfel, load_glb_bytes, load_mesh_file,
    load_obj_mesh, AlphaMode, BakeAnimMode, BakeAnimOptions, BakeMeshReport, BakedTriangle,
    LoadedMesh, MeshRepresentation,
};
pub use pipelines::pixelize::{
    convert_glb_bytes_to_surfel_vxc, convert_glb_bytes_to_surfel_vxc_with_options,
    convert_glb_bytes_to_vxc, convert_glb_bytes_to_vxc_with_representation,
    convert_image_bytes_to_vxc, expand_outlines_contrast_aware, oklab_to_srgb, pixelize_rgba_image,
    quantize_rgba_oklab, srgb_to_oklab, ImageConvertOptions, ImageConvertReport, MeshConvertReport,
    PixelDownscaleMode, PixelizeConfig,
};
pub use pipelines::sprite::{
    auto_depth_layers_from_image, craft_pixel_grid_to_pack, craft_pixel_grid_to_vxc,
    depth_map_layers_from_image, detect_seamless_loop_range, dissect_actions_to_pack,
    dissect_dir_to_pack, dissect_layers_to_pack, dissect_single_video_to_pack,
    dissect_sprite_stack_to_pack, dissect_spritesheet_to_pack, dissect_video_to_pack,
    export_layer_normal_maps, extract_video_frames_with_ffmpeg, generate_sprite_normal_map,
    load_pixel_grid_recipe, parse_clip_specs, parse_hex_rgba, parse_sprite_manifest,
    parse_video_action_spec, remove_background_floodfill, render_pixel_grid_frames,
    run_depth_sidecar, run_matting_sidecar, subsample_frames, tight_alpha_bbox,
    DissectActionsOptions, DissectClipSpec, DissectSpriteOptions, DissectSpriteReport,
    DissectVideoOptions, FrameRect, LayerSpec, LoopRangeSelection, ParsedSpriteManifest,
    PixelGridClip, PixelGridRecipe, SpriteActionInput, SpriteAlignMode, SpriteManifestLayout,
    VideoActionInput,
};
pub use pipelines::{
    parse_align_mode, run_registered_media_pipeline, run_registered_pipeline, MediaPipelineContext,
    PipelineArtifact, PipelineJobContext, PipelineJobOutput, PipelineSpec, PIPELINE_REGISTRY,
};
pub use recipe::{
    compile_recipe, compile_recipe_with_packs, compile_scene_file, CsgRecipeOp, SceneRecipeSpec,
};
pub use spatial::{
    estimate_actor_aabb, inspect_world_bundle, resolve_recipe_spatial_rules, ActorPlacementSpec,
    AutoFrameCameraRule, SpatialPlacementRule,
};
pub use validator::{
    validate_asset_pack, validate_world_bundle, validate_world_spatial, ValidationReport,
};

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{
        AssetPackMeta, CardFacing, MaterialKind, MaterialPalette, MaterialSlot, PixelCardAsset,
        VoxletAssetPack, VoxletLimits,
    };

    #[test]
    fn magicavoxel_vox_and_png_card_and_vxpack_roundtrip_cleanly() {
        let mut pal = MaterialPalette::default();
        pal.set_slot(
            7,
            MaterialSlot {
                albedo_rgba: [182, 64, 48, 255],
                night_rgba: [120, 40, 36, 255],
                emissive: 15,
                roughness: 190,
                wind_weight: 220,
                kind: MaterialKind::ClothBanner,
            },
        );

        let mut bb = BrickBuilder::new(4, 3, 5);
        bb.fill_box([1, 0, 1], [2, 2, 4], 7);
        let brick = bb.into_single_frame_asset("test_pillar", [0.5, 0.5, 0.0]);

        let vox_bytes = encode_magicavoxel_vox(&brick, Some(&pal));
        let parsed_brick =
            parse_magicavoxel_vox(&vox_bytes, "test_pillar", [0.5, 0.5, 0.0], None).unwrap();
        assert_eq!(parsed_brick.dims, [4, 3, 5]);
        assert_eq!(parsed_brick.frames[0].voxels, brick.frames[0].voxels);

        let card = PixelCardAsset {
            id: "test_flag".into(),
            width: 3,
            height: 2,
            pivot_uv: [0.5, 1.0],
            facing: CardFacing::HangingBanner,
            frames: vec![vec![0, 7, 7, 0, 7, 0]],
            rgba_frames: Vec::new(),
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        };
        let png_bytes = encode_pixel_card_png(&card, &pal).unwrap();
        let parsed_card = import_png_as_pixel_card(
            &png_bytes,
            "test_flag",
            [0.5, 1.0],
            CardFacing::HangingBanner,
            &pal,
        )
        .unwrap();
        assert_eq!(parsed_card.frames[0], card.frames[0]);

        let pack = VoxletAssetPack {
            meta: AssetPackMeta {
                id: "unit-test-pack".into(),
                name: "Unit Test Pack".into(),
                version: "0.1.0".into(),
                author: "Voxlet".into(),
                license: "MIT".into(),
                description: String::new(),
                tags: vec![],
            },
            palette: Some(pal),
            bricks: vec![parsed_brick],
            cards: vec![parsed_card],
            rigs: vec![],
            surfels: vec![],
            surfel_bindings: vec![],
        };
        let limits = VoxletLimits::default();
        assert!(validate_asset_pack(&pack, &limits).is_valid());

        let encoded = pack.encode_vxpack().unwrap();
        let decoded = VoxletAssetPack::decode_vxpack(&encoded, &limits).unwrap();
        assert_eq!(decoded.meta.id, "unit-test-pack");
        assert_eq!(decoded.bricks.len(), 1);
        assert_eq!(decoded.cards.len(), 1);
    }

    #[test]
    fn multi_frame_true_color_pack_auto_encodes_indexed_delta_and_respects_opt_out() {
        use image::{Rgba, RgbaImage};
        use std::fs;

        let tmp = std::env::temp_dir().join(format!(
            "voxlet-auto-indexed-delta-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("cards")).unwrap();

        let mut frame_rels = Vec::new();
        for i in 0..6u8 {
            let mut img = RgbaImage::from_pixel(16, 16, Rgba([0, 0, 0, 0]));
            for y in 2..14 {
                for x in 3..13 {
                    img.put_pixel(x, y, Rgba([40 + i * 10, 120, 220, 255]));
                }
            }
            let rel = format!("cards/f{i:02}.png");
            img.save(tmp.join(&rel)).unwrap();
            frame_rels.push(rel);
        }

        let manifest = AssetPackManifest {
            meta: AssetPackMeta {
                id: "delta-auto".into(),
                name: "Delta Auto".into(),
                version: "1.0.0".into(),
                author: "test".into(),
                license: "MIT".into(),
                description: String::new(),
                tags: vec![],
            },
            palette: None,
            bricks: vec![],
            cards: vec![
                CardManifestEntry {
                    id: "auto_card".into(),
                    file: frame_rels[0].clone(),
                    frames: frame_rels.clone(),
                    pivot_uv: [0.5, 0.0],
                    facing: CardFacing::CameraBillboardYaw,
                    true_color: true,
                    indexed_delta: None,
                },
                CardManifestEntry {
                    id: "raw_card".into(),
                    file: frame_rels[0].clone(),
                    frames: frame_rels,
                    pivot_uv: [0.5, 0.0],
                    facing: CardFacing::CameraBillboardYaw,
                    true_color: true,
                    indexed_delta: Some(false),
                },
            ],
            rigs: vec![],
        };

        let pack = compile_asset_pack_from_dir(&manifest, &tmp).unwrap();
        let limits = VoxletLimits::default();
        assert!(validate_asset_pack(&pack, &limits).is_valid());

        assert!(pack.cards[0].is_indexed_palette());
        assert_eq!(pack.cards[0].codec_name(), "indexed-delta-256");
        assert_eq!(pack.cards[0].frame_count(), 6);
        assert!(pack.cards[0].rgba_frames.is_empty());

        assert!(!pack.cards[1].is_indexed_palette());
        assert_eq!(pack.cards[1].codec_name(), "rgba8");
        assert_eq!(pack.cards[1].frame_count(), 6);
        assert_eq!(pack.cards[1].rgba_frames.len(), 6);

        let _ = fs::remove_dir_all(&tmp);
    }
}
