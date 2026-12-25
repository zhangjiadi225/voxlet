//! Automated 2D Spritesheet & 2.5D Layered Image Dissector.
//!
//! Submodules:
//! - [`types`]       — Option structs, manifest layout enums, and report metadata.
//! - [`manifest`]    — Community spritesheet manifest parsing (`aboutme-pets`, `sprite-gen`) & subsampling.
//! - [`chroma`]      — BFS chroma-keying, soft-alpha unmixing, dot cleanup, auto-slice & frame alignment.
//! - [`pack_writer`] — Asset Pack + showcase stage `scene.json` writer.
//! - [`dissect`]     — High-level entrypoints (`spritesheet`, `actions`, `dir`).
//! - [`layers`]      — 2.5D depth-ordered cutout layer dissector.

mod chroma;
mod dissect;
mod layers;
mod manifest;
mod pack_writer;
mod types;

pub use chroma::{remove_background_floodfill, tight_alpha_bbox};
pub use dissect::{dissect_actions_to_pack, dissect_dir_to_pack, dissect_spritesheet_to_pack};
pub use layers::dissect_layers_to_pack;
pub use manifest::{parse_clip_specs, parse_sprite_manifest, subsample_frames};
pub use types::{
    DissectActionsOptions, DissectClipSpec, DissectSpriteOptions, DissectSpriteReport, FrameRect,
    LayerSpec, ParsedSpriteManifest, SpriteActionInput, SpriteAlignMode, SpriteManifestLayout,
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
}
