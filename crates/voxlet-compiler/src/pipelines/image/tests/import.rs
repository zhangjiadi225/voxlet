use crate::entity::Representation;
use crate::pipelines::image::{IdentityImport, LayerInput, SourceLayer};
use crate::pipelines::sprite::parts::LiveArt;
use serde_json::{json, Value};
use voxlet_format::LayerSampling;

fn hex_plane(size: [u32; 2], pixels: &[([u32; 2], &str)]) -> String {
    let mut cells = vec!["00000000"; size[0] as usize * size[1] as usize];
    for &([x, y], hex) in pixels {
        cells[y as usize * size[0] as usize + x as usize] = hex;
    }
    cells.concat()
}

fn parse(spec: Value) -> LayerInput {
    serde_json::from_value(spec).unwrap()
}

fn live_front(imported: &IdentityImport) -> &LiveArt {
    let Representation::Pixels(front) = &imported.split().candidate.representations["front"] else {
        panic!("expected front pixel representation");
    };
    front.live.as_ref().expect("expected live front art")
}

fn layer(part: &str, input_index: usize, origin: [u16; 2], samples: &[[u16; 2]]) -> SourceLayer {
    SourceLayer {
        part: part.into(),
        input_index,
        origin,
        samples: samples.to_vec(),
    }
}

#[test]
fn image_and_mask_partial_splits() {
    let img = hex_plane(
        [4, 2],
        &[
            ([2, 0], "e02020ff"),
            ([3, 0], "2040e0ff"),
            ([1, 1], "e02020ff"),
            ([2, 1], "e42420ff"),
            ([3, 1], "2040e0ff"),
        ],
    );
    let imp = parse(json!({
        "kind": "image", "image": img, "seed": [2, 0], "tolerance": 10, "pivot": [1.5, 1.25],
    }))
    .from_hex_identity("actor".into(), "MIT".into(), [4, 2])
    .unwrap();
    assert_eq!(
        imp.layers(),
        &[
            layer("layer0", 0, [3, 0], &[[3, 0], [3, 1]]),
            layer("target", 0, [1, 0], &[[2, 0], [1, 1], [2, 1]]),
        ]
    );
    let live = live_front(&imp);
    assert_eq!(live.layers[0].sampling, LayerSampling::Nearest);
    assert_eq!(
        live.layers
            .iter()
            .map(|l| (l.part.as_str(), l.pivot))
            .collect::<Vec<_>>(),
        vec![("layer0", [2.5, 1.0]), ("target", [1.5, 1.25])]
    );
    assert_eq!(
        (live.tiles["layer0"].origin, live.tiles["target"].origin),
        ([3, 0], [1, 0])
    );

    let masked_img = hex_plane(
        [4, 2],
        &[
            ([1, 0], "cc4422ff"),
            ([2, 0], "2288ccff"),
            ([3, 0], "2288ccff"),
            ([1, 1], "cc4422ff"),
            ([3, 1], "44aa66ff"),
        ],
    );
    let mask = hex_plane(
        [4, 2],
        &[
            ([0, 0], "ffffffff"),
            ([2, 0], "ffffffff"),
            ([3, 0], "ffffffff"),
        ],
    );
    let imp =
        parse(json!({"kind": "mask", "image": masked_img, "mask": mask, "pivot": [3.0, 0.5]}))
            .from_hex_identity("masked".into(), String::new(), [4, 2])
            .unwrap();
    assert_eq!(
        imp.layers(),
        &[
            layer("layer0", 0, [1, 0], &[[1, 0], [1, 1], [3, 1]]),
            layer("target", 0, [2, 0], &[[2, 0], [3, 0]]),
        ]
    );
    let live = live_front(&imp);
    assert_eq!(
        live.layers
            .iter()
            .map(|l| (l.part.as_str(), l.pivot))
            .collect::<Vec<_>>(),
        vec![("layer0", [2.5, 1.0]), ("target", [3.0, 0.5])]
    );
    assert_eq!(
        (live.tiles["layer0"].origin, live.tiles["target"].origin),
        ([1, 0], [2, 0])
    );
}

