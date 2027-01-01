//! Contract tests for `voxlet_sim::particle_rig::editing` and `DriverState` persistence.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::particle_rig::{Driver, Element, Intent, ParticleKey, Rig, Values};

use super::{
    check_key, part_keys, pick, source_color, upsert, validate_layers, Color, DriverState, Editor,
    History, Layer, Motion, Scope, Shape, Wave,
};

const MAGIC: &[u8; 8] = b"VXLRIG01";
const TEST_ASSET: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const OTHER_ASSET: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const W: u32 = 32;
const H: u32 = 32;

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
    // Tile 0 is transparent pass-through, followed by solid 8x8 tiles.
    payload.resize(payload.len() + 8 * 8 * 4, 0);
    for &rgba in tiles {
        for _ in 0..64 {
            payload.extend_from_slice(&rgba);
        }
    }
    (table_offset, tiles_offset, 1 + tiles.len())
}

/// Builds a self-contained 32x32 `.vxrig` with a 4px transparent border, two owners
/// (`part_left` for x in 4..16 and `part_right` for x in 16..28), dark/bright halves
/// in `part_left` for tint checks, a semi-transparent pixel at (8, 12), an outer
/// shift field, an occluding overlay over (20..24, 12..16), presets, and a spring.
fn build_test_rig(asset: &str, with_spring: bool) -> Arc<Rig> {
    let mut payload = Vec::new();
    let mut owners = Vec::with_capacity((W * H) as usize);

    for y in 0..H {
        for x in 0..W {
            let in_bounds = (4..28).contains(&x) && (4..28).contains(&y);
            if !in_bounds {
                payload.extend_from_slice(&[0, 0, 0, 0]);
                owners.push(0u16);
            } else if x < 16 {
                let alpha = if x == 8 && y == 12 { 180 } else { 255 };
                let lum = if y < 16 { 40 } else { 200 };
                payload.extend_from_slice(&[lum, lum, lum, alpha]);
                owners.push(1u16);
            } else {
                payload.extend_from_slice(&[80, 120, 160, 255]);
                owners.push(2u16);
            }
        }
    }
    for owner in owners {
        payload.extend_from_slice(&owner.to_le_bytes());
    }

    let outer_offset = push_field_block(
        &mut payload,
        &[(-512, 0), (0, 0), (512, 0)],
        W as usize,
        H as usize,
    );
    let (ov_table, ov_tiles, ov_tile_count) =
        push_overlay_data(&mut payload, &[0, 1], &[[220, 40, 20, 255]]);

    let springs = if with_spring {
        json!([
            {
                "channel": "ch_spring",
                "omega": 10.0,
                "zeta": 0.4,
                "terms": [
                    { "source": "$wind", "order": 0, "absolute": false, "gain": 1.0 }
                ]
            }
        ])
    } else {
        json!([])
    };

    let spec = json!({
        "asset": asset,
        "size": [W, H],
        "local": [0, 0, W, H],
        "step": 1,
        "parts": ["", "part_left", "part_right"],
        "channels": {
            "ch_outer": [-1.0, 1.0],
            "ch_cover": [0.0, 1.0],
            "ch_spring": [-1.0, 1.0]
        },
        "fields": [
            {
                "local": false,
                "rect": [0, 0, W, H],
                "axes": [{ "channel": "ch_outer", "knots": [-1.0, 0.0, 1.0] }],
                "offset": outer_offset
            }
        ],
        "overlays": [
            {
                "label": "ov_mask",
                "rect": [20, 12, 4, 4],
                "axes": [{ "channel": "ch_cover", "knots": [0.0, 1.0] }],
                "offset": ov_table,
                "tiles": ov_tiles,
                "tile_count": ov_tile_count
            }
        ],
        "presets": {
            "pose_pos": { "ch_outer": 1.0 },
            "pose_neg": { "ch_outer": -1.0 }
        },
        "visemes": {},
        "springs": springs
    });

    let bytes = build_vxrig(&spec, &payload);
    Arc::new(Rig::decode(&bytes).expect("decode 32x32 editing fixture"))
}

