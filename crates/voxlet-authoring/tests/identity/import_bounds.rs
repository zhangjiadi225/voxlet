use serde_json::{json, Value};
use voxlet_authoring::portable::Request;

// 3x2 RGBA8 raw hex planes (row-major, 6 pixels each).
const EMPTY: &str = "000000000000000000000000000000000000000000000000";
const INK: &str = "ff0000ff000000000000ffff000000000000000000000000"; // (0,0), (2,0)
const AT_1_1: &str = "00000000000000000000000000000000ff0000ff00000000"; // (1,1)
const AT_0_0_AND_1_1: &str = "00ff00ff0000000000000000000000000000ffff00000000"; // (0,0), (1,1)
const AT_2_0: &str = "00000000000000000000ffff000000000000000000000000"; // (2,0)
const MASK_0_0: &str = "ffffffff0000000000000000000000000000000000000000"; // (0,0)

fn run(payload: Value) -> Result<Value, String> {
    serde_json::from_value::<Request>(payload)
        .map_err(|e| e.to_string())?
        .run()
        .map(|out| out.result)
}

fn import(layers: &[&str], regions: Value) -> Result<Value, String> {
    run(json!({
        "op": "identity_import", "entity_id": "bounds", "size": [3, 2],
        "input": {"kind": "layers", "layers": layers}, "regions": regions
    }))
}

#[test]
fn rejected_regions_bounds_overlaps_duplicates_and_null_rect() {
    let cases = [
        ("empty", json!([])),
        ("not_array", json!({"part": "layer0", "group": "a"})),
        (
            "unknown_field",
            json!([{"part": "layer0", "group": "a", "extra": true}]),
        ),
        ("missing_group", json!([{"part": "layer0"}])),
        ("missing_part", json!([{"group": "a"}])),
        (
            "short_rect",
            json!([{"part": "layer0", "group": "a", "rect": [0, 0, 1]}]),
        ),
        (
            "negative_rect",
            json!([{"part": "layer0", "group": "a", "rect": [-1, 0, 1, 1]}]),
        ),
        // Explicit null must error rather than silently selecting the whole layer.
        (
            "null_rect",
            json!([{"part": "layer0", "group": "a", "rect": null}]),
        ),
        (
            "whitespace_name",
            json!([{"part": "layer0", "group": "   "}]),
        ),
        (
            "zero_width",
            json!([{"part": "layer0", "group": "a", "rect": [0, 0, 0, 1]}]),
        ),
        (
            "zero_height",
            json!([{"part": "layer0", "group": "a", "rect": [0, 0, 1, 0]}]),
        ),
        (
            "right_overflow",
            json!([{"part": "layer0", "group": "a", "rect": [2, 0, 2, 1]}]),
        ),
        (
            "bottom_overflow",
            json!([{"part": "layer0", "group": "a", "rect": [0, 1, 1, 2]}]),
        ),
        (
            "x_overflow",
            json!([{"part": "layer0", "group": "a", "rect": [u32::MAX, 0, 1, 1]}]),
        ),
        (
            "y_overflow",
            json!([{"part": "layer0", "group": "a", "rect": [0, u32::MAX, 1, 1]}]),
        ),
        (
            "unknown_part",
            json!([{"part": "layer9", "group": "a", "rect": [0, 0, 1, 1]}]),
        ),
        (
            "overlap_rects",
            json!([{"part": "layer0", "group": "a", "rect": [1, 0, 2, 1]}, {"part": "layer0", "group": "b", "rect": [2, 0, 1, 1]}]),
        ),
        (
            "overlap_full",
            json!([{"part": "layer0", "group": "a"}, {"part": "layer0", "group": "b", "rect": [0, 0, 1, 1]}]),
        ),
        (
            "dup_matched",
            json!([{"part": "layer0", "group": "dup", "rect": [0, 0, 1, 1]}, {"part": "layer0", "group": "dup", "rect": [2, 0, 1, 1]}]),
        ),
        (
            "dup_both_miss",
            json!([{"part": "layer0", "group": "dup", "rect": [0, 1, 1, 1]}, {"part": "layer0", "group": "dup", "rect": [2, 1, 1, 1]}]),
        ),
    ];
    for (name, regions) in cases {
        assert!(import(&[INK], regions).is_err(), "case `{name}` must fail");
    }
    assert!(run(json!({"op": "identity_import", "entity_id": "bounds", "size": [3, 2], "input": {"kind": "layers", "layers": [INK]}})).is_err());
    // Rect is validated against the sampled canvas (2x1 at max_edge=2), not raw 3x2.
    let err = run(json!({
        "op": "identity_import", "entity_id": "bounds", "size": [3, 2],
        "input": {"kind": "layers", "layers": ["ff0000ff".repeat(6)], "max_edge": 2},
        "regions": [{"part": "layer0", "group": "oob", "rect": [2, 0, 1, 1]}]
    }))
    .unwrap_err();
    assert!(
        err.contains("exceeds sampled canvas"),
        "unexpected error: {err}"
    );
}

