//! Unit tests for `voxlet_sim::particle_rig` based on the joint `.vxrig` contract.

use super::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"VXLRIG01";
const TEST_ASSET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn build_vxrig(spec: &Value, payload: &[u8]) -> Vec<u8> {
    let spec_bytes = serde_json::to_vec(spec).expect("serialize spec");
    let mut out = Vec::with_capacity(12 + spec_bytes.len() + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&spec_bytes);
    out.extend_from_slice(payload);
    out
}

fn push_field_block(payload: &mut Vec<u8>, samples: &[(i16, i16)], nx: usize, ny: usize) -> usize {
    let offset = payload.len();
    for &(dx, dy) in samples {
        for _ in 0..(nx * ny) {
            payload.extend_from_slice(&dx.to_le_bytes());
            payload.extend_from_slice(&dy.to_le_bytes());
        }
    }
    offset
}

fn push_overlay_data(
    payload: &mut Vec<u8>,
    table: &[u32],
    tiles: &[[u8; 4]],
) -> (usize, usize, usize) {
    let table_offset = payload.len();
    for &idx in table {
        payload.extend_from_slice(&idx.to_le_bytes());
    }
    let tiles_offset = payload.len();
    // Tile 0 is always fully zero, followed by each authored solid 8x8 tile.
    payload.resize(payload.len() + 8 * 8 * 4, 0);
    for &rgba in tiles {
        for _ in 0..64 {
            payload.extend_from_slice(&rgba);
        }
    }
    (table_offset, tiles_offset, 1 + tiles.len())
}

/// Builds a minimal 3x3 `.vxrig` fixture with outer/inner shift fields,
/// a local overlay covering (1, 1) and (0, 0), presets, a viseme, and a spring.
fn sample_fixture_parts() -> (Value, Vec<u8>) {
    let mut payload = Vec::new();

    // 3x3 straight RGBA8: (0,0) is transparent background; others have unique opaque colors.
    let pixels: [[u8; 4]; 9] = [
        [0, 0, 0, 0],         // (0,0) transparent
        [20, 30, 40, 255],    // (1,0)
        [50, 60, 70, 255],    // (2,0)
        [80, 90, 100, 255],   // (0,1)
        [110, 120, 130, 255], // (1,1)
        [140, 150, 160, 255], // (2,1)
        [170, 180, 190, 255], // (0,2)
        [200, 210, 220, 255], // (1,2)
        [230, 240, 250, 255], // (2,2)
    ];
    for px in pixels {
        payload.extend_from_slice(&px);
    }

    // 3x3 owners: 0 = background, 1 = part_a, 2 = part_b.
    let owners: [u16; 9] = [0, 1, 1, 1, 2, 2, 1, 2, 2];
    for owner in owners {
        payload.extend_from_slice(&owner.to_le_bytes());
    }

    // Outer field: ch_outer in [-1, 0, 1] -> dx in [-1, 0, +1] px (scaled by 256).
    let outer_offset = push_field_block(&mut payload, &[(-256, 0), (0, 0), (256, 0)], 3, 3);
    // Inner field: ch_inner in [-1, 0, 1] -> dx in [-1, 0, +1] px (scaled by 256).
    let inner_offset = push_field_block(&mut payload, &[(-256, 0), (0, 0), (256, 0)], 3, 3);

    // Overlay "ov_a" on rect [0, 0, 2, 2] inside local [0, 0, 3, 3]:
    // sample 0 (ch_cover=0) -> tile 0 (transparent pass-through)
    // sample 1 (ch_cover=1) -> tile 1 (opaque premul [210, 50, 30, 255])
    let (ov_table, ov_tiles, ov_tile_count) =
        push_overlay_data(&mut payload, &[0, 1], &[[210, 50, 30, 255]]);

    let spec = json!({
        "asset": TEST_ASSET,
        "size": [3, 3],
        "local": [0, 0, 3, 3],
        "step": 1,
        "parts": ["", "part_a", "part_b"],
        "channels": {
            "ch_outer": [-1.0, 1.0],
            "ch_inner": [-1.0, 1.0],
            "ch_cover": [0.0, 1.0],
            "ch_spring": [-1.0, 1.0]
        },
        "fields": [
            {
                "local": false,
                "rect": [0, 0, 3, 3],
                "axes": [{ "channel": "ch_outer", "knots": [-1.0, 0.0, 1.0] }],
                "offset": outer_offset
            },
            {
                "local": true,
                "rect": [0, 0, 3, 3],
                "axes": [{ "channel": "ch_inner", "knots": [-1.0, 0.0, 1.0] }],
                "offset": inner_offset
            }
        ],
        "overlays": [
            {
                "label": "ov_a",
                "rect": [0, 0, 2, 2],
                "axes": [{ "channel": "ch_cover", "knots": [0.0, 1.0] }],
                "offset": ov_table,
                "tiles": ov_tiles,
                "tile_count": ov_tile_count
            }
        ],
        "presets": {
            "preset_a": { "ch_outer": 1.0 },
            "preset_b": { "ch_outer": -1.0 }
        },
        "visemes": {
            "vis_a": { "ch_inner": 0.5 }
        },
        "springs": [
            {
                "channel": "ch_spring",
                "omega": 10.0,
                "zeta": 0.45,
                "terms": [
                    { "source": "$wind", "order": 0, "absolute": false, "gain": 1.0 }
                ]
            }
        ]
    });

    (spec, payload)
}

