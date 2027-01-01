use serde_json::{json, Value};
use voxlet_authoring::portable::{capabilities, Request};
use voxlet_compiler::entity::{Document, Representation, REST};

#[path = "identity/import_bounds.rs"]
mod bounds;
#[path = "identity/import_session.rs"]
mod session;

fn run(req: Value) -> Value {
    serde_json::from_value::<Request>(req)
        .unwrap()
        .run()
        .unwrap()
        .result
}

fn point(id: &str) -> Value {
    json!({"kind": "point", "patch": "ink", "point_id": id})
}

fn row2x2(blocks: [&str; 4]) -> String {
    blocks.map(|px| px.repeat(2)).concat().repeat(2)
}

#[test]
fn original_rgba_preserves_tight_origin_alpha_and_legacy_split() {
    assert_eq!(capabilities()["identity_import"], json!(true));
    // 6x5 plane: nonzero RGB behind alpha 0 at margins (0,0), (1,2) and hole (3,2);
    // visible ink spans x=2..=4, y=1..=3 (origin [2, 1], 3x3 tile) with two partial-alpha pixels.
    let hex = concat!(
        "deadbe00", "00000000", "00000000", "00000000", "00000000", "00000000", "00000000",
        "00000000", "102030ff", "40506080", "00000000", "00000000", "00000000", "feedfa00",
        "70809040", "baadf000", "00000000", "00000000", "00000000", "00000000", "00000000",
        "00000000", "a0b0c0ff", "00000000", "00000000", "00000000", "00000000", "00000000",
        "00000000", "00000000",
    );
    let input = json!({"kind": "layers", "layers": [hex]});
    let out = run(json!({
        "op": "identity_import", "entity_id": "sprite", "size": [6, 5], "input": input,
        "regions": [
            {"part": "layer0", "group": "body", "rect": [0, 0, 4, 3]},
            {"part": "layer0", "group": "corner", "rect": [4, 3, 2, 2]}
        ]
    }));

    let doc: Document = serde_json::from_value(out["candidate"].clone()).unwrap();
    assert_eq!(out["revision"], doc.revision().unwrap());
    assert_eq!(
        (&out["canvas"], &out["partial_alpha"]),
        (&json!([6, 5]), &json!(2))
    );

    let Representation::Pixels(front) = &doc.representations["front"] else {
        panic!("expected live front representation");
    };
    let live = front.live.as_ref().expect("expected live front tiles");
    let tile = &live.tiles[&live.layers[0].frames[0]];
    let (tw, th, _) = tile.rgba(front.canvas).unwrap();
    assert_eq!((front.canvas, tile.origin, tw, th), ([6, 5], [2, 1], 3, 3));

    let (frame, rgba) = doc
        .source_cells(
            "front",
            "layer0",
            REST,
            0,
            &[[0, 0], [1, 0], [0, 1], [2, 2]],
        )
        .unwrap();
    assert_eq!(frame, 0);
    assert_eq!(
        rgba,
        vec![
            [16, 32, 48, 255],
            [64, 80, 96, 128],
            [112, 128, 144, 64],
            [160, 176, 192, 255]
        ]
    );
    // Transparent holes (nonzero RGB at [1, 1] and empty [2, 0]) are never addressable ink.
    assert!(doc
        .source_cells("front", "layer0", REST, 0, &[[1, 1]])
        .is_err());
    assert!(doc
        .source_cells("front", "layer0", REST, 0, &[[2, 0]])
        .is_err());

    let report = &out["identity_import"];
    assert_eq!(report["layers"][0]["origin"], json!([2, 1]));
    assert_eq!(
        report["tables"][0]["links"],
        json!({"kind": "groups", "groups": [
            {"id": "body", "cells": [[0, 0], [1, 0], [0, 1]], "particles": [point("p2_1"), point("p3_1"), point("p2_2")]},
            {"id": "corner", "cells": [[2, 2]], "particles": [point("p4_3")]}
        ]})
    );

    // Legacy split omits front/revision/identity_import while producing identical dots.
    let legacy = run(json!({"op": "split", "entity_id": "sprite", "size": [6, 5], "input": input}));
    assert!(legacy.get("revision").is_none() && legacy.get("identity_import").is_none());
    assert!(legacy["candidate"]["representations"]
        .get("front")
        .is_none());
    assert_eq!(
        (
            &legacy["candidate"]["representations"]["dots"],
            &legacy["canvas"],
            &legacy["partial_alpha"],
            &legacy["source_point_counts"]
        ),
        (
            &out["candidate"]["representations"]["dots"],
            &out["canvas"],
            &out["partial_alpha"],
            &out["source_point_counts"]
        )
    );
}

#[test]
fn max_edge_resize_is_deterministic_and_suppresses_hidden_edge() {
    // 4x3 grid of 2x2 blocks (8x6 source) resized to 4x3; top/left edges carry nonzero RGB at alpha 0.
    let hex = [
        row2x2(["f1102000", "f2304000", "f3506000", "f4708000"]),
        row2x2(["f590a000", "123456ff", "23456780", "00000000"]),
        row2x2(["f6b0c000", "00000000", "00000000", "345678ff"]),
    ]
    .concat();
    let out = run(json!({
        "op": "identity_import", "entity_id": "scaled", "size": [8, 6],
        "input": {"kind": "layers", "layers": [hex], "max_edge": 4},
        "regions": [
            {"part": "layer0", "group": "row", "rect": [0, 1, 3, 1]},
            {"part": "layer0", "group": "tail", "rect": [3, 2, 1, 1]},
            {"part": "layer0", "group": "hidden_top", "rect": [0, 0, 4, 1]}
        ]
    }));

    assert_eq!(
        (&out["canvas"], &out["source_point_counts"]),
        (&json!([4, 3]), &json!({"layer0": {"ink": 3}}))
    );
    let report = &out["identity_import"];
    assert_eq!(
        (&report["source_size"], &report["canvas"]),
        (&json!([8, 6]), &json!([4, 3]))
    );
    assert_eq!(report["layers"][0]["origin"], json!([1, 1]));
    assert_eq!(
        report["unconfirmed"],
        json!([{"part": "layer0", "group": "hidden_top", "reason": "no_visible_ink"}])
    );

    let table = &report["tables"][0];
    assert_eq!(
        table["links"],
        json!({"kind": "groups", "groups": [
            {"id": "row", "cells": [[0, 0], [1, 0]], "particles": [point("p1_1"), point("p2_1")]},
            {"id": "tail", "cells": [[2, 1]], "particles": [point("p3_2")]}
        ]})
    );

    let lookup = |group: &str| {
        run(json!({
            "op": "query", "source": out["candidate"],
            "request": {"op": "identity", "table": table, "from": {"kind": "group", "id": group}}
        }))["evidence"]["identity"]
            .clone()
    };
    let row = lookup("row");
    assert_eq!(row["rgba"], json!([[18, 52, 86, 255], [35, 69, 103, 128]]));
    assert_eq!(
        (&row["materials"][0]["rgb"], &row["materials"][1]["rgb"]),
        (&json!([18, 52, 86]), &json!([35, 69, 103]))
    );
    let tail = lookup("tail");
    assert_eq!(
        (&tail["rgba"], &tail["materials"][0]["rgb"]),
        (&json!([[52, 86, 120, 255]]), &json!([52, 86, 120]))
    );
}