#[test]
fn valid_edge_cases_and_legacy_split() {
    // Rects intersecting only at transparent (1, 0) stay valid with distinct addresses.
    let shared = import(
        &[INK],
        json!([
            {"part": "layer0", "group": "a", "rect": [0, 0, 2, 1]},
            {"part": "layer0", "group": "b", "rect": [1, 0, 2, 1]}
        ]),
    )
    .unwrap();
    let groups = &shared["identity_import"]["tables"][0]["links"]["groups"];
    assert_eq!(groups[0]["id"], "a");
    assert_eq!(groups[0]["cells"], json!([[0, 0]]));
    assert_eq!(groups[0]["particles"][0]["point_id"], "p0_0");
    assert_eq!(groups[1]["id"], "b");
    assert_eq!(groups[1]["cells"], json!([[2, 0]]));
    assert_eq!(groups[1]["particles"][0]["point_id"], "p2_0");
    assert_eq!(shared["identity_import"]["unconfirmed"], json!([]));

    // Transparent-only rect is unconfirmed with no table.
    let miss = import(
        &[INK],
        json!([{"part": "layer0", "group": "empty", "rect": [0, 1, 3, 1]}]),
    )
    .unwrap();
    let r = &miss["identity_import"];
    assert_eq!(r["confirmed"], false);
    assert_eq!(r["tables"], json!([]));
    assert_eq!(r["unconfirmed"][0]["group"], "empty");
    assert_eq!(r["unconfirmed"][0]["reason"], "no_visible_ink");

    // Two layers with the same xy and group name stay independent with distinct origins.
    let two = import(
        &[AT_1_1, AT_0_0_AND_1_1],
        json!([
            {"part": "layer0", "group": "badge", "rect": [1, 1, 1, 1]},
            {"part": "layer1", "group": "badge", "rect": [1, 1, 1, 1]}
        ]),
    )
    .unwrap();
    let r = &two["identity_import"];
    assert_eq!(r["layers"][0]["origin"], json!([1, 1]));
    assert_eq!(r["layers"][1]["origin"], json!([0, 0]));
    assert_eq!(r["tables"][0]["part"], "layer0");
    assert_eq!(r["tables"][1]["part"], "layer1");
    assert_eq!(
        r["tables"][0]["links"]["groups"][0]["cells"],
        json!([[0, 0]])
    );
    assert_eq!(
        r["tables"][1]["links"]["groups"][0]["cells"],
        json!([[1, 1]])
    );
    assert_eq!(
        r["tables"][0]["links"]["groups"][0]["particles"][0]["point_id"],
        "p1_1"
    );
    assert_eq!(
        r["tables"][1]["links"]["groups"][0]["particles"][0]["point_id"],
        "p1_1"
    );

    // Fully transparent layers are skipped while preserving input_index and rejecting skipped names.
    let planes = [EMPTY, AT_1_1, EMPTY, AT_2_0];
    let skip = import(
        &planes,
        json!([{"part": "layer1", "group": "a"}, {"part": "layer3", "group": "b"}]),
    )
    .unwrap();
    let r = &skip["identity_import"];
    assert_eq!(r["layers"][0]["part"], "layer1");
    assert_eq!(r["layers"][0]["input_index"], 1);
    assert_eq!(r["layers"][1]["part"], "layer3");
    assert_eq!(r["layers"][1]["input_index"], 3);
    assert_eq!(
        r["tables"][0]["links"]["groups"][0]["particles"][0]["point_id"],
        "p1_1"
    );
    assert_eq!(
        r["tables"][1]["links"]["groups"][0]["particles"][0]["point_id"],
        "p2_0"
    );
    assert!(import(&planes, json!([{"part": "layer0", "group": "a"}])).is_err());
    assert!(import(&planes, json!([{"part": "layer2", "group": "a"}])).is_err());

    // Legacy split rejects regions and omits identity_import.
    assert!(run(json!({"op": "split", "entity_id": "legacy", "size": [3, 2], "input": {"kind": "layers", "layers": [INK]}, "regions": [{"part": "layer0", "group": "all"}]})).is_err());
    let split = run(json!({"op": "split", "entity_id": "legacy", "size": [3, 2], "input": {"kind": "layers", "layers": [INK]}})).unwrap();
    assert!(split.get("identity_import").is_none());
}

#[test]
fn segments_exclude_masked_fill_from_identity_tables() {
    let out = run(json!({
        "op": "identity_import", "entity_id": "seg", "size": [3, 2],
        "input": {"kind": "segments", "parts": [{
            "id": "body", "role": "layer", "image": INK, "mask": MASK_0_0, "fill": AT_2_0
        }]},
        "regions": [
            {"part": "body", "group": "ink"},
            {"part": "body", "group": "fill_only", "rect": [2, 0, 1, 1]}
        ]
    }))
    .unwrap();
    let r = &out["identity_import"];
    assert!(r["layers"][0]["excluded"].as_u64().unwrap() > 0);
    let groups = r["tables"][0]["links"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["id"], "ink");
    assert_eq!(groups[0]["cells"], json!([[0, 0]]));
    assert_eq!(
        groups[0]["particles"],
        json!([{"kind": "point", "patch": "ink", "point_id": "p0_0"}])
    );
    assert_eq!(
        r["unconfirmed"],
        json!([{"part": "body", "group": "fill_only", "reason": "no_visible_ink"}])
    );
}