fn decode_sample_rig() -> Arc<Rig> {
    let (spec, payload) = sample_fixture_parts();
    let bytes = build_vxrig(&spec, &payload);
    Arc::new(Rig::decode(&bytes).expect("decode valid 3x3 fixture"))
}

fn pixel_key(asset: &str, x: u32, y: u32) -> ParticleKey {
    ParticleKey {
        asset: asset.to_string(),
        element: Element::Pixel { x, y },
    }
}

#[test]
fn decode_rejects_malformed_containers_and_specs() {
    let (valid_spec, valid_payload) = sample_fixture_parts();
    let valid_bytes = build_vxrig(&valid_spec, &valid_payload);

    // Too short header.
    assert!(Rig::decode(&valid_bytes[..8]).is_err());

    // Wrong magic.
    let mut bad_magic = valid_bytes.clone();
    bad_magic[7] = b'2';
    assert!(Rig::decode(&bad_magic).is_err());

    // Unknown top-level JSON field must be rejected (`deny_unknown_fields`).
    let mut extra_field = valid_spec.clone();
    extra_field["unexpected_key"] = json!(123);
    assert!(Rig::decode(&build_vxrig(&extra_field, &valid_payload)).is_err());

    // Truncated payload.
    assert!(Rig::decode(&valid_bytes[..valid_bytes.len() - 4]).is_err());

    // Non-strictly-increasing axis knots.
    let mut bad_knots = valid_spec.clone();
    bad_knots["fields"][0]["axes"][0]["knots"] = json!([0.0, 0.0, 1.0]);
    assert!(Rig::decode(&build_vxrig(&bad_knots, &valid_payload)).is_err());

    // Reserved parts[0] must be empty string.
    let mut bad_parts = valid_spec.clone();
    bad_parts["parts"][0] = json!("non_empty");
    assert!(Rig::decode(&build_vxrig(&bad_parts, &valid_payload)).is_err());
}

#[test]
fn decode_rejects_overlay_tile_index_overflow() {
    let (mut spec, mut payload) = sample_fixture_parts();
    let table_offset = spec["overlays"][0]["offset"].as_u64().unwrap() as usize;
    let tile_count = spec["overlays"][0]["tile_count"].as_u64().unwrap() as u32;

    // Overwrite sample 1 tile index with `tile_count` (out of range 0..tile_count).
    payload[table_offset + 4..table_offset + 8].copy_from_slice(&tile_count.to_le_bytes());
    let bytes = build_vxrig(&spec, &payload);
    assert!(
        Rig::decode(&bytes).is_err(),
        "tile index >= tile_count must fail decode"
    );

    // Also reject when tile_count is 0.
    spec["overlays"][0]["tile_count"] = json!(0);
    assert!(Rig::decode(&build_vxrig(&spec, &payload)).is_err());
}

