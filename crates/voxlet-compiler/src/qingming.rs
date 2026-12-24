//! Flagship Song Dynasty Benchmark Scene: **《清明上河图·虹桥过船》 (Bianjing Rainbow Bridge Vignette)**.
//!
//! Demonstrates all five Voxlet engine capabilities simultaneously:
//! 1. High-density GPU performance: hollow woven-timber Rainbow Bridge (`贯木拱虹桥`), multi-story
//!    `孙羊正店` riverside wine tavern, tea houses, market stalls, weeping willows, flowing Bian River
//!    with reflections & foam, 2 river vessels, towpath trackers (`纤夫`), and 64+ rigged citizens.
//! 2. Hybrid pixel primitives: `SparseWorldChunk` greedy meshes + `VoxelBrickAsset` 3D-DDA OBB rigs
//!    + `PixelCardAsset` swaying willow curtains & `新酒` cloth banners + analytic water & cel lighting.
//! 3. True 3D GPU depth occlusion: tall cargo ship sails directly underneath the hollow Rainbow Bridge
//!    arch while dozens of citizens walk and lean over the curved bridge deck right above it.
//! 4. Continuous autonomous simulation: citizens patrol streets and bridge lanes with stride-matched
//!    walk cycles, pause at market stalls to bargain/bow, and trackers pull in formation on the towpath.
//! 5. Director choreography: as the cargo ship enters the Rainbow Bridge approach window (`X: +56 -> +24`),
//!    its tall 24-voxel wooden mast smoothly pitches `82°` flat to clear the bridge arch, bridge
//!    spectators turn to lean and point at the ship, and the mast rises back upright on the west exit!

use glam::{EulerRot, Quat};
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneTrack, BoneVisual, BoneVisualOverride, BundleMetadata,
    CameraKeyframe, CameraPreset, CardFacing, DirectorAction, DirectorCueSpec, DirectorTrigger,
    EasingKind, ElevatedDeckSpan, EnvironmentSpec, LoopMode, MaterialKind, MaterialPalette,
    MaterialSlot, MotionClip3D, NavSpline, PixelCardAsset, PlacedPixelCard, PointLightSpec,
    RigBoneSpec, RigTemplate, SceneActorSpec, SplineStop, SurfaceMode, TwoBoneIkSpec,
    VoxelBrickAsset, VoxletWorldBundle, WaterRegionSpec,
};

use crate::csg::{BrickBuilder, WorldVoxelCanvas};

// Shared Song Dynasty silk-scroll (`绢本青绿设色`) palette slot constants
pub const M_EARTH_DARK: u8 = 1;
pub const M_EARTH_SAND: u8 = 2;
pub const M_ROAD_OCHRE: u8 = 3;
pub const M_ROAD_PAVE: u8 = 4;
pub const M_STONE_BASE: u8 = 5;
pub const M_STONE_LIGHT: u8 = 6;
pub const M_STONE_MOSS: u8 = 7;
pub const M_TIMBER_DARK: u8 = 8;
pub const M_TIMBER_WARM: u8 = 9;
pub const M_DECK_PLANK: u8 = 10;
pub const M_PLASTER_WALL: u8 = 11;
pub const M_TILE_DARK: u8 = 12;
pub const M_TILE_LIGHT: u8 = 13;
pub const M_VERMILION: u8 = 14;
pub const M_WILLOW_BARK: u8 = 15;
pub const M_WILLOW_LEAF: u8 = 16;
pub const M_WILLOW_FRESH: u8 = 17;
pub const M_LANTERN_GLOW: u8 = 18;
pub const M_BANNER_RED: u8 = 19;
pub const M_BANNER_GOLD: u8 = 20;
pub const M_BANNER_CREAM: u8 = 21;
pub const M_BAMBOO_MAT: u8 = 22;
pub const M_HULL_DARK: u8 = 23;
pub const M_HULL_PLANK: u8 = 24;
pub const M_SAIL_ROPE: u8 = 25;

// Citizen costume & skin slots (`30..=45`) supporting per-actor `palette_remap`!
pub const M_SKIN_LIGHT: u8 = 30;
pub const M_SKIN_TAN: u8 = 31;
pub const M_HAIR_INK: u8 = 32;
pub const M_ROBE_INDIGO: u8 = 33;
pub const M_ROBE_CELADON: u8 = 34;
pub const M_ROBE_OCHRE: u8 = 35;
pub const M_ROBE_RUSSET: u8 = 36;
pub const M_ROBE_HEMP: u8 = 37;
pub const M_ROBE_SLATE: u8 = 38;
pub const M_STRAW_HAT: u8 = 39;
pub const M_BOOT_DARK: u8 = 40;
pub const M_CANOPY_BLUE: u8 = 41;
pub const M_CANOPY_CREAM: u8 = 42;

fn solid_slot(rgb: [u8; 3], kind: MaterialKind) -> MaterialSlot {
    MaterialSlot {
        albedo_rgba: [rgb[0], rgb[1], rgb[2], 255],
        night_rgba: [
            (rgb[0] as u16 * 72 / 100) as u8,
            (rgb[1] as u16 * 76 / 100) as u8,
            (rgb[2] as u16 * 88 / 100).min(255) as u8,
            255,
        ],
        emissive: 0,
        roughness: 205,
        wind_weight: 0,
        kind,
    }
}

pub fn build_qingming_palette() -> MaterialPalette {
    let mut pal = MaterialPalette {
        name: "song-qingming-silk".into(),
        slots: vec![MaterialSlot::default(); 256],
    };

    pal.set_slot(M_EARTH_DARK, solid_slot([116, 94, 68], MaterialKind::SilkGround));
    pal.set_slot(M_EARTH_SAND, solid_slot([188, 162, 122], MaterialKind::SilkGround));
    pal.set_slot(M_ROAD_OCHRE, solid_slot([204, 180, 140], MaterialKind::SilkGround));
    pal.set_slot(M_ROAD_PAVE, solid_slot([190, 168, 132], MaterialKind::SilkGround));

    pal.set_slot(M_STONE_BASE, solid_slot([134, 128, 116], MaterialKind::Solid));
    pal.set_slot(M_STONE_LIGHT, solid_slot([164, 158, 144], MaterialKind::Solid));
    pal.set_slot(M_STONE_MOSS, solid_slot([104, 116, 92], MaterialKind::Solid));

    pal.set_slot(M_TIMBER_DARK, solid_slot([78, 50, 34], MaterialKind::Solid));
    pal.set_slot(M_TIMBER_WARM, solid_slot([126, 84, 52], MaterialKind::Solid));
    pal.set_slot(M_DECK_PLANK, solid_slot([152, 110, 72], MaterialKind::Solid));
    pal.set_slot(M_PLASTER_WALL, solid_slot([226, 214, 190], MaterialKind::Solid));

    pal.set_slot(M_TILE_DARK, solid_slot([72, 78, 84], MaterialKind::Solid));
    pal.set_slot(M_TILE_LIGHT, solid_slot([98, 106, 112], MaterialKind::Solid));
    pal.set_slot(M_VERMILION, solid_slot([162, 62, 48], MaterialKind::Solid));

    pal.set_slot(M_WILLOW_BARK, solid_slot([86, 66, 46], MaterialKind::Solid));
    pal.set_slot(
        M_WILLOW_LEAF,
        MaterialSlot {
            albedo_rgba: [92, 132, 76, 255],
            night_rgba: [48, 76, 56, 255],
            emissive: 0,
            roughness: 180,
            wind_weight: 210,
            kind: MaterialKind::FoliageWind,
        },
    );
    pal.set_slot(
        M_WILLOW_FRESH,
        MaterialSlot {
            albedo_rgba: [128, 166, 96, 255],
            night_rgba: [64, 96, 66, 255],
            emissive: 0,
            roughness: 180,
            wind_weight: 235,
            kind: MaterialKind::FoliageWind,
        },
    );

    pal.set_slot(
        M_LANTERN_GLOW,
        MaterialSlot {
            albedo_rgba: [252, 210, 124, 255],
            night_rgba: [255, 196, 92, 255],
            emissive: 245,
            roughness: 90,
            wind_weight: 40,
            kind: MaterialKind::EmissiveLantern,
        },
    );

    pal.set_slot(
        M_BANNER_RED,
        MaterialSlot {
            albedo_rgba: [178, 56, 46, 255],
            night_rgba: [142, 46, 42, 255],
            emissive: 25,
            roughness: 190,
            wind_weight: 240,
            kind: MaterialKind::ClothBanner,
        },
    );
    pal.set_slot(
        M_BANNER_GOLD,
        MaterialSlot {
            albedo_rgba: [224, 182, 88, 255],
            night_rgba: [196, 156, 76, 255],
            emissive: 35,
            roughness: 170,
            wind_weight: 240,
            kind: MaterialKind::ClothBanner,
        },
    );
    pal.set_slot(
        M_BANNER_CREAM,
        MaterialSlot {
            albedo_rgba: [238, 226, 198, 255],
            night_rgba: [196, 186, 168, 255],
            emissive: 20,
            roughness: 195,
            wind_weight: 240,
            kind: MaterialKind::ClothBanner,
        },
    );

    pal.set_slot(M_BAMBOO_MAT, solid_slot([178, 148, 96], MaterialKind::Solid));
    pal.set_slot(M_HULL_DARK, solid_slot([68, 44, 28], MaterialKind::Solid));
    pal.set_slot(M_HULL_PLANK, solid_slot([112, 74, 46], MaterialKind::Solid));
    pal.set_slot(M_SAIL_ROPE, solid_slot([196, 174, 136], MaterialKind::Solid));

    pal.set_slot(M_SKIN_LIGHT, solid_slot([236, 202, 172], MaterialKind::Solid));
    pal.set_slot(M_SKIN_TAN, solid_slot([206, 164, 128], MaterialKind::Solid));
    pal.set_slot(M_HAIR_INK, solid_slot([36, 32, 30], MaterialKind::Solid));
    pal.set_slot(M_ROBE_INDIGO, solid_slot([68, 92, 126], MaterialKind::Solid));
    pal.set_slot(M_ROBE_CELADON, solid_slot([106, 142, 128], MaterialKind::Solid));
    pal.set_slot(M_ROBE_OCHRE, solid_slot([182, 136, 78], MaterialKind::Solid));
    pal.set_slot(M_ROBE_RUSSET, solid_slot([148, 76, 62], MaterialKind::Solid));
    pal.set_slot(M_ROBE_HEMP, solid_slot([198, 186, 160], MaterialKind::Solid));
    pal.set_slot(M_ROBE_SLATE, solid_slot([94, 98, 106], MaterialKind::Solid));
    pal.set_slot(M_STRAW_HAT, solid_slot([212, 182, 118], MaterialKind::Solid));
    pal.set_slot(M_BOOT_DARK, solid_slot([46, 40, 36], MaterialKind::Solid));
    pal.set_slot(M_CANOPY_BLUE, solid_slot([76, 104, 138], MaterialKind::Solid));
    pal.set_slot(M_CANOPY_CREAM, solid_slot([232, 220, 194], MaterialKind::Solid));

    pal
}

