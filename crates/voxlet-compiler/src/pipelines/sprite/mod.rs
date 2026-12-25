//! Automated 2D Spritesheet & 2.5D Layered Image Dissector.
//!
//! Submodules:
//! - [`types`]       — Option structs, manifest layout enums, and report metadata.
//! - [`manifest`]    — Community spritesheet manifest parsing (`aboutme-pets`, `sprite-gen`) & subsampling.
//! - [`chroma`]      — BFS chroma-keying, soft-alpha unmixing, dot cleanup, auto-slice & frame alignment.
//! - [`pack_writer`] — Asset Pack + showcase stage `scene.json` writer.
//! - [`dissect`]     — High-level entrypoints (`spritesheet`, `actions`, `dir`).
//! - [`layers`]      — 2.5D depth-ordered cutout layer dissector.
//! - [`normal_map`]  — Clean-room Sobel/heightfield tangent-space normal-map generator.
//! - [`video`]       — Native 24 FPS `ffmpeg` video/GIF -> indexed-delta sprite pack dissector.
//! - [`pixel_grid`]  — Zero-image L0 declarative ASCII pixel-grid sprite compiler.

mod chroma;
mod dissect;
mod layers;
mod manifest;
mod normal_map;
mod pack_writer;
pub mod parts;
pub mod regions;
mod pixel_grid;
mod types;
mod video;

pub use chroma::{remove_background_floodfill, run_matting_sidecar, tight_alpha_bbox};
pub use dissect::{dissect_actions_to_pack, dissect_dir_to_pack, dissect_spritesheet_to_pack};
pub use layers::{
    auto_depth_layers_from_image, depth_map_layers_from_image, dissect_layers_to_pack,
    dissect_sprite_stack_to_pack, export_layer_normal_maps, run_depth_sidecar,
};
pub use manifest::{parse_clip_specs, parse_sprite_manifest, subsample_frames};
pub use normal_map::generate_sprite_normal_map;
pub use pixel_grid::{
    craft_pixel_grid_to_pack, craft_pixel_grid_to_vxc, load_pixel_grid_recipe, parse_hex_rgba,
    render_pixel_grid_frames, PixelGridClip, PixelGridRecipe,
};
pub use types::{
    DissectActionsOptions, DissectClipSpec, DissectSpriteOptions, DissectSpriteReport, FrameRect,
    LayerSpec, ParsedSpriteManifest, SpriteActionInput, SpriteAlignMode, SpriteManifestLayout,
};
pub use video::{
    detect_seamless_loop_range, dissect_single_video_to_pack, dissect_video_to_pack,
    extract_video_frames_with_ffmpeg, parse_video_action_spec, DissectVideoOptions,
    LoopRangeSelection, VideoActionInput,
};

#[cfg(test)]
mod tests {
    use super::chroma::normalize_frames_with_mode;
    use super::manifest::slice_manifest_frames;
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::fs;

    #[test]
    fn parses_aboutme_pets_manifest_and_preserves_jump_in_union_mode() {
        let json = br#"{
            "FrameWidth": 32,
            "FrameHeight": 32,
            "Columns": 4,
            "Rows": 1,
            "FrameCount": 4,
            "SampleFps": 12
        }"#;
        let parsed = parse_sprite_manifest(json, Some("jump")).unwrap();
        assert_eq!(parsed.fps, Some(12.0));
        assert_eq!(
            parsed.layout,
            SpriteManifestLayout::Grid {
                columns: 4,
                rows: 1,
                frame_count: 4,
                frame_width: Some(32),
                frame_height: Some(32),
            }
        );

        // Build 4-frame transparent sheet where frames 1 & 2 jump upward by 8 px.
        let mut sheet = RgbaImage::new(128, 32);
        let y_offsets = [18u32, 10, 10, 18];
        for (i, &yo) in y_offsets.iter().enumerate() {
            let x0 = i as u32 * 32 + 10;
            for y in yo..(yo + 10) {
                for x in x0..(x0 + 12) {
                    sheet.put_pixel(x, y, Rgba([40, 110, 220, 255]));
                }
            }
        }
        let frames = slice_manifest_frames(&sheet, &parsed);
        assert_eq!(frames.len(), 4);