#[test]
fn outer_and_inner_displacements_compose_and_respect_bounds() {
    let rig = decode_sample_rig();
    assert_eq!(rig.size(), [3, 3]);
    assert_eq!(rig.local(), [0, 0, 3, 3]);
    assert_eq!(rig.step(), 1);
    assert_eq!(rig.asset(), TEST_ASSET);

    let mut actor = Actor::new(Arc::clone(&rig));

    // Out-of-bounds queries must return errors.
    assert!(actor.sample([3, 0]).is_err());
    assert!(actor.sample([0, 3]).is_err());
    assert!(actor.locate([3, 1]).is_err());
    assert!(actor.project(&pixel_key(TEST_ASSET, 3, 0)).is_err());

    // Rest pose matches raw source pixels.
    assert_eq!(actor.sample([0, 1]).unwrap(), [80, 90, 100, 255]);
    assert_eq!(actor.sample([1, 1]).unwrap(), [110, 120, 130, 255]);
    assert_eq!(actor.sample([2, 1]).unwrap(), [140, 150, 160, 255]);

    // Outer +1 and inner +1: screen (0,1) -> intermediate (1,1) -> source (2,1).
    let mut controls = Values::new();
    controls.insert("ch_outer".into(), 1.0);
    controls.insert("ch_inner".into(), 1.0);
    actor.pose(&controls).expect("apply valid combined pose");

    assert_eq!(
        actor.sample([0, 1]).unwrap(),
        [140, 150, 160, 255],
        "outer + inner inverse shift must fetch source (2,1) at screen (0,1)"
    );

    // Screen (2,1) samples intermediate (3,1), which is outside canvas -> transparent.
    assert_eq!(actor.sample([2, 1]).unwrap(), [0, 0, 0, 0]);
}

#[test]
fn overlay_occludes_opaque_pixels_and_skips_transparent_source() {
    let rig = decode_sample_rig();
    let mut actor = Actor::new(Arc::clone(&rig));

    let mut controls = Values::new();
    controls.insert("ch_cover".into(), 1.0);
    actor.pose(&controls).expect("enable overlay");

    // Opaque source pixel (1,1) is covered by overlay "ov_a" [210, 50, 30, 255].
    assert_eq!(actor.sample([1, 1]).unwrap(), [210, 50, 30, 255]);

    // Transparent source pixel (0,0) must skip overlay and remain transparent.
    assert_eq!(actor.sample([0, 0]).unwrap(), [0, 0, 0, 0]);

    // Locate on occluded pixel reports overlay and must not fabricate or leak covered source.
    let hit = actor.locate([1, 1]).expect("locate occluded pixel");
    assert_eq!(hit.rgba, [210, 50, 30, 255]);
    assert_eq!(hit.overlay.as_deref(), Some("ov_a"));
    assert!(
        hit.sources.is_empty(),
        "fully opaque overlay must not return covered source"
    );

    // Project on covered source pixel reports occluded, not visible, and no sample pixel.
    let proj = actor
        .project(&pixel_key(TEST_ASSET, 1, 1))
        .expect("project occluded pixel");
    assert!(!proj.visible);
    assert_eq!(proj.sample_xy, None);
    assert_eq!(proj.occluded_by.as_deref(), Some("ov_a"));
    assert_eq!(proj.part, "part_b");

    // Project on transparent source pixel is not visible and has no sample pixel.
    let transparent_proj = actor
        .project(&pixel_key(TEST_ASSET, 0, 0))
        .expect("project transparent pixel");
    assert!(!transparent_proj.visible);
    assert_eq!(transparent_proj.sample_xy, None);
}