fn pixel_key(asset: &str, x: u32, y: u32) -> ParticleKey {
    ParticleKey {
        asset: asset.to_string(),
        element: Element::Pixel { x, y },
    }
}

fn color_layer(x: u32, y: u32, radius: f32, color: Color) -> Layer {
    Layer {
        key: pixel_key(TEST_ASSET, x, y),
        radius,
        color: Some(color),
        shape: None,
        motion: None,
    }
}

#[test]
fn color_scopes_tint_alpha_preservation_and_restore() {
    let rig = build_test_rig(TEST_ASSET, true);
    let mut editor = Editor::new(Arc::clone(&rig));
    let token = Arc::clone(editor.actor().token());

    // Point scope edits only the addressed pixel, preserves non-255 alpha, and works while hidden.
    let semi_key = pixel_key(TEST_ASSET, 8, 12);
    let hidden_key = pixel_key(TEST_ASSET, 21, 13);
    let mut cover_on = Values::new();
    cover_on.insert("ch_cover".into(), 1.0);
    editor.evaluate(&cover_on, 0.0).expect("enable overlay");
    assert!(
        pick(editor.actor(), [21, 13]).is_err(),
        "occluded screen pixel must be rejected by pick"
    );

    let rev0 = editor.actor().revision();
    editor
        .set_layers(vec![
            color_layer(
                8,
                12,
                12.0,
                Color {
                    rgb: [10, 200, 30],
                    scope: Scope::Point,
                    mix: 1.0,
                    tint: false,
                },
            ),
            color_layer(
                21,
                13,
                12.0,
                Color {
                    rgb: [250, 150, 50],
                    scope: Scope::Point,
                    mix: 1.0,
                    tint: false,
                },
            ),
        ])
        .expect("apply point layers");
    assert!(editor.actor().revision() > rev0);
    assert_eq!(
        source_color(editor.actor(), &semi_key).unwrap(),
        [10, 200, 30, 180]
    );
    assert_eq!(
        source_color(editor.actor(), &pixel_key(TEST_ASSET, 9, 12)).unwrap(),
        [40, 40, 40, 255]
    );
    assert_eq!(
        source_color(editor.actor(), &hidden_key).unwrap(),
        [250, 150, 50, 255]
    );

    // Brush scope affects nearby pixels in the same owner only, leaving far same-part pixels
    // and adjacent other-owner pixels untouched.
    editor
        .set_layers(vec![color_layer(
            14,
            15,
            12.0,
            Color {
                rgb: [240, 20, 20],
                scope: Scope::Brush,
                mix: 1.0,
                tint: false,
            },
        )])
        .expect("apply brush layer");
    let brush_center = source_color(editor.actor(), &pixel_key(TEST_ASSET, 14, 15)).unwrap();
    let brush_near = source_color(editor.actor(), &pixel_key(TEST_ASSET, 12, 15)).unwrap();
    let brush_far = source_color(editor.actor(), &pixel_key(TEST_ASSET, 4, 4)).unwrap();
    let other_owner_adj = source_color(editor.actor(), &pixel_key(TEST_ASSET, 16, 15)).unwrap();
    assert_eq!(brush_center, [240, 20, 20, 255]);
    assert!(
        brush_near[0] > 40,
        "nearby same-part pixel should be blended"
    );
    assert_eq!(
        brush_far,
        [40, 40, 40, 255],
        "out-of-radius pixel must remain unchanged"
    );
    assert_eq!(
        other_owner_adj,
        [80, 120, 160, 255],
        "brush must not cross into another owner"
    );

    // Part scope with tint preserves shadow contrast while leaving the other owner untouched.
    editor
        .set_layers(vec![color_layer(
            10,
            10,
            12.0,
            Color {
                rgb: [200, 100, 50],
                scope: Scope::Part,
                mix: 1.0,
                tint: true,
            },
        )])
        .expect("apply tinted part layer");
    let dark_tinted = source_color(editor.actor(), &pixel_key(TEST_ASSET, 4, 4)).unwrap();
    let bright_tinted = source_color(editor.actor(), &pixel_key(TEST_ASSET, 15, 27)).unwrap();
    let right_untouched = source_color(editor.actor(), &pixel_key(TEST_ASSET, 20, 20)).unwrap();
    assert!(
        bright_tinted[0] > dark_tinted[0],
        "tint must preserve dark vs bright shadow contrast: dark={dark_tinted:?}, bright={bright_tinted:?}"
    );
    assert_eq!(dark_tinted[3], 255);
    assert_eq!(bright_tinted[3], 255);
    assert_eq!(right_untouched, [80, 120, 160, 255]);

    // Clearing layers restores exact source colors, never mutates Rig, and keeps actor token.
    editor.set_layers(Vec::new()).expect("clear layers");
    assert_eq!(editor.actor().rgba(), rig.source());
    assert!(Arc::ptr_eq(&token, editor.actor().token()));
}