        let (sub, sub_fps) = subsample_frames(frames.clone(), 12.0, 1, Some(2));
        assert_eq!(sub.len(), 2);
        assert!((sub_fps - 6.0).abs() < 1e-3);

        let (norm_union, _) =
            normalize_frames_with_mode(&frames, 32, SpriteAlignMode::Auto, true);
        let b0 = tight_alpha_bbox(&norm_union[0]).unwrap();
        let b1 = tight_alpha_bbox(&norm_union[1]).unwrap();
        assert!(
            b1.1 < b0.1,
            "Union mode must preserve upward jump offset (frame1 top {} < frame0 top {})",
            b1.1,
            b0.1
        );
    }

    #[test]
    fn parses_sprite_gen_frame_layout_rects() {
        let json = br#"{
            "fps": 8,
            "frame_layout": {
                "states": {
                    "idle": [
                        {"x": 0, "y": 0, "w": 16, "h": 16},
                        {"x": 16, "y": 0, "w": 16, "h": 16}
                    ]
                }
            }
        }"#;
        let parsed = parse_sprite_manifest(json, Some("idle")).unwrap();
        assert_eq!(parsed.fps, Some(8.0));
        assert_eq!(
            parsed.layout,
            SpriteManifestLayout::Rects(vec![
                FrameRect {
                    x: 0,
                    y: 0,
                    w: 16,
                    h: 16
                },
                FrameRect {
                    x: 16,
                    y: 0,
                    w: 16,
                    h: 16
                },
            ])
        );
    }

    #[test]
    fn dissects_from_dir_with_per_state_and_tour_clips() {
        let tmp = std::env::temp_dir().join("voxlet-dissect-dir-test");
        let _ = fs::remove_dir_all(&tmp);
        let in_dir = tmp.join("raw");
        let out_pack = tmp.join("pack");
        let out_scene = tmp.join("scene");
        fs::create_dir_all(&in_dir).unwrap();

        for (name, color) in [
            ("idle", Rgba([50, 90, 200, 255])),
            ("writing", Rgba([220, 120, 60, 255])),
        ] {
            let mut img = RgbaImage::new(32, 32);
            for y in 6..26 {
                for x in 8..24 {
                    img.put_pixel(x, y, color);
                }
            }
            img.save(in_dir.join(format!("{name}.png"))).unwrap();
        }

        let rep = dissect_dir_to_pack(
            &in_dir,
            Some(&["idle".to_string(), "writing".to_string()]),
            &out_pack,
            Some(&out_scene),
            &DissectSpriteOptions {
                id: "mini_pet".into(),
                target_height: 32,
                world_height_voxels: 24.0,
                fps: 2.0,
                ..DissectSpriteOptions::default()
            },
        )
        .unwrap();

        assert_eq!(rep.frame_count, 2);
        assert_eq!(rep.clip_ids, vec!["idle", "writing", "tour"]);
        assert!(out_pack.join("pack.json").is_file());
        assert!(out_scene.join("scene.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn chroma_unmix_restores_green_blended_edge_and_removes_stray_dot() {
        let mut img = RgbaImage::from_pixel(24, 24, Rgba([0, 255, 0, 255]));
        // Solid blue subject rectangle in center
        for y in 6..18 {
            for x in 6..18 {
                img.put_pixel(x, y, Rgba([40, 80, 200, 255]));
            }
        }
        // 1px soft-alpha green blend on dark anime outline [30, 30, 45] at alpha = 0.70 over [0, 255, 0]
        let obs_r = (0.70 * 30.0f32).round() as u8;
        let obs_g = (0.70 * 30.0f32 + 0.30 * 255.0f32).round() as u8;
        let obs_b = (0.70 * 45.0f32).round() as u8;
        img.put_pixel(5, 10, Rgba([obs_r, obs_g, obs_b, 255]));
        // Single isolated stray opaque dot far from subject
        img.put_pixel(2, 2, Rgba([40, 80, 200, 255]));

        let bg = remove_background_floodfill(&mut img, 40.0);
        assert_eq!(bg, Some([0, 255, 0]));
        assert_eq!(img.get_pixel(2, 2)[3], 0, "isolated dot must be removed");
        let edge = *img.get_pixel(5, 10);
        assert_eq!(edge[3], 255, "70% opaque blended outline edge must survive");
        assert!(
            edge[1] < 50 && edge[2] >= edge[1].saturating_sub(4),
            "unmixed edge must remove olive-green fringe and restore dark outline (got {:?})",
            edge
        );
    }

    #[test]
    fn normal_map_flat_is_neutral_and_edge_tilts() {
        let flat = RgbaImage::from_pixel(16, 16, Rgba([120, 140, 180, 255]));
        let flat_nm = generate_sprite_normal_map(&flat, 2.0);
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(*flat_nm.get_pixel(x, y), Rgba([128, 128, 255, 255]));
            }
        }

        let mut shape = RgbaImage::from_pixel(24, 24, Rgba([0, 0, 0, 0]));
        for y in 6..18 {
            for x in 6..18 {
                shape.put_pixel(x, y, Rgba([200, 200, 200, 255]));
            }
        }
        let nm = generate_sprite_normal_map(&shape, 2.0);
        assert_eq!(*nm.get_pixel(0, 0), Rgba([128, 128, 255, 0]));
        assert_eq!(*nm.get_pixel(12, 12), Rgba([128, 128, 255, 255]));
        let left_edge = nm.get_pixel(6, 12);
        let top_edge = nm.get_pixel(12, 6);
        assert!(
            left_edge[0] < 110,
            "left edge should tilt toward -X, got {left_edge:?}"
        );
        assert!(
            top_edge[1] > 146,
            "top edge should tilt toward +Y, got {top_edge:?}"
        );
    }

    #[test]
    fn dissect_layers_emits_unified_multibone_rig() {
        use crate::recipe::compile_scene_file;
        use crate::validator::validate_world_bundle;
        use voxlet_format::{BoneVisual, VoxletLimits};

        let tmp = std::env::temp_dir().join("voxlet-dissect-layers-multibone-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let src = tmp.join("layer.png");
        let mut img = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
        for y in 4..28 {
            for x in 6..26 {
                img.put_pixel(x, y, Rgba([70, 130, 220, 255]));
            }
        }
        img.save(&src).unwrap();

        let out_pack = tmp.join("pack");
        let out_scene = tmp.join("scene");
        dissect_layers_to_pack(
            "hero",
            &[
                LayerSpec {
                    name: "back".into(),
                    image_path: src.display().to_string(),
                    y_depth: 6.0,
                    z_base: 8.0,
                    height_voxels: 16.0,
                    roll_sway_rad: 0.04,
                },
                LayerSpec {
                    name: "front".into(),
                    image_path: src.display().to_string(),
                    y_depth: -6.0,
                    z_base: 0.0,
                    height_voxels: 12.0,
                    roll_sway_rad: 0.07,
                },
            ],
            &out_pack,
            &out_scene,
            0.0,
        )
        .unwrap();

        let limits = VoxletLimits::default();
        let bundle = compile_scene_file(&out_scene.join("scene.json"), &limits).unwrap();
        let rep = validate_world_bundle(&bundle, &limits);
        assert!(rep.is_valid(), "validation errors: {:?}", rep.errors);

        assert_eq!(bundle.actors.len(), 1);
        assert_eq!(bundle.actors[0].id, "hero_layered");
        assert_eq!(bundle.actors[0].role_tag, "layer_2_5d");
        assert_eq!(bundle.actors[0].rig_id, "hero_rig");
        assert_eq!(bundle.actors[0].initial_position, [0.0, 0.0, 0.0]);

        assert_eq!(bundle.rigs.len(), 1);
        let rig = &bundle.rigs[0];
        assert_eq!(rig.bones.len(), 3);
        assert_eq!(rig.bones[0].id, "layers_root");
        assert_eq!(rig.bones[0].parent_index, None);
        assert!(matches!(rig.bones[0].visual, BoneVisual::Empty));
        assert_eq!(rig.bones[1].id, "layer_back");
        assert_eq!(rig.bones[1].parent_index, Some(0));
        assert_eq!(rig.bones[1].rest_offset, [0.0, 6.0, 8.0]);
        assert!(matches!(rig.bones[1].visual, BoneVisual::PixelCard { .. }));
        assert_eq!(rig.bones[2].id, "layer_front");
        assert_eq!(rig.bones[2].parent_index, Some(0));
        assert_eq!(rig.bones[2].rest_offset, [0.0, -6.0, 0.0]);

        let clip_ids: Vec<&str> = rig.clips.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(clip_ids, vec!["idle_sway", "breathe_active"]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn auto_depth_layers_splits_image_into_ordered_bands() {
        let tmp = std::env::temp_dir().join("voxlet-auto-depth-layers-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let src = tmp.join("scene.png");
        let mut img = RgbaImage::from_pixel(40, 60, Rgba([0, 0, 0, 0]));
        for y in 0..60 {
            let shade = 80 + (y * 2) as u8;
            for x in 4..36 {
                img.put_pixel(x, y, Rgba([shade, 120, 200, 255]));
            }
        }
        img.save(&src).unwrap();

        let bands = auto_depth_layers_from_image(&src, 4, 0.0).unwrap();
        assert_eq!(bands.len(), 4);
        assert!(bands[0].2 > 0.0, "back band must have y_depth > 0");
        assert!(bands[3].2 < 0.0, "front band must have y_depth < 0");
        for pair in bands.windows(2) {
            assert!(
                pair[0].2 > pair[1].2,
                "y_depth must strictly decrease back-to-front: {} vs {}",
                pair[0].2,
                pair[1].2
            );
            assert!(
                pair[0].3 > pair[1].3,
                "z_base must decrease from upper to lower band: {} vs {}",
                pair[0].3,
                pair[1].3
            );
        }
        assert!(bands[3].3.abs() < 1e-4, "bottom band rests at z_base = 0");

        let clamped_low = auto_depth_layers_from_image(&src, 1, 0.0).unwrap();
        assert_eq!(clamped_low.len(), 2);
        let clamped_high = auto_depth_layers_from_image(&src, 9, 0.0).unwrap();
        assert_eq!(clamped_high.len(), 6);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn depth_map_layers_splits_gradient_and_dilates_behind_foreground() {
        let tmp = std::env::temp_dir().join("voxlet-depth-map-layers-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Artwork: 36x60 opaque portrait with distinct RGB per vertical third
        let src = tmp.join("art.png");
        let mut art = RgbaImage::from_pixel(36, 60, Rgba([0, 0, 0, 0]));
        for y in 0..60 {
            let color = if y < 20 {
                Rgba([60, 120, 220, 255]) // back
            } else if y < 40 {
                Rgba([80, 190, 110, 255]) // mid
            } else {
                Rgba([230, 90, 70, 255]) // front
            };
            for x in 3..33 {
                art.put_pixel(x, y, color);
            }
        }
        art.save(&src).unwrap();

        // Depth map at half resolution (18x30) to exercise resizing: dark top (back) -> bright bottom (front)
        let mut depth = RgbaImage::new(18, 30);
        for y in 0..30 {
            let v = ((y as f32 / 29.0) * 255.0).round() as u8;
            for x in 0..18 {
                depth.put_pixel(x, y, Rgba([v, v, v, 255]));
            }
        }

        let layers = depth_map_layers_from_image(&src, &depth, 3, 0.0).unwrap();
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].0, "back");
        assert_eq!(layers[1].0, "mid");
        assert_eq!(layers[2].0, "front");

        // Strictly decreasing y_depth back-to-front (+6 -> 0 -> -6)
        assert!(layers[0].2 > 0.0);
        assert!(layers[2].2 < 0.0);
        assert!(layers[0].2 > layers[1].2 && layers[1].2 > layers[2].2);
        // Back band sits higher in world Z than front band, front rests at z_base == 0
        assert!(layers[0].3 > layers[1].3 && layers[1].3 > layers[2].3);
        assert!(layers[2].3.abs() < 1e-4);

        // Back layer should have 1px dilation overlap extending 1 row below its core 20px height
        assert!(
            layers[0].1.height() >= 21,
            "back layer should include 1px dilation behind midground (height = {})",
            layers[0].1.height()
        );
        // Front layer needs no dilation into closer planes; core rows should be ~20px
        assert!(layers[2].1.height() <= 21);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dissect_sprite_stack_emits_valid_multibone_bundle() {
        use crate::recipe::compile_scene_file;
        use crate::validator::validate_world_bundle;
        use voxlet_format::{BoneVisual, CardFacing, VoxletLimits};

        let tmp = std::env::temp_dir().join("voxlet-sprite-stack-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let colors = [
            Rgba([200, 70, 60, 255]),
            Rgba([70, 190, 90, 255]),
            Rgba([70, 110, 230, 255]),
        ];
        let mut slice_paths = Vec::new();
        for (i, &col) in colors.iter().enumerate() {
            let mut img = RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 0]));
            let inset = 4 + (i as u32 * 2);
            for y in inset..(32 - inset) {
                for x in inset..(32 - inset) {
                    img.put_pixel(x, y, col);
                }
            }
            let p = tmp.join(format!("s{i}.png"));
            img.save(&p).unwrap();
            slice_paths.push(p);
        }

        let out_pack = tmp.join("pack");
        let out_scene = tmp.join("scene");
        dissect_sprite_stack_to_pack("cake", &slice_paths, 1.5, 16.0, &out_pack, &out_scene, 0.0)
            .unwrap();

        for i in 0..3 {
            assert!(out_pack.join(format!("cards/slice_{i:02}.png")).is_file());
        }

        let limits = VoxletLimits::default();
        let bundle = compile_scene_file(&out_scene.join("scene.json"), &limits).unwrap();
        let rep = validate_world_bundle(&bundle, &limits);
        assert!(rep.is_valid(), "validation errors: {:?}", rep.errors);

        assert_eq!(bundle.cards.len(), 3);
        for card in &bundle.cards {
            assert_eq!(card.facing, CardFacing::FixedPlane);
            assert_eq!(card.width, 24);
            assert_eq!(card.height, 24);
        }

        assert_eq!(bundle.rigs.len(), 1);
        let rig = &bundle.rigs[0];
        assert_eq!(rig.bones.len(), 4);
        assert_eq!(rig.bones[0].id, "stack_root");
        assert_eq!(rig.bones[0].parent_index, None);
        assert!(matches!(rig.bones[0].visual, BoneVisual::Empty));

        let expected_q = glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        for i in 0..3 {
            let bone = &rig.bones[i + 1];
            assert_eq!(bone.id, format!("slice_{i:02}"));
            assert_eq!(bone.parent_index, Some(0));
            assert!((bone.rest_offset[2] - i as f32 * 1.5).abs() < 1e-4);
            let q = glam::Quat::from_array(bone.rest_rotation_quat);
            assert!(q.dot(expected_q).abs() > 0.999);
            assert!(matches!(bone.visual, BoneVisual::PixelCard { .. }));
        }

        assert_eq!(rig.clips.len(), 1);
        assert_eq!(rig.clips[0].id, "idle_turntable");
        assert_eq!(rig.clips[0].tracks.len(), 1);
        assert_eq!(rig.clips[0].tracks[0].bone_id, "stack_root");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn run_matting_sidecar_handles_invalid_command_and_cp_smoke() {
        let tmp = std::env::temp_dir().join("voxlet-matting-sidecar-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let src = tmp.join("sample.png");
        let mut img = RgbaImage::from_pixel(16, 16, Rgba([0, 0, 0, 0]));
        for y in 3..13 {
            for x in 3..13 {
                img.put_pixel(x, y, Rgba([90, 150, 240, 255]));
            }
        }
        img.save(&src).unwrap();

        assert!(run_matting_sidecar("", &src).is_err());
        assert!(run_matting_sidecar("voxlet_nonexistent_sidecar_binary_99999", &src).is_err());
        assert!(run_depth_sidecar("voxlet_nonexistent_sidecar_binary_99999", &src).is_err());

        #[cfg(unix)]
        {
            let out = run_matting_sidecar("/bin/cp", &src).unwrap();
            assert_eq!(out.dimensions(), (16, 16));
            assert_eq!(*out.get_pixel(8, 8), Rgba([90, 150, 240, 255]));
            assert_eq!(*out.get_pixel(0, 0), Rgba([0, 0, 0, 0]));

            let depth_out = run_depth_sidecar("/bin/cp", &src).unwrap();
            assert_eq!(depth_out.dimensions(), (16, 16));
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn export_normal_map_emits_normal_pngs_for_sprites_and_layers() {
        let tmp = std::env::temp_dir().join("voxlet-export-normal-map-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let src = tmp.join("sheet.png");
        let mut sheet = RgbaImage::from_pixel(64, 32, Rgba([0, 0, 0, 0]));
        for f in 0..2u32 {
            let ox = f * 32;
            for y in 6..26 {
                for x in (ox + 8)..(ox + 24) {
                    sheet.put_pixel(x, y, Rgba([180, 130, 90, 255]));
                }
            }
        }
        sheet.save(&src).unwrap();

        let pack_dir = tmp.join("sprite_pack");
        let rep = dissect_spritesheet_to_pack(
            &src,
            &pack_dir,
            None,
            &DissectSpriteOptions {
                id: "knight".into(),
                grid: Some((2, 1)),
                target_height: 24,
                export_normal_map: true,
                #[cfg(unix)]
                matting_cmd: Some("/bin/cp".into()),
                ..DissectSpriteOptions::default()
            },
        )
        .unwrap();
        assert_eq!(rep.frame_count, 2);

        for i in 0..2 {
            let card_path = pack_dir.join(format!("cards/knight_f{i:02}.png"));
            let normal_path = pack_dir.join(format!("cards/knight_f{i:02}_normal.png"));
            assert!(card_path.is_file());
            assert!(normal_path.is_file());
            let card_im = image::open(&card_path).unwrap().to_rgba8();
            let normal_im = image::open(&normal_path).unwrap().to_rgba8();
            assert_eq!(normal_im.dimensions(), card_im.dimensions());
        }

        // Verify export_layer_normal_maps emits normal maps and ignores existing *_normal.png
        let layer_cards = tmp.join("layer_cards");
        fs::create_dir_all(&layer_cards).unwrap();
        sheet.save(layer_cards.join("back.png")).unwrap();
        sheet.save(layer_cards.join("front.png")).unwrap();
        let count1 = export_layer_normal_maps(&layer_cards, 2.0).unwrap();
        assert_eq!(count1, 2);
        assert!(layer_cards.join("back_normal.png").is_file());
        assert!(layer_cards.join("front_normal.png").is_file());
        // Second invocation skips *_normal.png and stays idempotent (no *_normal_normal.png)
        let count2 = export_layer_normal_maps(&layer_cards, 2.0).unwrap();
        assert_eq!(count2, 2);
        assert!(!layer_cards.join("back_normal_normal.png").is_file());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn vxasset_bridge_palette_ref_and_cross_action_scale_lock() {
        use crate::pipelines::image::{dissect_hd_image, HdImageOptions};
        use std::collections::HashSet;

        let tmp = std::env::temp_dir().join("voxlet-stage1-bridge-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. White-bg anchor image -> .vxasset with bg_tolerance -> used as palette_ref & action 1
        let anchor_src = tmp.join("anchor.png");
        let mut anchor_img = RgbaImage::from_pixel(40, 48, Rgba([255, 255, 255, 255]));
        for y in 4..44 {
            for x in 10..30 {
                let col = if y < 20 {
                    Rgba([45, 92, 108, 255])
                } else {
                    Rgba([235, 98, 68, 255])
                };
                anchor_img.put_pixel(x, y, col);
            }
        }
        anchor_img.save(&anchor_src).unwrap();
        let anchor_asset = tmp.join("anchor.vxasset");
        dissect_hd_image(
            &anchor_src,
            &anchor_asset,
            &HdImageOptions {
                id: "voxkit_anchor".into(),
                entity_id: Some("voxkit".into()),
                bg_tolerance: Some(38.0),
                ..Default::default()
            },
        )
        .unwrap();

        // 2. Second action generated at 2x height (80px tall) and slightly color-drifted hues
        let action2_src = tmp.join("wave.png");
        let mut action2_img = RgbaImage::from_pixel(80, 96, Rgba([255, 255, 255, 255]));
        for y in 8..88 {
            for x in 20..60 {
                let col = if y < 40 {
                    Rgba([58, 104, 120, 255])
                } else {
                    Rgba([248, 112, 78, 255])
                };
                action2_img.put_pixel(x, y, col);
            }
        }
        action2_img.save(&action2_src).unwrap();

        let pack_dir = tmp.join("pack");
        let rep = dissect_actions_to_pack(
            &pack_dir,
            None,
            &DissectActionsOptions {
                id: "voxkit".into(),
                actions: vec![
                    SpriteActionInput {
                        clip_id: "idle".into(),
                        sources: vec![anchor_asset.clone()],
                        manifest_path: None,
                        grid: None,
                        fps: Some(6.0),
                    },
                    SpriteActionInput {
                        clip_id: "wave".into(),
                        sources: vec![action2_src],
                        manifest_path: None,
                        grid: None,
                        fps: Some(6.0),
                    },
                ],
                target_height: 48,
                palette_ref: Some(anchor_asset),
                indexed_delta: Some(true),
                ..DissectActionsOptions::default()
            },
        )
        .unwrap();
        assert_eq!(rep.frame_count, 2);

        let f0 = image::open(pack_dir.join("cards/voxkit_f00.png"))
            .unwrap()
            .to_rgba8();
        let f1 = image::open(pack_dir.join("cards/voxkit_f01.png"))
            .unwrap()
            .to_rgba8();
        let b0 = tight_alpha_bbox(&f0).unwrap();
        let b1 = tight_alpha_bbox(&f1).unwrap();
        let h0 = b0.3 - b0.1 + 1;
        let h1 = b1.3 - b1.1 + 1;
        assert!(
            h0.abs_diff(h1) <= 2,
            "cross-action scale lock should normalize 2x wave to idle height ({h0} vs {h1})"
        );

        let allowed: HashSet<[u8; 3]> = HashSet::from([[45, 92, 108], [235, 98, 68]]);
        for p in f1.pixels().filter(|p| p[3] >= 128) {
            assert!(
                allowed.contains(&[p[0], p[1], p[2]]),
                "wave frame pixel {:?} must snap to anchor palette",
                p
            );
        }

        let pack_txt = fs::read_to_string(pack_dir.join("pack.json")).unwrap();
        assert!(pack_txt.contains("\"indexed_delta\": true"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn auto_depth_layers_uses_cohesive_relief_for_isolated_cutout() {
        let tmp = std::env::temp_dir().join("voxlet-isolated-depth-layers-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let src = tmp.join("cutout.png");
        let mut img = RgbaImage::from_pixel(64, 64, Rgba([255, 255, 255, 255]));
        for y in 10..54 {
            for x in 18..46 {
                img.put_pixel(x, y, Rgba([70, 120, 140, 255]));
            }
        }
        img.save(&src).unwrap();

        let bands = auto_depth_layers_from_image(&src, 3, 38.0).unwrap();
        assert_eq!(bands.len(), 3);
        let span = bands[0].2 - bands[2].2;
        assert!(
            span > 0.5 && span <= 2.5,
            "isolated cutout should use gentle cohesive relief span, got {span}"
        );
        let _ = fs::remove_dir_all(&tmp);
    }
}