#[test]
fn project_and_locate_track_identity_under_displacement() {
    let rig = decode_sample_rig();
    let mut actor = Actor::new(Arc::clone(&rig));

    let mut controls = Values::new();
    controls.insert("ch_outer".into(), 1.0);
    controls.insert("ch_inner".into(), 1.0);
    actor.pose(&controls).expect("pose");

    let key = pixel_key(TEST_ASSET, 2, 1);
    let proj = actor.project(&key).expect("project displaced pixel");
    assert!(proj.visible);
    assert_eq!(proj.sample_xy, Some([0, 1]));
    assert_eq!(proj.occluded_by, None);
    assert_eq!(proj.part, "part_b");
    assert!(
        (proj.xy[0] - 0.0).abs() < 1e-3,
        "expected x~0, got {}",
        proj.xy[0]
    );
    assert!(
        (proj.xy[1] - 1.0).abs() < 1e-3,
        "expected y~1, got {}",
        proj.xy[1]
    );
    assert!(proj.residual < 1e-3);

    let sample_xy = proj.sample_xy.expect("visible projection has sample_xy");
    let hit = actor
        .locate(sample_xy)
        .expect("locate displaced screen pixel");
    assert_eq!(hit.overlay, None);
    assert_eq!(hit.rgba, [140, 150, 160, 255]);
    assert_eq!(hit.sources.len(), 1);
    assert_eq!(hit.sources[0].key, key);
    assert_eq!(hit.sources[0].part, "part_b");
    assert!((hit.sources[0].weight - 1.0).abs() < 1e-3);
}

#[test]
fn stable_identity_paint_and_actor_instance_isolation() {
    let rig = decode_sample_rig();
    let mut actor_a = Actor::new(Arc::clone(&rig));
    let actor_b = Actor::new(Arc::clone(&rig));

    let key = pixel_key(TEST_ASSET, 2, 1);
    let rev_before = actor_a.revision();
    let painted_rgb = [12, 34, 56];

    actor_a.paint(&key, painted_rgb).expect("paint pixel");
    assert!(actor_a.revision() > rev_before);

    // Pose actor_a so source (2,1) moves to screen (0,1).
    let mut controls = Values::new();
    controls.insert("ch_outer".into(), 1.0);
    controls.insert("ch_inner".into(), 1.0);
    actor_a.pose(&controls).expect("pose actor_a");

    assert_eq!(actor_a.sample([0, 1]).unwrap(), [12, 34, 56, 255]);

    // actor_b and shared rig source remain completely isolated and untouched.
    assert_eq!(actor_b.revision(), rev_before);
    assert_eq!(actor_b.sample([2, 1]).unwrap(), [140, 150, 160, 255]);
    assert_eq!(actor_b.sample([0, 1]).unwrap(), [80, 90, 100, 255]);
    let src_idx = (3 + 2) * 4;
    assert_eq!(&rig.source()[src_idx..src_idx + 4], &[140, 150, 160, 255]);
}

#[test]
fn rejects_3d_surface_element_and_wrong_asset() {
    let rig = decode_sample_rig();
    let mut actor = Actor::new(Arc::clone(&rig));

    let surface_key = ParticleKey {
        asset: TEST_ASSET.to_string(),
        element: Element::Surface {
            patch: "p0".to_string(),
            point_id: "pt0".to_string(),
        },
    };
    assert!(actor.project(&surface_key).is_err());
    assert!(actor.paint(&surface_key, [1, 2, 3]).is_err());

    let wrong_asset_key = pixel_key(
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        1,
        1,
    );
    assert!(actor.project(&wrong_asset_key).is_err());
    assert!(actor.paint(&wrong_asset_key, [1, 2, 3]).is_err());
}

#[test]
fn invalid_controls_error_without_polluting_state() {
    let rig = decode_sample_rig();
    let mut actor = Actor::new(Arc::clone(&rig));

    let mut valid = Values::new();
    valid.insert("ch_outer".into(), 1.0);
    actor.pose(&valid).expect("set initial valid pose");
    let controls_before = actor.controls().clone();
    let pixel_before = actor.sample([0, 1]).unwrap();

    // Unknown channel name.
    let mut bad_name = Values::new();
    bad_name.insert("no_such_channel".into(), 0.5);
    assert!(actor.pose(&bad_name).is_err());
    assert_eq!(actor.controls(), &controls_before);
    assert_eq!(actor.sample([0, 1]).unwrap(), pixel_before);

    // Non-finite value.
    let mut bad_nan = Values::new();
    bad_nan.insert("ch_outer".into(), f32::NAN);
    assert!(actor.pose(&bad_nan).is_err());
    assert_eq!(actor.controls(), &controls_before);
    assert_eq!(actor.sample([0, 1]).unwrap(), pixel_before);

    // Driver rejects unknown preset without mutating its values.
    let mut driver = Driver::new(Arc::clone(&rig));
    let mut good_intent = Intent {
        amount: 1.0,
        ..Intent::default()
    };
    good_intent.weights.insert("preset_a".into(), 1.0);
    let expected_vals = driver.set(good_intent).expect("valid driver set");

    let mut bad_intent = Intent {
        amount: 1.0,
        ..Intent::default()
    };
    bad_intent.weights.insert("missing_preset".into(), 1.0);
    assert!(driver.set(bad_intent).is_err());
    assert_eq!(driver.values(), expected_vals);
}