fn quat_zyx(yaw: f32, pitch: f32, roll: f32) -> [f32; 4] {
    Quat::from_euler(EulerRot::ZYX, yaw, pitch, roll)
        .normalize()
        .to_array()
}

/// Builds reusable Song Dynasty dynamic voxel bricks (citizens, hats, cargo ship hull, arched cabin,
/// hinged tall mast, oars, market carts) + 2.5D pixel cards (weeping willow curtains & tavern `新酒` banners)
/// + quaternion/IK rigs & seamless loop motion clips!
#[allow(clippy::manual_is_multiple_of)]
pub fn build_standard_song_bricks_and_rigs(
) -> (Vec<VoxelBrickAsset>, Vec<PixelCardAsset>, Vec<RigTemplate>) {
    let mut bricks = Vec::new();
    let mut cards = Vec::new();

    // 1. Citizen Torso (`citizen_torso`: 4x3x6, robe with belt sash)
    {
        let mut b = BrickBuilder::new(4, 3, 6);
        b.fill_box([0, 0, 0], [3, 2, 5], M_ROBE_INDIGO);
        // Darker waist sash & collar V-trim
        b.fill_box([0, 0, 2], [3, 2, 2], M_TIMBER_DARK);
        b.set(1, 2, 5, M_ROBE_HEMP);
        b.set(2, 2, 5, M_ROBE_HEMP);
        bricks.push(b.into_single_frame_asset("citizen_torso", [0.5, 0.5, 0.0]));
    }

    // 2. Citizen Head Variants: Scholar topknot (`head_scholar`), Straw hat (`head_straw_hat`), Merchant cap (`head_merchant`)
    {
        let mut b = BrickBuilder::new(4, 4, 5);
        b.fill_box([0, 0, 0], [3, 3, 2], M_SKIN_LIGHT);
        // Eyes on `+X` front face (walking along spline tangent `+X`!) -> wait:
        // In `VoxletSimulation`, spline `yaw = atan2(dy, dx)`, so local `+X` is forward direction of travel!
        // Let's paint face & eyes on `+X` (`x = 3`) AND hair/bun on `-X` (`x = 0`) & top (`z = 3..4`)!
        b.fill_box([0, 0, 3], [3, 3, 3], M_HAIR_INK);
        b.fill_box([0, 0, 0], [1, 3, 3], M_HAIR_INK);
        b.fill_box([1, 1, 4], [2, 2, 4], M_HAIR_INK); // Song scholar `幞头/发髻`
        b.set(3, 1, 1, M_HAIR_INK);
        b.set(3, 2, 1, M_HAIR_INK);
        bricks.push(b.into_single_frame_asset("head_scholar", [0.5, 0.5, 0.0]));
    }
    {
        // Wide conical bamboo straw hat (`斗笠`) for boatmen, trackers (`纤夫`), and carriers!
        let mut b = BrickBuilder::new(6, 6, 5);
        b.fill_box([1, 1, 0], [4, 4, 2], M_SKIN_TAN);
        b.set(4, 2, 1, M_HAIR_INK);
        b.set(4, 3, 1, M_HAIR_INK);
        b.fill_box([0, 0, 3], [5, 5, 3], M_STRAW_HAT);
        b.fill_box([1, 1, 4], [4, 4, 4], M_STRAW_HAT);
        bricks.push(b.into_single_frame_asset("head_straw_hat", [0.5, 0.5, 0.0]));
    }

    // 3. Analytic 2-Bone IK Limb Segments (`limb_leg_upper`, `limb_leg_lower`, `limb_arm_upper`, `limb_arm_lower`)
    // Recall `solve_two_bone_ik` aligns local `+Z` from distal -> proximal (`pivot = [0.5, 0.5, 1.0]` at top joint)
    {
        let mut lu = BrickBuilder::new(2, 2, 3);
        lu.fill_box([0, 0, 0], [1, 1, 2], M_ROBE_INDIGO);
        bricks.push(lu.into_single_frame_asset("limb_leg_upper", [0.5, 0.5, 1.0]));

        let mut ll = BrickBuilder::new(2, 2, 3);
        ll.fill_box([0, 0, 1], [1, 1, 2], M_ROBE_HEMP);
        ll.fill_box([0, 0, 0], [1, 1, 0], M_BOOT_DARK);
        bricks.push(ll.into_single_frame_asset("limb_leg_lower", [0.5, 0.5, 1.0]));

        let mut au = BrickBuilder::new(2, 2, 3);
        au.fill_box([0, 0, 0], [1, 1, 2], M_ROBE_INDIGO);
        bricks.push(au.into_single_frame_asset("limb_arm_upper", [0.5, 0.5, 1.0]));

        let mut al = BrickBuilder::new(2, 2, 3);
        al.fill_box([0, 0, 1], [1, 1, 2], M_ROBE_INDIGO);
        al.fill_box([0, 0, 0], [1, 1, 0], M_SKIN_LIGHT);
        bricks.push(al.into_single_frame_asset("limb_arm_lower", [0.5, 0.5, 1.0]));
    }

    // 4. Shoulder Carrying Pole with Twin Bamboo Baskets (`prop_shoulder_pole`: `挑夫扁担箩筐`!)
    {
        let mut p = BrickBuilder::new(12, 4, 5);
        // Bamboo pole across X (`z = 4`)
        p.fill_box([0, 1, 4], [11, 2, 4], M_BAMBOO_MAT);
        // Hanging ropes & loaded baskets at front & back ends
        for &[bx0, bx1] in &[[0, 2], [9, 11]] {
            p.set(bx0 + 1, 1, 3, M_SAIL_ROPE);
            p.set(bx0 + 1, 2, 3, M_SAIL_ROPE);
            p.fill_box([bx0, 0, 0], [bx1, 3, 2], M_TIMBER_WARM);
            p.fill_box([bx0, 1, 2], [bx1, 2, 2], M_BANNER_GOLD);
        }
        bricks.push(p.into_single_frame_asset("prop_shoulder_pole", [0.5, 0.5, 0.85]));
    }

    // 5. Grand Bian River Cargo Ship (`ship_hull`: 36x12x8 + arched woven bamboo cabin `乌篷船舱`!)
    // Authored with bow facing `+X` (so when sailing East->West along `-X` with `yaw = PI`, bow points `-X`!).
    {
        let (w, d, h) = (36u16, 12u16, 11u16);
        let mut hull = BrickBuilder::new(w, d, h);
        for z in 0..5i32 {
            let z_flare = z as f32 * 0.35;
            for x in 0..36i32 {
                // Taper bow (`x -> 35`) and stern (`x -> 0`) smoothly
                let u = x as f32 / 35.0;
                let end_taper = if u < 0.20 {
                    0.42 + (u / 0.20) * 0.58
                } else if u > 0.76 {
                    0.30 + ((1.0 - u) / 0.24) * 0.70
                } else {
                    1.0
                };
                let sheer_lift = if !(0.18..=0.80).contains(&u) { 1 } else { 0 };
                let half_y = ((4.6 + z_flare) * end_taper).min(5.6);
                let cy = 5.5f32;
                for y in 0..12i32 {
                    if (y as f32 - cy).abs() <= half_y {
                        let is_gunwale = (y as f32 - cy).abs() >= half_y - 1.05;
                        let mat = if z == 4 {
                            if is_gunwale {
                                M_HULL_DARK
                            } else {
                                M_DECK_PLANK
                            }
                        } else if z % 2 == 0 {
                            M_HULL_DARK
                        } else {
                            M_HULL_PLANK
                        };
                        hull.set(x, y, z + sheer_lift, mat);
                    }
                }
            }
        }
        // Woven-bamboo arched midship cabin (`篾篷船舱`: `x = 10..23, z = 5..9`)
        for x in 10..=23i32 {
            for y in 2..=9i32 {
                let dy = (y as f32 - 5.5).abs() / 4.0;
                let roof_z = 8 + ((1.0 - dy * dy).max(0.0).sqrt() * 2.2).round() as i32;
                if y == 2 || y == 9 {
                    for z in 5..=8 {
                        let m = if (x + z) % 3 == 0 {
                            M_LANTERN_GLOW
                        } else {
                            M_TIMBER_WARM
                        };
                        hull.set(x, y, z, m);
                    }
                }
                let mat_roof = if x % 2 == 0 { M_BAMBOO_MAT } else { M_STRAW_HAT };
                hull.set(x, y, roof_z, mat_roof);
            }
        }
        // Glowing bow & stern navigation lanterns
        hull.set(33, 5, 6, M_LANTERN_GLOW);
        hull.set(33, 6, 6, M_LANTERN_GLOW);
        hull.set(2, 5, 6, M_LANTERN_GLOW);
        bricks.push(hull.into_single_frame_asset("bian_ship_hull", [0.5, 0.5, 0.15]));
    }

    // 6. Hinged Tall Wooden Ship Mast (`bian_ship_mast`: 4x4x24, pivoted at base `[0.5, 0.5, 0.05]`)!
    // When upright, reaches 24 voxels above deck (`Z ≈ 33`, taller than Rainbow Bridge crown `Z = 24`!).
    // When pitched `+1.42 rad` (`81°`) backward toward stern during `"lower_mast"`, lies safely at `Z ≈ 12`!
    {
        let mut mast = BrickBuilder::new(4, 4, 24);
        // Main timber mast spar
        mast.fill_box([1, 1, 0], [2, 2, 23], M_TIMBER_DARK);
        // Cross yardarms (`帆桁`) & furled rigging ropes + red masthead pennant
        mast.fill_box([1, 0, 16], [2, 3, 16], M_TIMBER_WARM);
        mast.fill_box([1, 0, 21], [2, 3, 21], M_TIMBER_WARM);
        for z in (4..21).step_by(3) {
            mast.set(0, 1, z, M_SAIL_ROPE);
            mast.set(3, 2, z, M_SAIL_ROPE);
        }
        mast.fill_box([0, 1, 22], [1, 2, 23], M_BANNER_RED);
        bricks.push(mast.into_single_frame_asset("bian_ship_mast", [0.5, 0.5, 0.04]));
    }

    // 7. Small River Punt / Ferry Boat (`river_punt_hull`: 20x7x5)
    {
        let mut punt = BrickBuilder::new(20, 7, 5);
        for x in 0..20i32 {
            let u = x as f32 / 19.0;
            let hy = if !(0.15..=0.85).contains(&u) { 1.8 } else { 3.1 };
            for y in 0..7i32 {
                if (y as f32 - 3.0).abs() <= hy {
                    punt.set(x, y, 0, M_HULL_DARK);
                    punt.set(x, y, 1, M_DECK_PLANK);
                    if (y as f32 - 3.0).abs() >= hy - 0.9 {
                        punt.set(x, y, 2, M_HULL_PLANK);
                    }
                }
            }
        }
        for x in 7..=13 {
            for y in 1..=5 {
                punt.set(x, y, 4, M_BAMBOO_MAT);
            }
            punt.set(x, 1, 3, M_TIMBER_WARM);
            punt.set(x, 5, 3, M_TIMBER_WARM);
        }
        punt.set(18, 3, 3, M_LANTERN_GLOW);
        bricks.push(punt.into_single_frame_asset("river_punt_hull", [0.5, 0.5, 0.15]));
    }

    // 8. 2.5D Pixel Cards: Swaying Weeping Willow Frond Curtain (`card_willow_curtain`: 14x18)
    //    & Song Dynasty Tavern `新酒` Wine Banner (`card_tavern_banner`: 10x16)
    {
        let (cw, ch) = (14usize, 18usize);
        let mut willow = vec![0u8; cw * ch];
        for x in 0..cw {
            // Multiple hanging willow strands of varying lengths
            let strand_len = 9 + ((x * 7 + 3) % 9);
            if x % 2 == 0 || x % 3 == 0 {
                for y in 0..strand_len.min(ch) {
                    let m = if (x + y) % 3 == 0 {
                        M_WILLOW_FRESH
                    } else {
                        M_WILLOW_LEAF
                    };
                    willow[y * cw + x] = m;
                }
            }
        }
        cards.push(PixelCardAsset {
            id: "card_willow_curtain".into(),
            width: cw as u16,
            height: ch as u16,
            pivot_uv: [0.5, 1.0], // Hangs down from branch anchor!
            facing: CardFacing::HangingBanner,
            frames: vec![willow],
        });
    }
    {
        let (cw, ch) = (10usize, 16usize);
        let mut banner = vec![0u8; cw * ch];
        for y in 0..ch {
            // Twin swallow-tail streamers at bottom (`y >= 13`)
            for x in 1..(cw - 1) {
                if y >= 13 && (x == 4 || x == 5) {
                    continue;
                }
                let is_border = x == 1 || x == cw - 2 || y == 0 || y == 12;
                let is_glyph = (3..=6).contains(&x)
                    && ((3..=5).contains(&y) || y == 7 || (9..=10).contains(&y))
                    && !((x == 4 || x == 5) && y == 4);
                banner[y * cw + x] = if is_border {
                    M_BANNER_RED
                } else if is_glyph {
                    M_VERMILION
                } else {
                    M_BANNER_CREAM
                };
            }
        }
        cards.push(PixelCardAsset {
            id: "card_tavern_banner".into(),
            width: cw as u16,
            height: ch as u16,
            pivot_uv: [0.5, 1.0],
            facing: CardFacing::HangingBanner,
            frames: vec![banner],
        });
    }

    // 9. Build Standard Song Citizen Quaternion + 2-Bone IK Rig (`song_citizen_rig`)
    //    Local `+X` = forward facing direction, `+Y` = left, `-Y` = right, `+Z` = up!
    let citizen_rig = build_song_citizen_rig();
    let cargo_ship_rig = build_cargo_ship_rig();
    let punt_rig = build_punt_rig();

    (bricks, cards, vec![citizen_rig, cargo_ship_rig, punt_rig])
}