#[test]
fn shape_non_cumulative_cross_part_warp_and_reverse_lookup() {
    let rig = build_test_rig(TEST_ASSET, true);
    let mut editor = Editor::new(Arc::clone(&rig));
    let neutral_outer = editor.actor().outer().to_vec();

    // Anchor near the boundary between part_left and part_right so warp crosses into part_right.
    let anchor = pixel_key(TEST_ASSET, 15, 16);
    let right_neighbor = pixel_key(TEST_ASSET, 17, 16);
    let shape_layer = Layer {
        key: anchor.clone(),
        radius: 16.0,
        color: None,
        shape: Some(Shape {
            offset: [3.0, -2.0],
            scale: [1.0, 1.0],
            angle: 0.0,
        }),
        motion: None,
    };

    editor
        .set_layers(vec![shape_layer.clone()])
        .expect("apply shape");
    let proj_first = editor.actor().project(&anchor).expect("project anchor");
    assert!(proj_first.visible);
    assert!(
        proj_first.xy[0] > 16.5,
        "expected +x shift, got {:?}",
        proj_first.xy
    );
    assert!(
        proj_first.xy[1] < 15.0,
        "expected -y shift, got {:?}",
        proj_first.xy
    );

    let proj_right = editor
        .actor()
        .project(&right_neighbor)
        .expect("project neighbor in other part");
    assert!(
        (proj_right.xy[0] - 17.0).abs() > 0.5,
        "shape warp is spatial and should affect nearby pixels across part boundaries"
    );

    // Reverse lookup at projected sample_xy agrees with identity and rejects transparent border.
    let sample_xy = proj_first.sample_xy.expect("visible anchor has sample_xy");
    let picked = pick(editor.actor(), sample_xy).expect("pick displaced pixel");
    assert_eq!(picked.asset, TEST_ASSET);
    let hit = editor
        .actor()
        .locate(sample_xy)
        .expect("locate displaced pixel");
    assert!(hit
        .sources
        .iter()
        .any(|c| c.key == anchor && c.weight > 0.0));
    assert!(pick(editor.actor(), [0, 0]).is_err());

    // Repeated evaluate / set_layers must never accumulate displacement.
    let outer_once = editor.actor().outer().to_vec();
    let neutral_controls = Values::new();
    for step in 0..4 {
        editor
            .evaluate(&neutral_controls, f64::from(step))
            .expect("repeated evaluate");
    }
    editor
        .set_layers(vec![shape_layer])
        .expect("re-apply same shape");
    assert_eq!(editor.actor().outer(), outer_once.as_slice());

    // Clearing layers restores neutral outer grid and rest projection.
    editor.set_layers(Vec::new()).expect("clear shape");
    assert_eq!(editor.actor().outer(), neutral_outer.as_slice());
    let rest = editor.actor().project(&anchor).expect("project rest");
    assert!((rest.xy[0] - 15.0).abs() < 1e-3 && (rest.xy[1] - 16.0).abs() < 1e-3);
}