#[test]
fn driver_preset_transition_interruption_and_spring_decay() {
    let rig = decode_sample_rig();
    let mut driver = Driver::new(Arc::clone(&rig));

    // Start transitioning toward preset_a (ch_outer = 1.0) over 0.4s.
    let mut to_a = Intent {
        amount: 1.0,
        transition: 0.4,
        ..Intent::default()
    };
    to_a.weights.insert("preset_a".into(), 1.0);
    driver.set(to_a).expect("start transition to preset_a");

    let mid = driver.step(0.2).expect("step halfway");
    let mid_outer = mid["ch_outer"];
    assert!(
        mid_outer > 0.1 && mid_outer < 0.9,
        "expected mid-transition value between 0 and 1, got {mid_outer}"
    );

    // Interrupt mid-transition and redirect to preset_b (ch_outer = -1.0).
    let mut to_b = Intent {
        amount: 1.0,
        transition: 0.4,
        ..Intent::default()
    };
    to_b.weights.insert("preset_b".into(), 1.0);
    let interrupted = driver.set(to_b).expect("interrupt toward preset_b");
    assert!(
        (interrupted["ch_outer"] - mid_outer).abs() < 1e-3,
        "interrupting transition must not snap back to rest"
    );

    // Step until transition completes.
    let mut final_vals = BTreeMap::new();
    for _ in 0..20 {
        final_vals = driver.step(0.05).expect("step toward preset_b");
    }
    assert!(
        (final_vals["ch_outer"] - (-1.0)).abs() < 1e-3,
        "expected convergence to preset_b (-1.0), got {}",
        final_vals["ch_outer"]
    );

    // Spring excitation via wind, followed by decay after wind returns to 0.
    let wind_on = Intent {
        amount: 1.0,
        wind: 1.0,
        ..Intent::default()
    };
    driver.set(wind_on).expect("enable wind");
    let mut peak = 0.0_f32;
    for _ in 0..15 {
        let vals = driver.step(1.0 / 30.0).expect("step with wind");
        peak = peak.max(vals["ch_spring"].abs());
    }
    assert!(
        peak > 0.1,
        "spring channel should respond to wind, peak={peak}"
    );

    let wind_off = Intent {
        amount: 1.0,
        wind: 0.0,
        ..Intent::default()
    };
    driver.set(wind_off).expect("disable wind");
    let mut settled = peak;
    for _ in 0..60 {
        let vals = driver.step(1.0 / 30.0).expect("step decay");
        settled = vals["ch_spring"].abs();
    }
    assert!(
        settled < peak * 0.25,
        "spring should decay after excitation stops: peak={peak}, settled={settled}"
    );
}