fn build_song_citizen_rig() -> RigTemplate {
    let bones = vec![
        // 0: pelvis/hips root at z = 5.6
        RigBoneSpec {
            id: "hips".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 5.4],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "citizen_torso".into(),
                default_frame: 0,
            },
        },
        // 1: head attached at top of torso (`+5.8` above hips)
        RigBoneSpec {
            id: "head".into(),
            parent_index: Some(0),
            rest_offset: [0.0, 0.0, 5.8],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "head_scholar".into(),
                default_frame: 0,
            },
        },
        // 2: left leg 2-bone IK (`+Y` = +1.1, bends forward `+X`)
        RigBoneSpec {
            id: "leg_l".into(),
            parent_index: Some(0),
            rest_offset: [0.0, 1.0, 0.2],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::IkLimb(TwoBoneIkSpec {
                upper_len: 2.8,
                lower_len: 2.8,
                rest_target: [0.0, 0.0, -5.5],
                pole_hint: [1.0, 0.0, 0.0],
                upper_brick_id: "limb_leg_upper".into(),
                lower_brick_id: "limb_leg_lower".into(),
            }),
        },
        // 3: right leg 2-bone IK (`-Y` = -1.0)
        RigBoneSpec {
            id: "leg_r".into(),
            parent_index: Some(0),
            rest_offset: [0.0, -1.0, 0.2],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::IkLimb(TwoBoneIkSpec {
                upper_len: 2.8,
                lower_len: 2.8,
                rest_target: [0.0, 0.0, -5.5],
                pole_hint: [1.0, 0.0, 0.0],
                upper_brick_id: "limb_leg_upper".into(),
                lower_brick_id: "limb_leg_lower".into(),
            }),
        },
        // 4: left arm 2-bone IK (`+Y` = +2.2, bends slightly back/elbows `-X`)
        RigBoneSpec {
            id: "arm_l".into(),
            parent_index: Some(0),
            rest_offset: [0.0, 2.2, 5.2],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::IkLimb(TwoBoneIkSpec {
                upper_len: 2.5,
                lower_len: 2.5,
                rest_target: [0.3, 0.2, -4.6],
                pole_hint: [-1.0, 0.3, 0.0],
                upper_brick_id: "limb_arm_upper".into(),
                lower_brick_id: "limb_arm_lower".into(),
            }),
        },
        // 5: right arm 2-bone IK (`-Y` = -2.2)
        RigBoneSpec {
            id: "arm_r".into(),
            parent_index: Some(0),
            rest_offset: [0.0, -2.2, 5.2],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::IkLimb(TwoBoneIkSpec {
                upper_len: 2.5,
                lower_len: 2.5,
                rest_target: [0.3, -0.2, -4.6],
                pole_hint: [-1.0, -0.3, 0.0],
                upper_brick_id: "limb_arm_upper".into(),
                lower_brick_id: "limb_arm_lower".into(),
            }),
        },
        // 6: optional shoulder prop socket (empty by default, overridden to `prop_shoulder_pole` for carriers!)
        RigBoneSpec {
            id: "prop_shoulder".into(),
            parent_index: Some(0),
            rest_offset: [0.0, 0.0, 5.5],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Empty,
        },
    ];

    let kf = |t: f32, tr: [f32; 3], rot: [f32; 4], twist: f32, ik: [f32; 3]| BoneKeyframe {
        t,
        translation: tr,
        rotation_quat: rot,
        scale: [1.0, 1.0, 1.0],
        twist_yaw: twist,
        bend: 0.0,
        ik_target_delta: ik,
        frame_index: 0,
        easing: EasingKind::EaseInOutSine,
    };

    // Clip 1: `idle` — Grounded gentle breathing & subtle head look
    let idle_clip = MotionClip3D {
        id: "idle".into(),
        duration_ms: 2600,
        mode: LoopMode::Loop,
        art_tick_hz: 10,
        tracks: vec![
            BoneTrack {
                bone_id: "head".into(),
                keyframes: vec![
                    kf(0.0, [0.0, 0.0, 0.0], quat_zyx(0.0, 0.0, 0.0), 0.0, [0.0; 3]),
                    kf(0.35, [0.0, 0.0, 0.1], quat_zyx(0.14, 0.03, 0.0), 0.0, [0.0; 3]),
                    kf(0.70, [0.0, 0.0, 0.05], quat_zyx(-0.12, -0.02, 0.0), 0.0, [0.0; 3]),
                    kf(1.0, [0.0, 0.0, 0.0], quat_zyx(0.0, 0.0, 0.0), 0.0, [0.0; 3]),
                ],
            },
        ],
    };

    // Clip 2: `walk` — Stride-synced 2-bone IK walk cycle with torso counter-twist (`twist_yaw`)
    let walk_clip = MotionClip3D {
        id: "walk".into(),
        duration_ms: 880,
        mode: LoopMode::Loop,
        art_tick_hz: 12,
        tracks: vec![
            BoneTrack {
                bone_id: "hips".into(),
                keyframes: vec![
                    kf(0.00, [0.0, 0.0, 0.0], quat_zyx(0.0, 0.04, 0.0), 0.16, [0.0; 3]),
                    kf(0.25, [0.0, 0.0, 0.35], quat_zyx(0.0, 0.04, 0.0), 0.0, [0.0; 3]),
                    kf(0.50, [0.0, 0.0, 0.0], quat_zyx(0.0, 0.04, 0.0), -0.16, [0.0; 3]),
                    kf(0.75, [0.0, 0.0, 0.35], quat_zyx(0.0, 0.04, 0.0), 0.0, [0.0; 3]),
                    kf(1.00, [0.0, 0.0, 0.0], quat_zyx(0.0, 0.04, 0.0), 0.16, [0.0; 3]),
                ],
            },
            BoneTrack {
                bone_id: "leg_l".into(),
                keyframes: vec![
                    kf(0.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, 0.0, 0.1]),
                    kf(0.25, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [0.0, 0.0, 0.0]),
                    kf(0.50, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.8, 0.0, 0.2]),
                    kf(0.75, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [0.2, 0.0, 1.2]),
                    kf(1.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, 0.0, 0.1]),
                ],
            },
            BoneTrack {
                bone_id: "leg_r".into(),
                keyframes: vec![
                    kf(0.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.8, 0.0, 0.2]),
                    kf(0.25, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [0.2, 0.0, 1.2]),
                    kf(0.50, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, 0.0, 0.1]),
                    kf(0.75, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [0.0, 0.0, 0.0]),
                    kf(1.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.8, 0.0, 0.2]),
                ],
            },
            BoneTrack {
                bone_id: "arm_l".into(),
                keyframes: vec![
                    kf(0.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.4, 0.0, 0.4]),
                    kf(0.50, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.6, 0.0, 0.6]),
                    kf(1.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.4, 0.0, 0.4]),
                ],
            },
            BoneTrack {
                bone_id: "arm_r".into(),
                keyframes: vec![
                    kf(0.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.6, 0.0, 0.6]),
                    kf(0.50, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.4, 0.0, 0.4]),
                    kf(1.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.6, 0.0, 0.6]),
                ],
            },
        ],
    };

    // Clip 3: `pull_tow_rope` — Trackers (`纤夫`) leaning deeply forward (`pitch = +0.42 rad`) pulling heavy ship!
    let tracker_clip = MotionClip3D {
        id: "pull_tow_rope".into(),
        duration_ms: 1050,
        mode: LoopMode::Loop,
        art_tick_hz: 12,
        tracks: vec![
            BoneTrack {
                bone_id: "hips".into(),
                keyframes: vec![
                    kf(0.0, [0.0, 0.0, -0.4], quat_zyx(0.0, 0.38, 0.0), 0.12, [0.0; 3]),
                    kf(0.5, [0.0, 0.0, -0.1], quat_zyx(0.0, 0.44, 0.0), -0.12, [0.0; 3]),
                    kf(1.0, [0.0, 0.0, -0.4], quat_zyx(0.0, 0.38, 0.0), 0.12, [0.0; 3]),
                ],
            },
            BoneTrack {
                bone_id: "leg_l".into(),
                keyframes: vec![
                    kf(0.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.9, 0.0, 0.4]),
                    kf(0.50, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.9, 0.0, 0.3]),
                    kf(1.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.9, 0.0, 0.4]),
                ],
            },
            BoneTrack {
                bone_id: "leg_r".into(),
                keyframes: vec![
                    kf(0.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.9, 0.0, 0.3]),
                    kf(0.50, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.9, 0.0, 0.4]),
                    kf(1.00, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [-1.9, 0.0, 0.3]),
                ],
            },
            BoneTrack {
                bone_id: "arm_l".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, -0.4, 2.2]),
                    kf(1.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, -0.4, 2.2]),
                ],
            },
            BoneTrack {
                bone_id: "arm_r".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, 0.4, 2.2]),
                    kf(1.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [1.8, 0.4, 2.2]),
                ],
            },
        ],
    };

    // Clip 4: `bargain_bow` — Song Dynasty `作揖` greeting / lively stall conversation
    let bargain_clip = MotionClip3D {
        id: "bargain_bow".into(),
        duration_ms: 1800,
        mode: LoopMode::Loop,
        art_tick_hz: 10,
        tracks: vec![
            BoneTrack {
                bone_id: "hips".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], quat_zyx(0.0, 0.0, 0.0), 0.0, [0.0; 3]),
                    kf(0.4, [0.0; 3], quat_zyx(0.0, 0.22, 0.0), 0.0, [0.0; 3]),
                    kf(1.0, [0.0; 3], quat_zyx(0.0, 0.0, 0.0), 0.0, [0.0; 3]),
                ],
            },
            BoneTrack {
                bone_id: "arm_l".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [2.1, -1.2, 2.4]),
                    kf(0.4, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [2.5, -1.4, 3.0]),
                    kf(1.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [2.1, -1.2, 2.4]),
                ],
            },
            BoneTrack {
                bone_id: "arm_r".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [2.1, 1.2, 2.4]),
                    kf(0.4, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [2.5, 1.4, 3.0]),
                    kf(1.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [2.1, 1.2, 2.4]),
                ],
            },
        ],
    };

    // Clip 5: `lean_watch_point` — Bridge crowd leaning forward & pointing excitedly down at the passing ship!
    let lean_point_clip = MotionClip3D {
        id: "lean_watch_point".into(),
        duration_ms: 1100,
        mode: LoopMode::Loop,
        art_tick_hz: 12,
        tracks: vec![
            BoneTrack {
                bone_id: "hips".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], quat_zyx(0.0, 0.24, 0.0), 0.0, [0.0; 3]),
                    kf(0.5, [0.0, 0.0, 0.25], quat_zyx(0.0, 0.30, 0.0), 0.08, [0.0; 3]),
                    kf(1.0, [0.0; 3], quat_zyx(0.0, 0.24, 0.0), 0.0, [0.0; 3]),
                ],
            },
            BoneTrack {
                bone_id: "arm_r".into(),
                keyframes: vec![
                    kf(0.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [3.4, 0.0, 3.1]),
                    kf(0.5, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [3.8, 0.0, 3.8]),
                    kf(1.0, [0.0; 3], [0.0, 0.0, 0.0, 1.0], 0.0, [3.4, 0.0, 3.1]),
                ],
            },
        ],
    };

    RigTemplate {
        id: "song_citizen_rig".into(),
        bones,
        clips: vec![
            idle_clip,
            walk_clip,
            tracker_clip,
            bargain_clip,
            lean_point_clip,
        ],
        walk_reference_speed: 8.5,
    }
}