#[test]
fn motion_time_oscillators_channel_driver_and_time_guards() {
    let rig = build_test_rig(TEST_ASSET, true);
    let mut editor = Editor::new(Arc::clone(&rig));
    let key = pixel_key(TEST_ASSET, 10, 16);
    let neutral = Values::new();

    // Sine oscillator: advancing time with unchanged controls must rebuild base and oscillate.
    editor
        .set_layers(vec![Layer {
            key: key.clone(),
            radius: 16.0,
            color: None,
            shape: None,
            motion: Some(Motion {
                amplitude: [3.0, 0.0],
                hz: 1.0,
                phase: 0.0,
                kind: Wave::Sine,
                channel: None,
            }),
        }])
        .expect("apply sine motion");

    editor.evaluate(&neutral, 0.0).expect("t=0");
    let x0 = editor.actor().project(&key).unwrap().xy[0];
    editor.evaluate(&neutral, 0.25).expect("t=0.25");
    let x_q1 = editor.actor().project(&key).unwrap().xy[0];
    editor.evaluate(&neutral, 0.75).expect("t=0.75");
    let x_q3 = editor.actor().project(&key).unwrap().xy[0];
    assert!((x0 - 10.0).abs() < 0.25);
    assert!((x_q1 - x0).abs() > 1.5, "quarter-cycle must displace");
    assert!(
        (x_q1 - x0) * (x_q3 - x0) < -1.0,
        "opposite phases must displace in opposite directions: x0={x0}, q1={x_q1}, q3={x_q3}"
    );
    assert!((editor.time() - 0.75).abs() < 1e-9);

    // Orbit oscillator moves across both axes over time.
    editor
        .set_layers(vec![Layer {
            key: key.clone(),
            radius: 16.0,
            color: None,
            shape: None,
            motion: Some(Motion {
                amplitude: [2.5, 2.5],
                hz: 1.0,
                phase: 0.0,
                kind: Wave::Orbit,
                channel: None,
            }),
        }])
        .expect("apply orbit motion");
    editor.evaluate(&neutral, 0.0).expect("orbit t=0");
    let p0 = editor.actor().project(&key).unwrap().xy;
    editor.evaluate(&neutral, 0.25).expect("orbit t=0.25");
    let p1 = editor.actor().project(&key).unwrap().xy;
    assert!((p1[0] - p0[0]).abs() > 1.0 && (p1[1] - p0[1]).abs() > 1.0);

    // Channel-driven motion replaces time oscillator with named live channel value.
    editor
        .set_layers(vec![Layer {
            key: key.clone(),
            radius: 16.0,
            color: None,
            shape: None,
            motion: Some(Motion {
                amplitude: [0.0, 3.0],
                hz: 1.0,
                phase: 0.0,
                kind: Wave::Sine,
                channel: Some("ch_outer".into()),
            }),
        }])
        .expect("apply channel motion");

    editor.evaluate(&neutral, 0.0).expect("channel 0");
    let y_zero = editor.actor().project(&key).unwrap().xy[1];

    let mut pos = Values::new();
    pos.insert("ch_outer".into(), 1.0);
    editor.evaluate(&pos, 0.0).expect("channel +1 t=0");
    let y_pos_t0 = editor.actor().project(&key).unwrap().xy[1];
    editor.evaluate(&pos, 0.25).expect("channel +1 t=0.25");
    let y_pos_t1 = editor.actor().project(&key).unwrap().xy[1];

    let mut neg = Values::new();
    neg.insert("ch_outer".into(), -1.0);
    editor.evaluate(&neg, 0.0).expect("channel -1");
    let y_neg = editor.actor().project(&key).unwrap().xy[1];

    assert!((y_pos_t0 - y_zero).abs() > 1.5);
    assert!(
        (y_pos_t0 - y_pos_t1).abs() < 1e-4,
        "channel motion must not drift with time"
    );
    assert!((y_pos_t0 - y_zero) * (y_neg - y_zero) < -1.0);

    // Invalid timestamps are rejected without mutating editor time.
    let saved_time = editor.time();
    assert!(editor.evaluate(&neutral, -0.1).is_err());
    assert!(editor.evaluate(&neutral, f64::NAN).is_err());
    assert!(editor.evaluate(&neutral, 1e9 + 1.0).is_err());
    assert_eq!(editor.time(), saved_time);
}