#[test]
fn grid_address_bridge_round_trip_and_rejects_mismatches() {
    use voxlet_format::grid::GridAddress;

    let rig = decode_sample_rig();
    let key = pixel_key(TEST_ASSET, 2, 1);

    let address = rig
        .grid_address(&key, "abc", 0)
        .expect("convert pixel key to GridAddress");
    assert_eq!(
        address,
        GridAddress::Part {
            rig_id: "abc".to_string(),
            part: "part_b".to_string(),
            frame: 0,
            id: 5,
        }
    );

    let round_trip = rig
        .from_grid_address(&address, "abc", 0)
        .expect("convert GridAddress back to ParticleKey");
    assert_eq!(round_trip, key);

    // Reject mismatched rig_id.
    assert!(rig.from_grid_address(&address, "other_rig", 0).is_err());

    // Reject mismatched frame.
    assert!(rig.from_grid_address(&address, "abc", 1).is_err());

    // Reject mismatched part for the pixel id.
    let wrong_part = GridAddress::Part {
        rig_id: "abc".to_string(),
        part: "part_a".to_string(),
        frame: 0,
        id: 5,
    };
    assert!(rig.from_grid_address(&wrong_part, "abc", 0).is_err());

    // Reject non-Part GridAddress variant.
    let asset_addr = GridAddress::Asset {
        card_id: "abc".to_string(),
        frame: 0,
        id: 5,
    };
    assert!(rig.from_grid_address(&asset_addr, "abc", 0).is_err());

    // Reject wrong asset in ParticleKey.
    let wrong_asset = pixel_key(
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
        2,
        1,
    );
    assert!(rig.grid_address(&wrong_asset, "abc", 0).is_err());
}