#[test]
fn segments_named_target_order_pivots_mask_and_excluded_fill() {
    let size = [4, 2];
    let root_img = hex_plane(
        size,
        &[
            ([0, 0], "aa2222ff"),
            ([1, 0], "cc3333ff"),
            ([1, 1], "dd4444ff"),
        ],
    );
    let root_mask = hex_plane(
        size,
        &[
            ([0, 0], "00000040"),
            ([1, 0], "000000ff"),
            ([1, 1], "000000ff"),
        ],
    );
    let root_fill = hex_plane(size, &[([0, 0], "888888ff"), ([1, 0], "777777ff")]);
    // Real segment named `target` under `layer0` overlaps `[1, 1]` and must not auto-split.
    let target_img = hex_plane(size, &[([1, 1], "22aa44ff"), ([3, 0], "33bb55ff")]);
    let target_fill = hex_plane(size, &[([2, 1], "666666ff")]);
    let accent_img = hex_plane(size, &[([2, 1], "2244ddff")]);

    let imp = parse(json!({
        "kind": "segments",
        "parts": [
            {"id": "layer0", "role": "root", "pivot": [1.0, 1.5], "image": root_img,
             "mask": root_mask, "channel": "alpha", "fill": root_fill},
            {"id": "target", "role": "limb", "parent": "layer0", "pivot": [3.0, 0.5],
             "image": target_img, "fill": target_fill},
            {"id": "accent", "role": "detail", "parent": "target", "pivot": [2.5, 1.0],
             "image": accent_img},
        ],
    }))
    .from_hex_identity("rig".into(), "MIT".into(), size)
    .unwrap();
    assert_eq!(
        imp.layers(),
        &[
            layer("layer0", 0, [1, 0], &[[1, 0], [1, 1]]),
            layer("target", 1, [1, 0], &[[3, 0], [1, 1]]),
            layer("accent", 2, [2, 1], &[[2, 1]]),
        ]
    );
    let parts = &imp.split().candidate.parts;
    assert_eq!(parts["layer0"].parent, None);
    assert_eq!(parts["target"].parent.as_deref(), Some("layer0"));
    assert_eq!(parts["accent"].parent.as_deref(), Some("target"));

    // Fill remains inferred on dots but is excluded from samples and front tiles.
    let counts = imp.split().source_point_counts();
    assert_eq!(
        (counts["layer0"]["inferred"], counts["target"]["inferred"]),
        (1, 1)
    );
    assert!(!counts["accent"].contains_key("inferred"));

    let live = live_front(&imp);
    assert_eq!(
        live.layers
            .iter()
            .map(|l| (l.part.as_str(), l.pivot))
            .collect::<Vec<_>>(),
        vec![
            ("layer0", [1.0, 1.5]),
            ("target", [3.0, 0.5]),
            ("accent", [2.5, 1.0])
        ]
    );
    assert_eq!(live.tiles["layer0"].origin, [1, 0]);
    assert_eq!(live.tiles["layer0"].rgba([4, 2]).unwrap().0, 1);
    assert_eq!(
        (live.tiles["target"].origin, live.tiles["accent"].origin),
        ([1, 0], [2, 1])
    );
}

#[test]
fn opt_in_rejects_tiled_inferred_only_and_empty_split_owner() {
    let solid = hex_plane([2, 1], &[([0, 0], "112233ff"), ([1, 0], "445566ff")]);
    let empty = hex_plane([2, 1], &[]);
    let fill = hex_plane([2, 1], &[([0, 0], "aaaaaaff")]);
    let full_mask = hex_plane([2, 1], &[([0, 0], "ffffffff"), ([1, 0], "ffffffff")]);

    for spec in [
        json!({"kind": "segments", "parts": [{"id": "base", "role": "root", "image": solid, "tile_size": 1}]}),
        json!({"kind": "segments", "parts": [
            {"id": "base", "role": "root", "image": solid},
            {"id": "top", "role": "detail", "parent": "base", "image": empty, "fill": fill},
        ]}),
    ] {
        let input = parse(spec);
        assert!(input
            .from_hex("stage".into(), String::new(), [2, 1])
            .is_ok());
        assert!(input
            .from_hex_identity("stage".into(), String::new(), [2, 1])
            .is_err());
    }

    let empty_owner = parse(json!({"kind": "mask", "image": solid, "mask": full_mask}));
    assert!(empty_owner
        .from_hex_identity("stage".into(), String::new(), [2, 1])
        .is_err());
}