#[test]
fn history_undo_redo_branching_and_upsert() {
    let rig = build_test_rig(TEST_ASSET, true);
    let mut history = History::new();
    assert!(history.layers().is_empty());
    assert!(!history.can_undo());
    assert!(!history.can_redo());
    assert!(history.undo().is_err());
    assert!(history.redo().is_err());

    let layer_a = color_layer(
        8,
        8,
        12.0,
        Color {
            rgb: [255, 0, 0],
            scope: Scope::Point,
            mix: 1.0,
            tint: false,
        },
    );
    let layer_a_updated = color_layer(
        8,
        8,
        12.0,
        Color {
            rgb: [0, 255, 0],
            scope: Scope::Point,
            mix: 1.0,
            tint: false,
        },
    );
    let layer_b = color_layer(
        20,
        20,
        12.0,
        Color {
            rgb: [0, 0, 255],
            scope: Scope::Point,
            mix: 1.0,
            tint: false,
        },
    );

    // Upsert appends new keys, replaces matching keys in place, and rejects duplicates.
    let stack1 = upsert(&rig, history.layers(), vec![layer_a.clone()]).expect("upsert A");
    let stack2 = upsert(
        &rig,
        &stack1,
        vec![layer_b.clone(), layer_a_updated.clone()],
    )
    .expect("upsert B + replace A");
    assert_eq!(stack2, vec![layer_a_updated.clone(), layer_b.clone()]);
    assert!(upsert(
        &rig,
        &stack1,
        vec![layer_a.clone(), layer_a_updated.clone()]
    )
    .is_err());

    // Commit ignores equal stack, supports undo/redo, and drops redo branch on new commit.
    history.commit(&rig, stack1.clone()).expect("commit 1");
    history
        .commit(&rig, stack1.clone())
        .expect("ignore equal commit");
    history.commit(&rig, stack2.clone()).expect("commit 2");
    assert!(history.can_undo());
    assert!(!history.can_redo());

    history.undo().expect("undo to stack1");
    assert_eq!(history.layers(), stack1.as_slice());
    assert!(history.can_undo());
    assert!(history.can_redo());
    history
        .validate(&rig)
        .expect("history with redo branch is valid");

    history.undo().expect("undo to empty");
    assert!(history.layers().is_empty());
    assert!(!history.can_undo());

    history.redo().expect("redo to stack1");
    assert_eq!(history.layers(), stack1.as_slice());

    // Branch from stack1 to a new stack C: redo branch (stack2) must be discarded.
    let stack_c = vec![layer_b];
    history
        .commit(&rig, stack_c.clone())
        .expect("branch commit C");
    assert!(!history.can_redo());
    assert_eq!(history.layers(), stack_c.as_slice());
    history.undo().expect("undo C back to stack1");
    assert_eq!(history.layers(), stack1.as_slice());
}