#[test]
fn project_sample_xy_falls_back_to_3x3_neighbor_and_handles_no_hit() {
    let key = pixel_key(TEST_ASSET, 1, 1);

    // Case 1: Center pixel (1,1) has alpha=1 while right/down/bottom-right neighbors are
    // transparent. Under uniform outer shift [0.4, 0.35], continuous projection is (0.6, 0.65)
    // and nearest rounded pixel (1,1) evaluates alpha = round(0.39 * 1) = 0, so sample_xy must
    // fall back to the closest contributing opaque neighbor (0,1).
    let (spec, mut payload) = sample_fixture_parts();
    // (1,1) -> alpha = 1
    payload[(3 + 1) * 4 + 3] = 1;
    // (2,1), (1,2), (2,2) -> alpha = 0
    for (x, y) in [(2usize, 1usize), (1, 2), (2, 2)] {
        let base = (y * 3 + x) * 4;
        payload[base..base + 4].copy_from_slice(&[0, 0, 0, 0]);
    }
    let rig =
        Arc::new(Rig::decode(&build_vxrig(&spec, &payload)).expect("decode neighbor fixture"));
    let mut actor = Actor::new(rig);
    actor.outer.fill([0.4, 0.35]);

    assert_eq!(
        actor.sample([1, 1]).expect("sample nearest rounded pixel")[3],
        0,
        "nearest rounded pixel (1,1) must be transparent to exercise 3x3 fallback"
    );

    let proj = actor.project(&key).expect("project center pixel");
    assert!((proj.xy[0] - 0.6).abs() < 1e-3, "got x={}", proj.xy[0]);
    assert!((proj.xy[1] - 0.65).abs() < 1e-3, "got y={}", proj.xy[1]);
    assert!(proj.visible);
    assert_eq!(proj.sample_xy, Some([0, 1]));

    let hit = actor
        .locate(proj.sample_xy.expect("neighbor sample_xy"))
        .expect("locate fallback neighbor");
    assert!(hit.rgba[3] > 0);
    assert!(
        hit.sources.iter().any(|c| c.key == key && c.weight > 0.0),
        "fallback sample_xy must contain key contribution"
    );

    // Case 2: All neighbors transparent so no screen pixel has alpha > 0 -> sample_xy is None
    // and visible is false even though source alpha is 1.
    let (spec_empty, mut payload_empty) = sample_fixture_parts();
    for y in 0..3usize {
        for x in 0..3usize {
            let base = (y * 3 + x) * 4;
            if (x, y) == (1, 1) {
                payload_empty[base + 3] = 1;
            } else {
                payload_empty[base..base + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    let rig_empty = Arc::new(
        Rig::decode(&build_vxrig(&spec_empty, &payload_empty)).expect("decode empty fixture"),
    );
    let mut actor_empty = Actor::new(rig_empty);
    actor_empty.outer.fill([0.4, 0.35]);

    let proj_empty = actor_empty
        .project(&key)
        .expect("project isolated faint pixel");
    assert_eq!(proj_empty.sample_xy, None);
    assert!(!proj_empty.visible);
}

#[test]
fn project_sample_xy_skips_semitransparent_overlay_dominated_pixel() {
    let key = pixel_key(TEST_ASSET, 2, 1);

    // Pose shifts source (2,1) to intermediate q_actual=(1.4, 1.0) and screen p=(1.4, 1.0),
    // with overlay "ov_a" at alpha=0.8 on [0,0,2,2]. At q_actual, bilinear overlay alpha is
    // 0.6 * 0.8 = 0.48 (< 0.5), so the source is not occluded. At rounded screen pixel (1,1),
    // overlay alpha is 0.8 (>= 0.5) so locate reports overlay "ov_a" while still retaining
    // non-zero source weight from (2,1).
    let mut controls = Values::new();
    controls.insert("ch_inner".into(), 0.6);
    controls.insert("ch_cover".into(), 0.8);

    // Case 1: Rounded pixel (1,1) is dominated by the semi-transparent overlay, so sample_xy
    // must skip it and fall back to the non-overlay-dominated contributing neighbor (2,1).
    let rig = decode_sample_rig();
    let mut actor = Actor::new(rig);
    actor.pose(&controls).expect("apply inner shift and cover");

    let rounded_hit = actor.locate([1, 1]).expect("locate rounded screen pixel");
    assert!(rounded_hit.rgba[3] > 0);
    assert_eq!(rounded_hit.overlay.as_deref(), Some("ov_a"));
    assert!(
        rounded_hit
            .sources
            .iter()
            .any(|c| c.key == key && c.weight > 0.0),
        "semi-transparent overlay pixel must still retain underlying source contribution"
    );

    let proj = actor.project(&key).expect("project shifted pixel");
    assert!((proj.xy[0] - 1.4).abs() < 1e-3, "got x={}", proj.xy[0]);
    assert!((proj.xy[1] - 1.0).abs() < 1e-3, "got y={}", proj.xy[1]);
    assert_eq!(proj.occluded_by, None);
    assert!(proj.visible);
    assert_eq!(proj.sample_xy, Some([2, 1]));

    let fallback_hit = actor
        .locate(proj.sample_xy.expect("fallback sample_xy"))
        .expect("locate non-overlay neighbor");
    assert!(fallback_hit.rgba[3] > 0);
    assert_eq!(fallback_hit.overlay, None);
    assert!(
        fallback_hit
            .sources
            .iter()
            .any(|c| c.key == key && c.weight > 0.0),
        "fallback sample_xy must contain key contribution without overlay dominance"
    );

    // Case 2: Reduce (2,1) source alpha to 1 so neighbor (2,1) rounds to transparent
    // (0.4 * 1 -> 0) while rounded pixel (1,1) stays overlay-dominated with non-zero source
    // contribution. With no clean neighbor left, sample_xy must be None and visible false.
    let (spec, mut payload) = sample_fixture_parts();
    payload[(3 + 2) * 4 + 3] = 1;
    let rig_no_clean = Arc::new(
        Rig::decode(&build_vxrig(&spec, &payload)).expect("decode faint overlay neighbor fixture"),
    );
    let mut actor_no_clean = Actor::new(rig_no_clean);
    actor_no_clean
        .pose(&controls)
        .expect("apply inner shift and cover");

    let rounded_faint_hit = actor_no_clean
        .locate([1, 1])
        .expect("locate rounded faint pixel");
    assert!(rounded_faint_hit.rgba[3] > 0);
    assert_eq!(rounded_faint_hit.overlay.as_deref(), Some("ov_a"));
    assert!(
        rounded_faint_hit
            .sources
            .iter()
            .any(|c| c.key == key && c.weight > 0.0),
        "overlay-dominated pixel must still retain faint underlying source contribution"
    );
    assert_eq!(
        actor_no_clean
            .sample([2, 1])
            .expect("sample faint neighbor")[3],
        0,
        "only non-overlay neighbor must round to transparent"
    );

    let proj_no_clean = actor_no_clean
        .project(&key)
        .expect("project pixel with no non-overlay neighbor");
    assert_eq!(proj_no_clean.occluded_by, None);
    assert_eq!(proj_no_clean.sample_xy, None);
    assert!(!proj_no_clean.visible);
}