fn build_cargo_ship_rig() -> RigTemplate {
    // Bone 0: `hull`
    // Bone 1: `mast` hinged on forward deck (`+6.0` ahead of center, `z = 4.5` deck level)!
    //         Director cue rotates `mast` by `pitch = -1.42 rad` (folds backward toward stern over cabin roof!)
    // Bone 2 & 3: bow & stern deck crewmen riding directly on the moving boat!
    let bones = vec![
        RigBoneSpec {
            id: "hull".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "bian_ship_hull".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "mast".into(),
            parent_index: Some(0),
            rest_offset: [8.5, 0.0, 5.8],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "bian_ship_mast".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "bow_lookout_body".into(),
            parent_index: Some(0),
            rest_offset: [13.5, 0.0, 4.5],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [0.74, 0.74, 0.74],
            visual: BoneVisual::Brick {
                brick_id: "citizen_torso".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "bow_lookout_head".into(),
            parent_index: Some(2),
            rest_offset: [0.0, 0.0, 5.8],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "head_straw_hat".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "stern_helmsman_body".into(),
            parent_index: Some(0),
            rest_offset: [-13.5, 0.0, 5.2],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [0.74, 0.74, 0.74],
            visual: BoneVisual::Brick {
                brick_id: "citizen_torso".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "stern_helmsman_head".into(),
            parent_index: Some(4),
            rest_offset: [0.0, 0.0, 5.8],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "head_straw_hat".into(),
                default_frame: 0,
            },
        },
    ];

    let sail_clip = MotionClip3D {
        id: "sail_cruise".into(),
        duration_ms: 2000,
        mode: LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![BoneTrack {
            bone_id: "bow_lookout_head".into(),
            keyframes: vec![
                BoneKeyframe {
                    t: 0.0,
                    rotation_quat: quat_zyx(0.18, 0.0, 0.0),
                    ..Default::default()
                },
                BoneKeyframe {
                    t: 0.5,
                    rotation_quat: quat_zyx(-0.18, 0.0, 0.0),
                    ..Default::default()
                },
                BoneKeyframe {
                    t: 1.0,
                    rotation_quat: quat_zyx(0.18, 0.0, 0.0),
                    ..Default::default()
                },
            ],
        }],
    };

    RigTemplate {
        id: "bian_cargo_ship_rig".into(),
        bones,
        clips: vec![sail_clip],
        walk_reference_speed: 6.0,
    }
}

fn build_punt_rig() -> RigTemplate {
    let bones = vec![
        RigBoneSpec {
            id: "hull".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "river_punt_hull".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "oarsman_body".into(),
            parent_index: Some(0),
            rest_offset: [-6.5, 0.0, 2.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [0.74, 0.74, 0.74],
            visual: BoneVisual::Brick {
                brick_id: "citizen_torso".into(),
                default_frame: 0,
            },
        },
        RigBoneSpec {
            id: "oarsman_head".into(),
            parent_index: Some(1),
            rest_offset: [0.0, 0.0, 5.8],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::Brick {
                brick_id: "head_straw_hat".into(),
                default_frame: 0,
            },
        },
    ];

    let row_clip = MotionClip3D {
        id: "row_cruise".into(),
        duration_ms: 1500,
        mode: LoopMode::Loop,
        art_tick_hz: 12,
        tracks: vec![BoneTrack {
            bone_id: "oarsman_body".into(),
            keyframes: vec![
                BoneKeyframe {
                    t: 0.0,
                    rotation_quat: quat_zyx(0.0, 0.22, 0.0),
                    ..Default::default()
                },
                BoneKeyframe {
                    t: 0.5,
                    rotation_quat: quat_zyx(0.0, -0.14, 0.0),
                    ..Default::default()
                },
                BoneKeyframe {
                    t: 1.0,
                    rotation_quat: quat_zyx(0.0, 0.22, 0.0),
                    ..Default::default()
                },
            ],
        }],
    };

    RigTemplate {
        id: "river_punt_rig".into(),
        bones,
        clips: vec![row_clip],
        walk_reference_speed: 5.0,
    }
}

#[allow(clippy::manual_is_multiple_of)]
fn stamp_weeping_willow_tree(
    canvas: &mut WorldVoxelCanvas,
    placed_cards: &mut Vec<PlacedPixelCard>,
    tx: i32,
    ty: i32,
    base_z: i32,
    seed: usize,
) {
    // Gnarled leaning Song Dynasty willow trunk (`汴堤垂柳`)
    let lean_x = if seed % 2 == 0 { 1 } else { -1 };
    for h in 0..13i32 {
        let ox = (h * lean_x) / 4;
        let oy = if ty < 0 { h / 5 } else { -(h / 5) }; // Lean gracefully out over the Bian River!
        let r = if h < 4 { 1 } else { 0 };
        for dx in -r..=r {
            for dy in -r..=r {
                canvas.set(tx + ox + dx, ty + oy + dy, base_z + h, M_WILLOW_BARK);
            }
        }
    }
    let crown_x = tx + (12 * lean_x) / 4;
    let crown_y = ty + if ty < 0 { 2 } else { -2 };
    let crown_z = base_z + 13;

    // 3D voxel upper foliage dome + 6 hanging 2.5D swaying willow frond pixel curtains!
    for dz in -2..=4i32 {
        let rad = 5 - dz.abs();
        for dy in -rad..=rad {
            for dx in -rad..=rad {
                if dx * dx + dy * dy <= rad * rad + 2 {
                    let m = if (dx + dy + dz).rem_euclid(3) == 0 {
                        M_WILLOW_FRESH
                    } else {
                        M_WILLOW_LEAF
                    };
                    canvas.set(crown_x + dx, crown_y + dy, crown_z + dz, m);
                }
            }
        }
    }

    for k in 0..6usize {
        let ang = (k as f32 / 6.0) * std::f32::consts::TAU + (seed as f32 * 0.4);
        let fx = crown_x as f32 + ang.cos() * 3.8;
        let fy = crown_y as f32 + ang.sin() * 3.8;
        placed_cards.push(PlacedPixelCard {
            card_id: "card_willow_curtain".into(),
            position: [fx, fy, (crown_z + 2) as f32],
            size_voxels: [8.5, 11.5],
            yaw: ang + 0.6,
            pitch: 0.0,
            wind_phase: (seed * 7 + k) as f32 * 0.85,
            wind_amplitude: 1.35,
            outline_group: (80 + seed * 8 + k) as u16,
        });
    }
}

fn stamp_market_stall(
    canvas: &mut WorldVoxelCanvas,
    cx: i32,
    cy: i32,
    base_z: i32,
    blue_canopy: bool,
) {
    // Wooden display table
    canvas.fill_box([cx - 3, cy - 2, base_z], [cx + 3, cy + 2, base_z + 2], M_TIMBER_WARM);
    canvas.set(cx - 2, cy, base_z + 3, M_BANNER_GOLD);
    canvas.set(cx + 1, cy, base_z + 3, M_VERMILION);
    // 4 corner bamboo poles + sloped cloth sunshade awning
    for &px in &[cx - 3, cx + 3] {
        for &py in &[cy - 2, cy + 2] {
            for z in (base_z + 3)..=(base_z + 8) {
                canvas.set(px, py, z, M_TIMBER_DARK);
            }
        }
    }
    let m1 = if blue_canopy {
        M_CANOPY_BLUE
    } else {
        M_CANOPY_CREAM
    };
    let m2 = M_BANNER_CREAM;
    for dx in -4i32..=4 {
        for dy in -3i32..=3 {
            let z = base_z + 9 + (3 - dy.abs()) / 2;
            let m = if dx.rem_euclid(2) == 0 { m1 } else { m2 };
            canvas.set(cx + dx, cy + dy, z, m);
        }
    }
}

/// Builds the complete **《清明上河图·虹桥过船》** (`qingming-rainbow-bridge`) `.vxc` world bundle!
#[allow(clippy::manual_is_multiple_of)]
pub fn build_qingming_rainbow_bridge_world() -> VoxletWorldBundle {
    let palette = build_qingming_palette();
    let (bricks, cards, rigs) = build_standard_song_bricks_and_rigs();
    let mut canvas = WorldVoxelCanvas::new();
    let mut placed_cards = Vec::new();
    let mut lights = Vec::new();

    // World spans: X in [-160 .. +160] (320 voxels wide along Bian River!), Y in [-80 .. +80]
    let x_min = -160i32;
    let x_max = 160i32;
    let y_min = -80i32;
    let y_max = 80i32;

    // 1. Bian River Channel (`Y in -24 .. +24`, river bed `Z = 1..2`, water surface `Z = 6.2`)
    //    & North/South Stone Embankments (`石驳岸` + `汴堤纤道` at `Z = 10`)!
    for x in x_min..=x_max {
        // Gentle S-curve meander on riverbanks (`meander_y`) so the river feels alive & organic!
        let meander = ((x as f32 * 0.024).sin() * 3.0).round() as i32;
        let south_bank_y = -24 + meander;
        let north_bank_y = 24 + meander;

        for y in y_min..=y_max {
            if y > south_bank_y && y < north_bank_y {
                // Submerged sandy riverbed
                canvas.set(x, y, 0, M_EARTH_DARK);
                canvas.set(x, y, 1, M_EARTH_SAND);
            } else if y == south_bank_y || y == north_bank_y {
                // Ashlar stone river embankment wall (`石驳岸` + moss near waterline `z = 5..6` + timber mooring posts)
                for z in 0..=10 {
                    let mat = if z <= 6 && (x + z) % 3 == 0 {
                        M_STONE_MOSS
                    } else if (x + z) % 4 == 0 {
                        M_STONE_LIGHT
                    } else {
                        M_STONE_BASE
                    };
                    canvas.set(x, y, z, mat);
                }
                if x.rem_euclid(16) == 0 && x.abs() > 16 {
                    canvas.set(x, y, 11, M_TIMBER_DARK);
                    canvas.set(x, y, 12, M_TIMBER_DARK);
                }
            } else {
                // Packed-earth Song Dynasty street & riverside promenade (`Z = 0..10`, surface walking height = 11.0!)
                canvas.fill_box([x, y, 0], [x, y, 8], M_EARTH_DARK);
                let is_main_avenue = (34..=46).contains(&y) || (-44..=-32).contains(&y);
                let top_mat = if is_main_avenue {
                    if (x + y).rem_euclid(3) == 0 {
                        M_ROAD_PAVE
                    } else {
                        M_ROAD_OCHRE
                    }
                } else if (x * 13 + y * 7).rem_euclid(5) == 0 {
                    M_ROAD_OCHRE
                } else {
                    M_EARTH_SAND
                };
                canvas.set(x, y, 9, M_EARTH_SAND);
                canvas.set(x, y, 10, top_mat);
            }
        }
    }

    // 2. The Centerpiece: **Bianjing Rainbow Bridge (`汴水虹桥`)** at `X = 0` (`X: -11..+11`, `Y: -30..+30`)
    //    Spans North-South (`arch_along_x = false`) across the river (`meander(0) = 0`)!
    //    Abutment starts at `Z = 11`, arches +13 voxels up to crown `Z = 24` (`soffit Z = 21` hollow underneath!).
    canvas.stamp_rainbow_arch_bridge(
        0,
        0,
        30, // Y: -30 .. +30
        10, // X: -10 .. +10
        11,
        13, // Crown deck Z = 24!
        false,
        M_STONE_BASE,
        M_TIMBER_DARK,
        M_TIMBER_WARM,
        M_DECK_PLANK,
        M_TIMBER_WARM,
    );

    // Approach stepped stone ramps on South (`Y: -40..-30`) & North (`Y: +30..+40`) connecting street `Z=10` to bridge abutment `Z=11`
    canvas.fill_dithered_box([-10, -38, 10], [10, -30, 11], M_STONE_LIGHT, M_STONE_BASE, 3);
    canvas.fill_dithered_box([-10, 30, 10], [10, 38, 11], M_STONE_LIGHT, M_STONE_BASE, 3);

    // Bridge-top tall ceremonial `华表/望柱` timber lantern poles & fluttering red banners (just like Zhang Zeduan's scroll!)
    for &bx in &[-10, 10] {
        for &by in &[-18, 0, 18] {
            let u = ((by + 30) as f32 / 60.0).clamp(0.0, 1.0);
            let dz = (13.0 * (u * std::f32::consts::PI).sin().powf(0.85)).round() as i32;
            let base = 11 + dz;
            for h in 1..=10 {
                canvas.set(bx, by, base + h, M_TIMBER_DARK);
            }
            canvas.set(bx, by, base + 9, M_LANTERN_GLOW);
            lights.push(PointLightSpec {
                position: [bx as f32, by as f32, (base + 9) as f32],
                color_rgb: [1.0, 0.78, 0.38],
                radius: 34.0,
                intensity: 1.15,
                flicker_phase: (bx + by) as f32,
            });
        }
    }

    // 3. Bustling North Bank Architecture:
    //    - West of Bridge (`X = -54, Y = 58`): Grand 2-Story **`孙羊正店` Wine Tavern** + `彩楼欢门` decorative bamboo scaffold & `新酒` banner!
    canvas.stamp_song_tavern_building(
        -54,
        58,
        32,
        20,
        11,
        2,
        true,
        M_STONE_BASE,
        M_VERMILION,
        M_PLASTER_WALL,
        M_TIMBER_WARM,
        M_LANTERN_GLOW,
        M_TILE_DARK,
        M_TILE_LIGHT,
    );
    // Tall flagpole + swaying 2.5D `新酒` cloth banner in front of `孙羊正店`
    for z in 11..=36 {
        canvas.set(-34, 43, z, M_TIMBER_DARK);
    }
    canvas.fill_box([-38, 43, 35], [-33, 43, 35], M_TIMBER_WARM);
    placed_cards.push(PlacedPixelCard {
        card_id: "card_tavern_banner".into(),
        position: [-36.5, 43.0, 35.0],
        size_voxels: [6.5, 11.0],
        yaw: 0.15,
        pitch: 0.0,
        wind_phase: 0.4,
        wind_amplitude: 1.4,
        outline_group: 55,
    });
    lights.push(PointLightSpec {
        position: [-54.0, 46.0, 22.0],
        color_rgb: [1.0, 0.74, 0.34],
        radius: 42.0,
        intensity: 1.35,
        flicker_phase: 1.2,
    });

    //    - Far West (`X = -108, Y = 56`): Silk & Porcelain Merchant Pavilion (1-story)
    canvas.stamp_song_tavern_building(
        -108,
        56,
        24,
        18,
        11,
        1,
        true,
        M_STONE_BASE,
        M_TIMBER_DARK,
        M_PLASTER_WALL,
        M_TIMBER_WARM,
        M_LANTERN_GLOW,
        M_TILE_DARK,
        M_TILE_LIGHT,
    );
    lights.push(PointLightSpec {
        position: [-108.0, 46.0, 18.0],
        color_rgb: [1.0, 0.76, 0.38],
        radius: 32.0,
        intensity: 1.0,
        flicker_phase: 2.5,
    });

    //    - East of Bridge (`X = +54, Y = 56`): 2-Story Riverside Tea House (`临河茶坊`)
    canvas.stamp_song_tavern_building(
        54,
        56,
        28,
        18,
        11,
        2,
        true,
        M_STONE_BASE,
        M_TIMBER_DARK,
        M_PLASTER_WALL,
        M_TIMBER_WARM,
        M_LANTERN_GLOW,
        M_TILE_DARK,
        M_TILE_LIGHT,
    );
    for z in 11..=32 {
        canvas.set(36, 42, z, M_TIMBER_DARK);
    }
    canvas.fill_box([35, 42, 31], [40, 42, 31], M_TIMBER_WARM);
    placed_cards.push(PlacedPixelCard {
        card_id: "card_tavern_banner".into(),
        position: [38.5, 42.0, 31.0],
        size_voxels: [6.0, 10.0],
        yaw: -0.2,
        pitch: 0.0,
        wind_phase: 2.1,
        wind_amplitude: 1.3,
        outline_group: 56,
    });
    lights.push(PointLightSpec {
        position: [54.0, 45.0, 21.0],
        color_rgb: [1.0, 0.76, 0.36],
        radius: 40.0,
        intensity: 1.25,
        flicker_phase: 3.7,
    });

    //    - Far East (`X = +108, Y = 56`): Grain & Tea Warehouse Shop
    canvas.stamp_song_tavern_building(
        108,
        56,
        26,
        18,
        11,
        1,
        true,
        M_STONE_BASE,
        M_TIMBER_DARK,
        M_PLASTER_WALL,
        M_TIMBER_WARM,
        M_LANTERN_GLOW,
        M_TILE_DARK,
        M_TILE_LIGHT,
    );

    //    - South Bank (`Y = -60`): Country Wine Shop (`脚店`) & Wharf Shed
    canvas.stamp_song_tavern_building(
        -72,
        -60,
        24,
        16,
        11,
        1,
        true,
        M_STONE_BASE,
        M_TIMBER_DARK,
        M_PLASTER_WALL,
        M_TIMBER_WARM,
        M_LANTERN_GLOW,
        M_TILE_DARK,
        M_TILE_LIGHT,
    );
    lights.push(PointLightSpec {
        position: [-72.0, -50.0, 18.0],
        color_rgb: [1.0, 0.74, 0.34],
        radius: 34.0,
        intensity: 1.1,
        flicker_phase: 0.7,
    });

    // 4. Street & Bridge Approach Market Stalls + Swaying Weeping Willows (`汴堤垂柳`)
    stamp_market_stall(&mut canvas, -24, 34, 11, true);
    stamp_market_stall(&mut canvas, 24, 33, 11, false);
    stamp_market_stall(&mut canvas, -24, -36, 11, false);
    stamp_market_stall(&mut canvas, 26, -38, 11, true);

    let willow_coords = [
        (-132, -29),
        (-96, -27),
        (-42, -26),
        (46, -26),
        (88, -28),
        (128, -29),
        (-136, 29),
        (84, 29),
        (132, 30),
    ];
    for (wi, &(wx, wy)) in willow_coords.iter().enumerate() {
        stamp_weeping_willow_tree(&mut canvas, &mut placed_cards, wx, wy, 11, wi);
    }

    // 5. Environment Specification (Elevated Rainbow Bridge Deck + Flowing Bian River Water + Lanterns)
    let environment = EnvironmentSpec {
        world_min: [x_min as f32, y_min as f32, 0.0],
        world_max: [x_max as f32, y_max as f32, 96.0],
        base_ground_z: 11.0,
        height_grid_dims: [0, 0],
        height_grid_z: Vec::new(),
        elevated_decks: vec![ElevatedDeckSpan {
            id: "rainbow_bridge_deck".into(),
            x_min: -10.5,
            x_max: 10.5,
            y_min: -30.5,
            y_max: 30.5,
            edge_z: 11.8,
            crown_rise_z: 13.0,
            arch_axis: 2, // Arch spans North-South along Y!
        }],
        water: Some(WaterRegionSpec {
            x_min: x_min as f32,
            x_max: x_max as f32,
            y_min: -28.0,
            y_max: 28.0,
            surface_z: 6.3,
            flow_velocity: [1.1, 0.05], // River flows West -> East while ship is hauled upstream East -> West!
            deep_color_rgba: [72, 114, 102, 255],    // Song Dynasty celadon-jade river green (`汴水青绿`)
            shallow_color_rgba: [118, 154, 132, 255],
            foam_color_rgba: [236, 232, 214, 255],
            reflection_strength: 0.55,
        }),
        lights,
        night_blend: 0.0,
        wind_direction: [0.88, 0.32],
        wind_strength: 1.0,
        silk_bg_day_rgba: [232, 215, 182, 255],
        silk_bg_night_rgba: [16, 22, 38, 255],
    };

    // 6. Navigation Splines (Bian River Shipping Channel, Towpath, Rainbow Bridge Crossing, North/South Boulevards)
    let splines = vec![
        // Main shipping channel sailing upstream from East (`+148`) -> under Rainbow Bridge (`0`) -> West (`-148`)
        NavSpline {
            id: "bian_shipping_upstream".into(),
            waypoints: vec![
                [148.0, -2.0, 6.3],
                [80.0, -1.0, 6.3],
                [0.0, 0.0, 6.3],
                [-80.0, -2.0, 6.3],
                [-148.0, -1.0, 6.3],
            ],
            closed_loop: false,
            surface_mode: SurfaceMode::WaterBuoyant,
        },
        // Downstream punt lane on North half of river (`West -145 -> East +145`)
        NavSpline {
            id: "bian_punt_downstream".into(),
            waypoints: vec![
                [-145.0, 9.5, 6.3],
                [-60.0, 10.0, 6.3],
                [0.0, 9.0, 6.3],
                [70.0, 10.5, 6.3],
                [145.0, 9.5, 6.3],
            ],
            closed_loop: false,
            surface_mode: SurfaceMode::WaterBuoyant,
        },
        // South Bank Towpath (`汴堤纤道`) aligned with `bian_shipping_upstream` so trackers pull ahead of the cargo ship!
        NavSpline {
            id: "south_towpath_upstream".into(),
            waypoints: vec![
                [148.0, -29.5, 11.0],
                [80.0, -28.0, 11.0],
                [16.0, -29.0, 11.0],
                [0.0, -34.0, 11.0], // Skirts around South stone bridge abutment cleanly!
                [-16.0, -29.0, 11.0],
                [-80.0, -30.0, 11.0],
                [-148.0, -29.5, 11.0],
            ],
            closed_loop: false,
            surface_mode: SurfaceMode::Ground,
        },
        // Rainbow Bridge Grand Figure-8 Pedestrian Loop (North Market -> Over Rainbow Bridge -> South Market -> Back Over Bridge!)
        NavSpline {
            id: "rainbow_bridge_loop".into(),
            waypoints: vec![
                [-4.0, 42.0, 11.0],
                [-4.0, 30.0, 11.8],
                [-4.0, 0.0, 24.8],
                [-4.0, -30.0, 11.8],
                [-4.0, -40.0, 11.0],
                [4.0, -40.0, 11.0],
                [4.0, -30.0, 11.8],
                [4.0, 0.0, 24.8],
                [4.0, 30.0, 11.8],
                [4.0, 42.0, 11.0],
            ],
            closed_loop: true,
            surface_mode: SurfaceMode::ElevatedOrGround,
        },
        // North Wine-Tavern & Tea-House Boulevard Loop (`孙羊正店十里长街`)
        NavSpline {
            id: "north_market_boulevard".into(),
            waypoints: vec![
                [-128.0, 39.0, 11.0],
                [-54.0, 39.0, 11.0],
                [0.0, 40.0, 11.0],
                [54.0, 39.0, 11.0],
                [126.0, 39.0, 11.0],
                [126.0, 43.0, 11.0],
                [54.0, 43.0, 11.0],
                [-54.0, 43.0, 11.0],
                [-128.0, 43.0, 11.0],
            ],
            closed_loop: true,
            surface_mode: SurfaceMode::Ground,
        },
        // South Willow Promenade Loop
        NavSpline {
            id: "south_willow_promenade".into(),
            waypoints: vec![
                [-125.0, -39.0, 11.0],
                [-40.0, -39.0, 11.0],
                [45.0, -40.0, 11.0],
                [122.0, -39.0, 11.0],
                [122.0, -43.0, 11.0],
                [-125.0, -43.0, 11.0],
            ],
            closed_loop: true,
            surface_mode: SurfaceMode::Ground,
        },
    ];

    // 7. Actors: Cargo Ship, Ferry Punt, 5 Towpath Trackers (`纤夫`), 12 Bridge Spectators,
    //    Shopkeepers, Carriers with Shoulder Poles (`挑夫`), and 45+ Strolling Citizens (Total: 68 actors!)
    let mut actors = Vec::new();
    let mut next_group = 100u16;

    // Lead Cargo Ship (`cargo_ship_main`): starts at `u = 0.24` (`X ≈ +77`, approaching Rainbow Bridge!)
    // Loops seamlessly across the river via closed wrap or wide patrol: let's make shipping splines closed wrap or reset?
    // Wait: if `bian_shipping_upstream` is `closed_loop: false`, once `u` reaches `1.0`, it stops at `-148` unless wrapped!
    // Even better: in `SplinePatrol`, let's use a return channel out past `-220` or wrap! Wait: why not wrap `u` cleanly from East `+175` -> West `-175`?
    // Let's check `CompiledSpline`: if `closed_loop: false`, `u` clamps at `1.0`. If we want **continuous infinite shipping** (`持续动画`), let's add an off-screen underground/far-horizon return or even cleaner: let's make `cargo_ship_main` start at `u = 0.25` (`X = +74`) moving at `7.5 voxels/sec` so over a 20-second window (`0..20,000 ms`) it approaches Rainbow Bridge (`t = 0..3.5s`), lowers its mast (`t = 3.5..6.5s`), glides under Rainbow Bridge (`t = 6.5..11.5s`), and raises its mast (`t = 11.5..15.5s`)! AND to make it loop infinitely forever without stopping at the west edge, let's loop the river spline cleanly around far East/West off-screen bounds (`X = +220 <-> -220`)!
    // Wait — if a closed loop goes `+220 -> -220` and then straight back `-220 -> +220` along `y = +8` (downstream shipping lane!!), then the cargo ship sails **upstream under the South half of Rainbow Bridge arch (lowering its mast!)**, turns around far off-screen West at `X = -210`, and sails **downstream under the North half of Rainbow Bridge arch (lowering its mast AGAIN!)** back to `X = +210` — **100% physically continuous infinite river traffic forever!**
    //GENIUS!! Let's check that! Rainbow Bridge spans `Y = -30 .. +30` (60 voxels wide!), so `y = -4` (upstream lane) and `y = +9` (downstream lane) BOTH pass cleanly underneath the wide Rainbow Bridge arch!

    let mut splines = splines;
    splines[0] = NavSpline {
        id: "bian_shipping_upstream".into(),
        waypoints: vec![
            [185.0, -3.5, 6.3],
            [80.0, -3.5, 6.3],
            [0.0, -3.5, 6.3],
            [-80.0, -3.5, 6.3],
            [-185.0, -3.5, 6.3],
            [-195.0, 8.5, 6.3],
            [0.0, 8.5, 6.3],
            [185.0, 8.5, 6.3],
            [195.0, -3.5, 6.3],
        ],
        closed_loop: true,
        surface_mode: SurfaceMode::WaterBuoyant,
    };
    splines[1] = NavSpline {
        id: "bian_punt_downstream".into(),
        waypoints: vec![
            [-170.0, 9.5, 6.3],
            [0.0, 9.5, 6.3],
            [170.0, 9.5, 6.3],
            [180.0, -4.5, 6.3],
            [-170.0, -4.5, 6.3],
        ],
        closed_loop: true,
        surface_mode: SurfaceMode::WaterBuoyant,
    };
    splines[2] = NavSpline {
        id: "south_towpath_upstream".into(),
        waypoints: vec![
            [135.0, -29.0, 11.0],
            [18.0, -29.0, 11.0],
            [0.0, -34.5, 11.0],
            [-18.0, -29.0, 11.0],
            [-135.0, -29.0, 11.0],
            [-135.0, -37.0, 11.0],
            [135.0, -37.0, 11.0],
        ],
        closed_loop: true,
        surface_mode: SurfaceMode::Ground,
    };

    // Main Cargo Ship (`cargo_ship_main`): at `t = 0`, `initial_progress_u = 0.165` -> `X ≈ +58` (approaching Rainbow Bridge!)
    actors.push(SceneActorSpec {
        id: "cargo_ship_main".into(),
        role_tag: "vessel_cargo".into(),
        rig_id: "bian_cargo_ship_rig".into(),
        initial_position: [58.0, -3.5, 6.3],
        initial_yaw: std::f32::consts::PI,
        scale: 1.0,
        surface_mode: SurfaceMode::WaterBuoyant,
        outline_group: next_group,
        palette_remap: vec![],
        visual_overrides: vec![],
        behavior: ActorBehavior::SplinePatrol {
            spline_id: "bian_shipping_upstream".into(),
            speed_vps: 8.5,
            initial_progress_u: 0.162,
            lateral_offset: 0.0,
            walk_clip_id: "sail_cruise".into(),
            stops: vec![],
        },
    });
    next_group += 1;

    // Downstream River Punt (`river_punt_1`)
    actors.push(SceneActorSpec {
        id: "river_punt_1".into(),
        role_tag: "vessel_punt".into(),
        rig_id: "river_punt_rig".into(),
        initial_position: [-45.0, 9.5, 6.3],
        initial_yaw: 0.0,
        scale: 1.0,
        surface_mode: SurfaceMode::WaterBuoyant,
        outline_group: next_group,
        palette_remap: vec![(M_ROBE_INDIGO, M_ROBE_HEMP)],
        visual_overrides: vec![],
        behavior: ActorBehavior::SplinePatrol {
            spline_id: "bian_punt_downstream".into(),
            speed_vps: 6.2,
            initial_progress_u: 0.15,
            lateral_offset: 0.0,
            walk_clip_id: "row_cruise".into(),
            stops: vec![],
        },
    });
    next_group += 1;

    let robe_variants = [
        M_ROBE_INDIGO,
        M_ROBE_CELADON,
        M_ROBE_OCHRE,
        M_ROBE_RUSSET,
        M_ROBE_HEMP,
        M_ROBE_SLATE,
    ];

    // 5 Towpath Trackers (`纤夫`) straining forward on the South embankment!
    for ti in 0..5usize {
        actors.push(SceneActorSpec {
            id: format!("towpath_tracker_{ti}"),
            role_tag: "tracker".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [32.0 - ti as f32 * 5.5, -29.0, 11.0],
            initial_yaw: std::f32::consts::PI,
            scale: 0.74,
            surface_mode: SurfaceMode::Ground,
            outline_group: next_group,
            palette_remap: vec![(M_ROBE_INDIGO, M_ROBE_HEMP)],
            visual_overrides: vec![BoneVisualOverride {
                bone_id: "head".into(),
                brick_id: "head_straw_hat".into(),
            }],
            behavior: ActorBehavior::SplinePatrol {
                spline_id: "south_towpath_upstream".into(),
                speed_vps: 7.2,
                initial_progress_u: 0.18 + (ti as f32) * 0.012,
                lateral_offset: ((ti % 2) as f32 - 0.5) * 1.1,
                walk_clip_id: "pull_tow_rope".into(),
                stops: vec![],
            },
        });
        next_group += 1;
    }

    // 10 Rainbow Bridge Spectators (`bridge_spectator_*`) lining the East & West bridge balustrades!
    // Normally chatting (`idle` / `bargain_bow`), then triggered by Director cue to turn & point (`lean_watch_point`) as the cargo ship passes!
    let spec_positions = [
        (8.2, -14.0, 0.0),
        (8.2, -7.0, 0.0),
        (8.2, -1.0, 0.0),
        (8.2, 6.0, 0.0),
        (8.2, 13.0, 0.0),
        (-8.2, -12.0, std::f32::consts::PI),
        (-8.2, -4.0, std::f32::consts::PI),
        (-8.2, 3.0, std::f32::consts::PI),
        (-8.2, 10.0, std::f32::consts::PI),
        (-8.2, 16.0, std::f32::consts::PI),
    ];
    for (si, &(sx, sy, syaw)) in spec_positions.iter().enumerate() {
        let robe = robe_variants[si % robe_variants.len()];
        actors.push(SceneActorSpec {
            id: format!("bridge_spectator_{si}"),
            role_tag: "bridge_spectator".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [sx, sy, 22.0],
            initial_yaw: syaw,
            scale: 0.74,
            surface_mode: SurfaceMode::ElevatedOrGround,
            outline_group: next_group,
            palette_remap: vec![(M_ROBE_INDIGO, robe)],
            visual_overrides: if si % 3 == 0 {
                vec![BoneVisualOverride {
                    bone_id: "head".into(),
                    brick_id: "head_straw_hat".into(),
                }]
            } else {
                vec![]
            },
            behavior: ActorBehavior::Stationary {
                clip_id: if si % 2 == 0 {
                    "idle".into()
                } else {
                    "bargain_bow".into()
                },
                phase_offset_ms: (si as u32) * 310,
            },
        });
        next_group += 1;
    }

    // 16 Citizens & Shoulder-Pole Carriers (`挑夫`) walking continuously up and over Rainbow Bridge!
    for bi in 0..16usize {
        let robe = robe_variants[(bi + 2) % robe_variants.len()];
        let is_carrier = bi % 4 == 1;
        let mut overrides = Vec::new();
        if is_carrier {
            overrides.push(BoneVisualOverride {
                bone_id: "head".into(),
                brick_id: "head_straw_hat".into(),
            });
            overrides.push(BoneVisualOverride {
                bone_id: "prop_shoulder".into(),
                brick_id: "prop_shoulder_pole".into(),
            });
        }
        actors.push(SceneActorSpec {
            id: format!("bridge_walker_{bi}"),
            role_tag: "citizen_bridge".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [0.0, 0.0, 11.0],
            initial_yaw: 0.0,
            scale: 0.74,
            surface_mode: SurfaceMode::ElevatedOrGround,
            outline_group: next_group,
            palette_remap: vec![(M_ROBE_INDIGO, robe)],
            visual_overrides: overrides,
            behavior: ActorBehavior::SplinePatrol {
                spline_id: "rainbow_bridge_loop".into(),
                speed_vps: 5.4 + (bi % 3) as f32 * 0.8,
                initial_progress_u: (bi as f32) / 16.0,
                lateral_offset: ((bi % 3) as f32 - 1.0) * 1.3,
                walk_clip_id: "walk".into(),
                stops: if !is_carrier && bi % 3 == 0 {
                    vec![SplineStop {
                        progress_u: 0.25,
                        hold_ms: 2200,
                        clip_id: "bargain_bow".into(),
                        face_yaw: Some(0.0),
                    }]
                } else {
                    vec![]
                },
            },
        });
        next_group += 1;
    }

    // 22 Citizens along North Wine-Tavern & Tea-House Boulevard (`孙羊正店长街`)
    for ni in 0..22usize {
        let robe = robe_variants[(ni * 5 + 1) % robe_variants.len()];
        let is_carrier = ni % 5 == 2;
        let mut overrides = Vec::new();
        if is_carrier || ni % 4 == 0 {
            overrides.push(BoneVisualOverride {
                bone_id: "head".into(),
                brick_id: "head_straw_hat".into(),
            });
        }
        if is_carrier {
            overrides.push(BoneVisualOverride {
                bone_id: "prop_shoulder".into(),
                brick_id: "prop_shoulder_pole".into(),
            });
        }
        actors.push(SceneActorSpec {
            id: format!("north_street_citizen_{ni}"),
            role_tag: "citizen_north".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [0.0, 40.0, 11.0],
            initial_yaw: 0.0,
            scale: 0.74,
            surface_mode: SurfaceMode::Ground,
            outline_group: next_group,
            palette_remap: vec![(M_ROBE_INDIGO, robe)],
            visual_overrides: overrides,
            behavior: ActorBehavior::SplinePatrol {
                spline_id: "north_market_boulevard".into(),
                speed_vps: 5.8 + (ni % 4) as f32 * 0.75,
                initial_progress_u: (ni as f32) / 22.0,
                lateral_offset: ((ni % 3) as f32 - 1.0) * 1.4,
                walk_clip_id: "walk".into(),
                stops: if ni % 4 == 1 {
                    vec![SplineStop {
                        progress_u: 0.22, // Pause right outside `孙羊正店` wine tavern!
                        hold_ms: 2600,
                        clip_id: "bargain_bow".into(),
                        face_yaw: Some(std::f32::consts::FRAC_PI_2),
                    }]
                } else {
                    vec![]
                },
            },
        });
        next_group += 1;
    }

    // 13 Citizens & Merchants on South Willow Promenade & Stalls
    for si in 0..9usize {
        let robe = robe_variants[(si + 3) % robe_variants.len()];
        actors.push(SceneActorSpec {
            id: format!("south_promenade_citizen_{si}"),
            role_tag: "citizen_south".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [0.0, -40.0, 11.0],
            initial_yaw: 0.0,
            scale: 0.74,
            surface_mode: SurfaceMode::Ground,
            outline_group: next_group,
            palette_remap: vec![(M_ROBE_INDIGO, robe)],
            visual_overrides: vec![],
            behavior: ActorBehavior::SplinePatrol {
                spline_id: "south_willow_promenade".into(),
                speed_vps: 5.5 + (si % 3) as f32 * 0.7,
                initial_progress_u: (si as f32) / 9.0,
                lateral_offset: ((si % 2) as f32 - 0.5) * 1.5,
                walk_clip_id: "walk".into(),
                stops: vec![],
            },
        });
        next_group += 1;
    }

    // 4 Stationary Stall Merchants & Wine Tavern Welcomer (`店小二`)
    let merchants = [
        ("merchant_nw", -24.0, 35.8, -std::f32::consts::FRAC_PI_2, M_ROBE_OCHRE),
        ("merchant_ne", 24.0, 34.8, -std::f32::consts::FRAC_PI_2, M_ROBE_RUSSET),
        ("tavern_host", -54.0, 45.5, -std::f32::consts::FRAC_PI_2, M_ROBE_CELADON),
        ("merchant_sw", -24.0, -37.8, std::f32::consts::FRAC_PI_2, M_ROBE_OCHRE),
    ];
    for (mi, &(mid, mx, my, myaw, mrobe)) in merchants.iter().enumerate() {
        actors.push(SceneActorSpec {
            id: mid.into(),
            role_tag: "merchant".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [mx, my, 11.0],
            initial_yaw: myaw,
            scale: 0.74,
            surface_mode: SurfaceMode::Ground,
            outline_group: next_group,
            palette_remap: vec![(M_ROBE_INDIGO, mrobe)],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "bargain_bow".into(),
                phase_offset_ms: (mi as u32) * 450,
            },
        });
        next_group += 1;
    }

    // 8. Dramatic Choreography: **《虹桥落桅过船》 (`rainbow_bridge_mast_lowering`)**!
    //    As `cargo_ship_main` enters `X = +48` -> `+24`, its tall wooden mast pitches `-1.42 rad` (`-81°`,
    //    folding backward flat over the stern cabin roof!) so it glides cleanly underneath the hollow
    //    Rainbow Bridge timber arch (`X: +24 .. -24`), while all 10 `bridge_spectator` citizens turn to track
    //    the ship and play `lean_watch_point`! Once past `X = -24 -> -50`, the mast rises back upright!
    let director_cues = vec![DirectorCueSpec {
        id: "rainbow_bridge_mast_lowering".into(),
        name: "虹桥落桅过船".into(),
        trigger: DirectorTrigger::ActorXWindow {
            actor_id: "cargo_ship_main".into(),
            x_enter: 52.0,
            x_peak_start: 26.0,
            x_peak_end: -26.0,
            x_exit: -54.0,
        },
        actions: vec![
            DirectorAction::BoneRotationOverride {
                actor_id: "cargo_ship_main".into(),
                bone_id: "mast".into(),
                // Note: In local ship space (`+X` bow, `+Y` port, `+Z` up), rotating `+1.42 rad` around `Y` (`pitch`)
                // tilts local `+Z` (top of mast) toward `+X` or `-X`? Let's verify right-hand rule around `+Y`:
                // Right-hand thumb along `+Y`: fingers curl from `+Z` toward `+X` (forward toward bow!).
                // `-1.38 rad` around `+Y` curls `+Z` toward `-X` (backward over the arched bamboo cabin toward stern!).
                target_euler_zyx: [0.0, -1.26, 0.0],
            },
            DirectorAction::CrowdReaction {
                role_tag_match: "bridge_spectator".into(),
                reaction_clip_id: "lean_watch_point".into(),
                look_at_actor_id: Some("cargo_ship_main".into()),
            },
        ],
    }];

    // 9. Camera Bookmarks & Traditional Handscroll Tour (`右起左收`)
    let camera_presets = vec![
        CameraPreset {
            id: "rainbow_bridge_climax".into(),
            name: "汴水虹桥·落桅中心".into(),
            target: [6.0, 2.0, 16.0],
            yaw_rad: 0.30,
            pitch_rad: 0.52,
            ortho_height_voxels: 96.0,
        },
        CameraPreset {
            id: "full_scroll_overview".into(),
            name: "清明上河·长卷全景".into(),
            target: [0.0, 4.0, 16.0],
            yaw_rad: 0.22,
            pitch_rad: 0.52,
            ortho_height_voxels: 142.0,
        },
        CameraPreset {
            id: "sunyang_wine_tavern".into(),
            name: "孙羊正店·彩楼新酒".into(),
            target: [-52.0, 38.0, 18.0],
            yaw_rad: 0.24,
            pitch_rad: 0.50,
            ortho_height_voxels: 78.0,
        },
        CameraPreset {
            id: "east_willow_towpath".into(),
            name: "汴堤垂柳·逆水拉纤".into(),
            target: [56.0, -10.0, 14.0],
            yaw_rad: 0.26,
            pitch_rad: 0.50,
            ortho_height_voxels: 84.0,
        },
    ];

    let scroll_tour = vec![
        CameraKeyframe {
            time_ms: 0,
            target: [88.0, 0.0, 15.0],
            yaw_rad: 0.25,
            pitch_rad: 0.51,
            ortho_height_voxels: 94.0,
            easing: EasingKind::EaseInOutSine,
        },
        CameraKeyframe {
            time_ms: 8000,
            target: [4.0, 2.0, 16.0],
            yaw_rad: 0.30,
            pitch_rad: 0.52,
            ortho_height_voxels: 90.0,
            easing: EasingKind::EaseInOutSine,
        },
        CameraKeyframe {
            time_ms: 16000,
            target: [-72.0, 18.0, 17.0],
            yaw_rad: 0.24,
            pitch_rad: 0.50,
            ortho_height_voxels: 88.0,
            easing: EasingKind::EaseInOutSine,
        },
        CameraKeyframe {
            time_ms: 22000,
            target: [88.0, 0.0, 15.0],
            yaw_rad: 0.25,
            pitch_rad: 0.51,
            ortho_height_voxels: 94.0,
            easing: EasingKind::EaseInOutSine,
        },
    ];

    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "qingming-rainbow-bridge".into(),
            title: "清明上河图·汴水虹桥过船".into(),
            author: "Voxlet Song-Dynasty CSG Compiler".into(),
            description: "High-density GPU hybrid pixel vertical slice of Along the River During the Qingming Festival featuring hollow woven-timber Rainbow Bridge, mast-lowering cargo ship choreography, Bian River planar reflections, swaying 2.5D willows & tavern banners, and 68 continuously animated citizens.".into(),
        },
        palette,
        environment,
        chunks: canvas.compile_chunks(),
        bricks,
        cards,
        placed_cards,
        rigs,
        splines,
        actors,
        director_cues,
        camera_presets,
        scroll_tour,
    }
}