#[test]
fn cross_identity_rejection_validation_limits_and_malformed_json() {
    let rig = build_test_rig(TEST_ASSET, true);

    // Cross-identity, surface, out-of-bounds, and transparent background keys are rejected.
    let bad_keys = [
        pixel_key(OTHER_ASSET, 8, 8),
        ParticleKey {
            asset: TEST_ASSET.to_string(),
            element: Element::Surface {
                patch: "p0".into(),
                point_id: "pt0".into(),
            },
        },
        pixel_key(TEST_ASSET, W, 8),
        pixel_key(TEST_ASSET, 0, 0),
    ];
    let editor = Editor::new(Arc::clone(&rig));
    for key in &bad_keys {
        assert!(
            check_key(&rig, key).is_err(),
            "check_key must reject {key:?}"
        );
        assert!(source_color(editor.actor(), key).is_err());
        let layer = Layer {
            key: key.clone(),
            radius: 12.0,
            color: Some(Color {
                rgb: [1, 2, 3],
                scope: Scope::Point,
                mix: 1.0,
                tint: false,
            }),
            shape: None,
            motion: None,
        };
        assert!(layer.validate(&rig).is_err());
    }

    // Empty layer, out-of-range parameters, displacement budget, and unknown motion channel.
    let valid_key = pixel_key(TEST_ASSET, 10, 10);
    let invalid_layers = [
        Layer {
            key: valid_key.clone(),
            radius: 12.0,
            color: None,
            shape: None,
            motion: None,
        },
        color_layer(
            10,
            10,
            11.9,
            Color {
                rgb: [1, 2, 3],
                scope: Scope::Point,
                mix: 1.0,
                tint: false,
            },
        ),
        color_layer(
            10,
            10,
            12.0,
            Color {
                rgb: [1, 2, 3],
                scope: Scope::Point,
                mix: 1.1,
                tint: false,
            },
        ),
        Layer {
            key: valid_key.clone(),
            radius: 12.0,
            color: None,
            shape: Some(Shape {
                offset: [0.0, 0.0],
                scale: [1.3, 1.0],
                angle: 0.0,
            }),
            motion: None,
        },
        Layer {
            key: valid_key.clone(),
            radius: 12.0,
            color: None,
            shape: Some(Shape {
                offset: [3.0, 0.0],
                scale: [1.0, 1.0],
                angle: 0.0,
            }),
            motion: Some(Motion {
                amplitude: [2.0, 0.0], // 3.0 + 2.0 = 5.0 > 12.0 * 0.35 (4.2)
                hz: 1.0,
                phase: 0.0,
                kind: Wave::Sine,
                channel: None,
            }),
        },
        Layer {
            key: valid_key,
            radius: 16.0,
            color: None,
            shape: None,
            motion: Some(Motion {
                amplitude: [1.0, 0.0],
                hz: 1.0,
                phase: 0.0,
                kind: Wave::Sine,
                channel: Some("missing_channel".into()),
            }),
        },
    ];
    for layer in &invalid_layers {
        assert!(layer.validate(&rig).is_err(), "must reject {layer:?}");
    }

    // Duplicate keys and >64 simultaneous layers are rejected; 64 unique layers are allowed.
    let mut sixty_four = Vec::with_capacity(64);
    for i in 0..64u32 {
        let x = 4 + (i % 12);
        let y = 4 + (i / 12);
        sixty_four.push(color_layer(
            x,
            y,
            12.0,
            Color {
                rgb: [10, 20, 30],
                scope: Scope::Point,
                mix: 1.0,
                tint: false,
            },
        ));
    }
    assert!(validate_layers(&rig, &sixty_four).is_ok());
    let mut sixty_five = sixty_four.clone();
    sixty_five.push(color_layer(
        20,
        20,
        12.0,
        Color {
            rgb: [10, 20, 30],
            scope: Scope::Point,
            mix: 1.0,
            tint: false,
        },
    ));
    assert!(validate_layers(&rig, &sixty_five).is_err());
    assert!(validate_layers(&rig, &[sixty_four[0].clone(), sixty_four[0].clone()]).is_err());

    // Serde defaults and deny_unknown_fields wire checks.
    let defaulted: Layer = serde_json::from_value(json!({
        "key": { "asset": TEST_ASSET, "element": { "kind": "pixel", "x": 10, "y": 10 } },
        "radius": 20.0,
        "color": { "rgb": [10, 20, 30], "scope": "point" },
        "shape": {},
        "motion": { "amplitude": [1.0, 0.0], "hz": 1.0 }
    }))
    .expect("deserialize defaulted layer");
    assert_eq!(defaulted.color.as_ref().unwrap().mix, 1.0);
    assert!(!defaulted.color.as_ref().unwrap().tint);
    assert_eq!(defaulted.shape.as_ref().unwrap().scale, [1.0, 1.0]);
    assert_eq!(defaulted.motion.as_ref().unwrap().kind, Wave::Sine);
    assert_eq!(defaulted.motion.as_ref().unwrap().channel, None);
    assert!(serde_json::from_value::<Layer>(json!({
        "key": { "asset": TEST_ASSET, "element": { "kind": "pixel", "x": 10, "y": 10 } },
        "radius": 20.0,
        "color": { "rgb": [10, 20, 30], "scope": "point", "unknown": true }
    }))
    .is_err());

    // Malformed History (out-of-range cursor or invalid redo entry) must fail validate without panicking.
    let mut hist = History::new();
    hist.commit(&rig, vec![sixty_four[0].clone()])
        .expect("commit valid");
    hist.undo().expect("move commit to redo branch");
    let bad_redo_json = serde_json::to_string(&hist)
        .expect("serialize history")
        .replace(TEST_ASSET, OTHER_ASSET);
    if let Ok(bad_redo) = serde_json::from_str::<History>(&bad_redo_json) {
        assert!(
            bad_redo.validate(&rig).is_err(),
            "validate must reject invalid layers inside the redo branch"
        );
    }

    let mut hist_val = serde_json::to_value(&hist).expect("serialize history to value");
    if let Some(obj) = hist_val.as_object_mut() {
        for v in obj.values_mut() {
            if v.is_u64() {
                *v = json!(9999);
            }
        }
    }
    if let Ok(mut bad_hist) = serde_json::from_value::<History>(hist_val) {
        assert!(bad_hist.validate(&rig).is_err());
        let _ = bad_hist.layers();
        let _ = bad_hist.can_undo();
        let _ = bad_hist.can_redo();
        let _ = bad_hist.undo();
        let _ = bad_hist.redo();
    }
}

