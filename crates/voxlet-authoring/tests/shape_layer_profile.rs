use serde_json::{json, Value};
use voxlet_authoring::query::Query;
use voxlet_compiler::{
    entity::{Document, Representation, AUTHORING_VERSION},
    pipelines::sprite::parts::PngTile,
};

fn tile(width: u32, alpha: &[u8], origin: [u16; 2]) -> PngTile {
    let rgba: Vec<_> = alpha.iter().flat_map(|&a| [8, 9, 10, a]).collect();
    PngTile::from_rgba(width, alpha.len() as u32 / width, &rgba, origin).unwrap()
}

fn art(mask_origin: [u16; 2]) -> Document {
    let mark = tile(
        8,
        &[0, 1, 255, 0, 42, 200, 0, 255, 0, 0, 0, 0, 5, 0, 0, 0],
        [2, 2],
    );
    let stencil = tile(5, &[1, 0, 0, 128, 255], mask_origin);
    serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION,"entity_id":"stencil",
        "parts":{"mark":{"role":"mark"},"window":{"role":"window","parent":"mark"}},
        "representations":{"front":{"kind":"pixels","canvas":[12,6],"live":{
            "tiles":{"ink":mark,"cutout":stencil},
            "layers":[
                {"part":"mark","pivot":[0,0],"frames":["ink"],"mask":"window"},
                {"part":"window","pivot":[4,1],"frames":["cutout"],"mask_only":true}
            ]}}}
    }))
    .unwrap()
}

fn measure(doc: &Document, input: Value) -> Result<Value, String> {
    let query: Query = serde_json::from_value(json!({
        "op":"shape_math","revision":doc.revision().unwrap(),
        "task":{"kind":"layer_profile","input":input}
    }))
    .unwrap();
    let result = query.with_products(doc, &Default::default(), |_| panic!("no playback needed"))?;
    Ok(result["evidence"].clone())
}

#[test]
fn rest_support_keeps_gaps_offsets_soft_edges_and_separate_mask_ownership() {
    let doc = art([3, 2]);
    let result = measure(&doc, json!({"rep":"front","part":"mark","rows":[3,0,2]})).unwrap();
    assert_eq!(result["tile"], "ink");
    assert_eq!(result["origin"], json!([2, 2]));
    assert_eq!(result["size"], json!([8, 2]));
    assert_eq!(result["mask"]["part"], "window");
    assert_eq!(result["mask"]["origin"], json!([3, 2]));
    let source = &result["source"];
    assert_eq!(source["nonzero_pixels"], 6);
    assert_eq!(source["bounds"], json!([3, 2, 7, 2]));
    assert_eq!(
        source["rows"],
        json!([
            {"y":3,"spans":[[6,7]]},{"y":0,"spans":[]},
            {"y":2,"spans":[[3,5],[6,8],[9,10]]}
        ])
    );
    assert!((source["alpha_mass_px"].as_f64().unwrap() - 758. / 255.).abs() < 1e-12);
    let masked = &result["masked"];
    assert_eq!(result["excluded_pixels"], 3);
    assert_eq!(masked["bounds"], json!([3, 2, 5, 1]));
    assert_eq!(masked["nonzero_pixels"], 3);
    assert_eq!(masked["rows"][2]["spans"], json!([[3, 4], [6, 8]]));
    // A support sample with two one-byte alphas survives mathematically.
    assert!((masked["alpha_mass_px"].as_f64().unwrap() - 56377. / 65025.).abs() < 1e-12);

    let stencil = measure(&doc, json!({"rep":"front","part":"window"})).unwrap();
    assert_eq!(stencil["mask_only"], true);
    assert_eq!(stencil["mask_consumers"], json!(["mark"]));
    assert_eq!(stencil["source"]["nonzero_pixels"], 3);
    assert_eq!(stencil["source"]["rows"], json!([]));
    assert!(stencil.get("masked").is_none());
}

#[test]
fn optional_row_minimum_checks_actual_mask_products_without_changing_ink() {
    let doc = art([3, 2]);
    let request = |n| {
        measure(
            &doc,
            json!({"rep":"front","part":"mark","rows":[2,3,5],"row_alpha_min":n}),
        )
    };
    let raw = measure(&doc, json!({"rep":"front","part":"mark","rows":[2,3,5]})).unwrap();
    assert!(raw.get("row_alpha_min").is_none());
    assert!(raw["source"]["rows"][0].get("spans_at_min").is_none());
    // Mask product 42 * 128 / 255 = 21.08 passes 21 but fails 22.
    let mut filtered = request(21).unwrap();
    assert_eq!(filtered["row_alpha_min"], 21);
    assert_eq!(
        filtered["source"]["rows"][0]["spans_at_min"],
        json!([[4, 5], [6, 8], [9, 10]])
    );
    assert_eq!(
        filtered["masked"]["rows"][0]["spans_at_min"],
        json!([[6, 8]])
    );
    assert_eq!(filtered["source"]["rows"][1]["spans_at_min"], json!([]));
    assert_eq!(filtered["source"]["rows"][2]["spans_at_min"], json!([]));
    assert_eq!(
        request(22).unwrap()["masked"]["rows"][0]["spans_at_min"],
        json!([[7, 8]])
    );
    assert_eq!(
        request(1).unwrap()["masked"]["rows"][0]["spans_at_min"],
        json!([[6, 8]])
    );
    assert_eq!(
        request(255).unwrap()["source"]["rows"][0]["spans_at_min"],
        json!([[4, 5], [9, 10]])
    );
    assert!(request(0).is_err());
    filtered.as_object_mut().unwrap().remove("row_alpha_min");
    for key in ["source", "masked"] {
        for row in filtered[key]["rows"].as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("spans_at_min");
        }
    }
    assert_eq!(filtered, raw);
}

#[test]
fn empty_intersection_has_no_bounds_and_invalid_rows_fail() {
    let doc = art([3, 5]);
    let request = |rows: &[u16]| measure(&doc, json!({"rep":"front","part":"mark","rows":rows}));
    let result = request(&[2]).unwrap();
    assert_eq!(result["excluded_pixels"], 6);
    assert!(result["masked"]["bounds"].is_null());
    assert_eq!(result["masked"]["rows"][0]["spans"], json!([]));
    assert!(request(&[2, 2]).unwrap_err().contains("duplicate"));
    assert!(request(&[6]).unwrap_err().contains("outside canvas"));
}

#[test]
fn dense_alternating_support_is_bounded_by_requested_output_not_only_png_size() {
    let mut doc = art([3, 2]);
    let Some(Representation::Pixels(art)) = doc.representations.get_mut("front") else {
        unreachable!()
    };
    let width = u16::MAX;
    let height = 33;
    art.canvas = [width, height];
    let alpha: Vec<_> = (0..usize::from(width) * usize::from(height))
        .map(|i| if i % 2 == 0 { 255 } else { 0 })
        .collect();
    art.live
        .as_mut()
        .unwrap()
        .tiles
        .insert("ink".into(), tile(u32::from(width), &alpha, [0, 0]));
    let summary = measure(&doc, json!({"rep":"front","part":"mark"})).unwrap();
    assert_eq!(summary["source"]["bounds"], json!([0, 0, width, height]));
    let rows: Vec<_> = (0..height).collect();
    assert!(
        measure(&doc, json!({"rep":"front","part":"mark","rows":rows}))
            .unwrap_err()
            .contains("budget")
    );
}