#[test]
fn driver_state_json_round_trip_and_mismatch_rejection() {
    let rig = build_test_rig(TEST_ASSET, true);
    let mut driver = Driver::new(Arc::clone(&rig));

    let mut intent = Intent {
        amount: 1.0,
        wind: 0.9,
        transition: 0.6,
        ..Intent::default()
    };
    intent.weights.insert("pose_pos".into(), 1.0);
    driver.set(intent).expect("start transition with wind");
    for _ in 0..4 {
        driver.step(0.05).expect("step into mid-transition");
    }

    let state: DriverState = driver.snapshot();
    let wire = serde_json::to_string(&state).expect("serialize DriverState");
    let decoded: DriverState = serde_json::from_str(&wire).expect("deserialize DriverState");

    let mut restored = Driver::restore(Arc::clone(&rig), decoded).expect("restore driver");
    assert_eq!(restored.values(), driver.values());
    for _ in 0..10 {
        assert_eq!(
            restored.step(0.05).expect("step restored"),
            driver.step(0.05).expect("step original")
        );
    }

    // Reject unknown JSON fields and rig/spring topology mismatch on restore.
    let mut tampered = serde_json::to_value(&state).expect("state to value");
    tampered
        .as_object_mut()
        .expect("DriverState object")
        .insert("unexpected".into(), json!(1));
    assert!(serde_json::from_value::<DriverState>(tampered).is_err());

    let no_spring_rig = build_test_rig(TEST_ASSET, false);
    assert!(Driver::restore(no_spring_rig, state).is_err());
}

#[test]
fn part_keys_selects_deterministic_high_alpha_part_samples() {
    let rig = build_test_rig(TEST_ASSET, true);
    let keys = part_keys(&rig);
    assert_eq!(keys, part_keys(&rig), "part_keys must be deterministic");
    assert_eq!(keys.len(), 2);
    assert!(!keys.contains_key(""));

    let left = keys.get("part_left").expect("part_left sample");
    let [lx, ly] = check_key(&rig, left).expect("valid part_left key");
    assert!((4..16).contains(&lx) && (4..28).contains(&ly));

    let right = keys.get("part_right").expect("part_right sample");
    let [rx, ry] = check_key(&rig, right).expect("valid part_right key");
    assert!((16..28).contains(&rx) && (4..28).contains(&ry));

    let editor = Editor::new(Arc::clone(&rig));
    assert_eq!(source_color(editor.actor(), left).unwrap()[3], 255);
    assert_eq!(source_color(editor.actor(), right).unwrap()[3], 255);
}
