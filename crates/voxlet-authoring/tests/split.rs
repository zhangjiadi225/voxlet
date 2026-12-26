use serde_json::{json, Value};
use voxlet_authoring::portable::Request;
use voxlet_compiler::{
    entity::{Document, Representation},
    pipelines::surface::SurfaceModel,
};

fn run(request: Value) -> Result<Value, String> {
    let request: Request = serde_json::from_value(request).map_err(|e| e.to_string())?;
    Ok(request.run()?.result)
}

fn split(size: [usize; 2], input: Value) -> Result<Value, String> {
    run(json!({"op":"split","size":size,"entity_id":"sample","input":input}))
}

fn dots(doc: &Document) -> &SurfaceModel {
    let Representation::Surface(model) = &doc.representations["dots"] else {
        panic!()
    };
    model
}

#[test]
fn image_seed_and_native_split_produce_the_same_editable_source() {
    let mut pixels = vec!["123456ff"; 49];
    for y in 2..5 {
        for x in 2..5 {
            pixels[y * 7 + x] = "f02014ff";
        }
    }
    pixels[0] = "f02014ff"; // disconnected sample in the same color
    pixels[1] = "12345631";
    let image = pixels.concat();
    let flat = split([7, 7], json!({"kind":"layers","layers":[image]})).unwrap();
    let seeded = split([7, 7], json!({"kind":"image","image":image,"seed":[3,3]})).unwrap();
    let edit = json!({"op":"split","part":"layer0","patch":"ink","seed":"p3_3"});
    let native = trial(&flat["candidate"], edit).unwrap();
    assert_eq!(native["candidate"], seeded["candidate"]);
    assert_eq!(
        seeded["candidate"]["representations"]
            .as_object()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(seeded["partial_alpha"], 1);
    assert_eq!(
        seeded["source_point_counts"],
        json!({"layer0":{"ink":40,"target_inferred":9},"target":{"ink":9}})
    );
    let doc: Document = serde_json::from_value(seeded["candidate"].clone()).unwrap();
    let nodes = &dots(&doc).nodes;
    assert!(nodes["layer0"].patches["ink"].point("p0_0").is_ok());
    assert_eq!(
        nodes["layer0"].patches["target_inferred"]
            .point("p3_3")
            .unwrap()
            .2
            .rgb,
        [18, 52, 86]
    );
    assert_eq!(
        nodes["target"].patches["ink"].point("p3_3").unwrap().2.rgb,
        [240, 32, 20]
    );

    // A second split, followed by an edit on the new child in the same draft.
    let nested=run(json!({"op":"trial","source":seeded["candidate"],"policy":{"rules":{}},
        "changes":[{"rep":"dots","ops":[
          {"op":"split","part":"target","patch":"ink","seed":"p3_3","radius":0.5,"new_part":"center"},
          {"op":"move_patch","part":"center","patch":"ink","delta":[-2,-5,0]}
        ]}]})).unwrap();
    let doc: Document = serde_json::from_value(nested["candidate"].clone()).unwrap();
    assert_eq!(doc.parts["center"].parent.as_deref(), Some("target"));
    assert_eq!(
        dots(&doc).nodes["center"].patches["ink"].center,
        [-2., -5., 0.]
    );
    assert!(dots(&doc).nodes["target"].patches["center_inferred"]
        .point("p3_3")
        .is_ok());
    doc.encode("dots").unwrap().decode().unwrap();
}

#[test]
fn external_masks_use_exact_particle_membership_and_a_shared_pivot() {
    let image = "103050ff".repeat(6);
    let flat = split([3, 2], json!({"kind":"layers","layers":[image]})).unwrap();
    let mask = "ffffffff000000ff000000ff000000ff000000ffffffffff";
    let masked = split(
        [3, 2],
        json!({"kind":"mask","image":image,"mask":mask,"pivot":[1,1]}),
    )
    .unwrap();
    let alpha = split(
        [3, 2],
        json!({"kind":"mask","image":image,"channel":"alpha","pivot":[1,1],
        "mask":"000000ff00000000000000000000000000000000000000ff"}),
    )
    .unwrap();
    let native=trial(&flat["candidate"],json!({"op":"split","part":"layer0","patch":"ink","ids":["p0_0","p2_1"],"pivot":[-0.5,0,0]})).unwrap();
    assert_eq!(masked["candidate"], native["candidate"]);
    assert_eq!(alpha, masked);
    assert_eq!(masked["source_point_counts"]["target"]["ink"], 2);
    assert_eq!(
        masked["source_point_counts"]["layer0"]["target_inferred"],
        2
    );
}

#[test]
fn ordered_layers_preserve_occluded_points_and_support_particle_edits() {
    let stack = split(
        [2, 2],
        json!({"kind":"layers","layers":[
            "123456ff".repeat(4),"00000000ed1020ff0000000000000000"
        ]}),
    )
    .unwrap();
    let doc: Document = serde_json::from_value(stack["candidate"].clone()).unwrap();
    let model = dots(&doc);
    assert_eq!(
        model.nodes["layer0"].patches["ink"]
            .point("p1_0")
            .unwrap()
            .2
            .rgb,
        [18, 52, 86]
    );
    assert!(model.nodes["layer1"].offset[1] < model.nodes["layer0"].offset[1]);
    assert_eq!(doc.parts.len(), 2);
    let native = trial(
        &stack["candidate"],
        json!({"op":"split","part":"layer1","patch":"ink","seed":"p1_0"}),
    )
    .unwrap();
    let nodes = &native["candidate"]["representations"]["dots"]["nodes"];
    assert_eq!(
        nodes["layer0"],
        stack["candidate"]["representations"]["dots"]["nodes"]["layer0"]
    );
    assert_eq!(nodes["layer1"]["patches"], json!({})); // no boundary, no guessed back
    let reduced = split(
        [8, 4],
        json!({"kind":"layers","max_edge":4,
        "layers":["123456ff".repeat(32),"0011ff33".repeat(32)]}),
    )
    .unwrap();
    assert_eq!(reduced["canvas"], json!([4, 2]));
    assert_eq!(reduced["partial_alpha"], 8);
}

#[test]
fn reject_invalid_images_and_ambiguous_selections() {
    let image = "eeeeeeff".repeat(25);
    for input in [
        json!({"kind":"image","image":image,"seed":[10,0]}),
        json!({"kind":"image","image":image,"seed":[1,1],"include":[[1,1]]}),
        json!({"kind":"image","image":image,"seed":[1,1],"tolerance":443}),
        json!({"kind":"image","image":"file.png","seed":[0,0]}),
        json!({"kind":"mask","image":image,"mask":"000000ff".repeat(25)}),
        json!({"kind":"layers","layers":[]}),
        json!({"kind":"layers","layers":[image,"f"]}),
        json!({"kind":"layers","layers":[image],"max_edge":0}),
    ] {
        assert!(split([5, 5], input.clone()).is_err(), "{input}");
    }
    let mut edit = extract();
    edit["ids"] = json!(["p2"]);
    assert!(trial(&raw(), edit.clone()).is_err());
    edit.as_object_mut().unwrap().remove("seed");
    for ids in [
        json!([]),
        json!(["p2", "missing"]),
        json!(["p3", "reverse"]),
    ] {
        edit["ids"] = ids;
        assert!(trial(&raw(), edit.clone()).is_err());
    }
    let isolated = split(
        [1, 1],
        json!({"kind":"image","image":"fadedaff","seed":[0,0]}),
    )
    .unwrap();
    assert_eq!(isolated["source_point_counts"]["target"]["ink"], 1);
    assert_eq!(isolated["source_point_counts"]["layer0"], json!({}));
}

fn raw() -> Value {
    let mut points = json!({});
    for x in 0..7 {
        points[format!("p{x}")] = json!({"pos":[x,0,0],"normal":[0,0,1],"radius":0.6});
    }
    points["reverse"] = json!({"pos":[3,0,-0.1],"normal":[0,0,-1],"radius":0.6});
    json!({"schema_version":2,"entity_id":"strip","parts":{"root":{"role":"source"}},
    "representations":{"dots":{"kind":"surface","spacing":1,"nodes":{"root":{"offset":[0,0,5],"patches":{
        "a":{"center":[2,4,0],"rotation_deg":[0,0,90],"material":{"rgb":[10,20,30],"roughness":0.4},
            "shape":{"kind":"points","points":points},
            "strokes":[
                {"id":"paint","region":{"kind":"points","ids":["p2","p3","p4","p6"]},
                "effect":{"kind":"paint","material":{"rgb":[255,10,30]}}}
            ]}
    }}}}}})
}
fn trial(source: &Value, op: Value) -> Result<Value, String> {
    run(
        json!({"op":"trial","source":source,"policy":{"rules":{},"visual_review":true},
        "changes":[{"rep":"dots","ops":[op]}]}),
    )
}

fn extract() -> Value {
    json!({"op":"split","part":"root","patch":"a","seed":"p3"})
}

#[test]
fn native_split_uses_visible_material_and_preserves_transforms_strokes_and_source() {
    let source = raw();
    let result = trial(&source, extract()).unwrap();
    assert_eq!(result["requires_visual_review"], true);
    assert_eq!(result["trial"]["eligible"], true);
    let doc: Document = serde_json::from_value(result["candidate"].clone()).unwrap();
    assert_eq!(doc.parts["target"].parent.as_deref(), Some("root"));
    let nodes = &dots(&doc).nodes;
    let [x, y, _] = nodes["target"].offset;
    assert!((x - 2.).abs() < 1e-5 && (y - 7.).abs() < 1e-5);
    let target = &nodes["target"].patches["a"];
    let root = &nodes["root"].patches;
    for id in ["p2", "p3", "p4"] {
        assert_eq!(target.point(id).unwrap().2.rgb, [255, 10, 30]);
        assert!(root["a"].point(id).is_err());
        let (p, _, mat) = root["target_inferred"].point(id).unwrap();
        assert_eq!(mat.rgb, [10, 20, 30]);
        assert_eq!(mat.roughness, 0.4);
        assert_eq!(p.pos[2], -0.6);
    }
    assert_eq!(root["a"].point("p6").unwrap().2.rgb, [255, 10, 30]);
    assert!(root["a"].point("reverse").is_ok());
    let op=serde_json::from_value(json!({"op":"animate","part":"target","action":"turn","beats_ms":[0,100],"angles_deg":[0,40]})).unwrap();
    doc.edited("dots", &[op])
        .unwrap()
        .encode("dots")
        .unwrap()
        .decode()
        .unwrap();
    assert_eq!(
        trial(&source, extract()).unwrap()["candidate"],
        result["candidate"]
    );
}

#[test]
fn native_split_respects_existing_backing_radius_and_locks() {
    let mut source = raw();
    source["representations"]["dots"]["nodes"]["root"]["patches"]["rear"] = json!({
    "material":{"rgb":[99,0,17]},"shape":{"kind":"points","points":{
        "back":{"pos":[2,7,-0.3],"normal":[0,0,1],"radius":0.6}
    }}});
    let mut edit = extract();
    edit["radius"] = json!(0.5);
    edit["new_part"] = json!("focus");
    let doc: Document =
        serde_json::from_value(trial(&source, edit.clone()).unwrap()["candidate"].clone()).unwrap();
    let parent = &dots(&doc).nodes["root"].patches;
    assert!(parent["a"].point("p2").is_ok());
    assert!(!parent.contains_key("focus_inferred"));
    assert_eq!(parent["rear"].point("back").unwrap().2.rgb, [99, 0, 17]);
    for lock in ["color", "motion", "shape"] {
        source["parts"]["root"]["locked"] = json!([lock]);
        assert!(trial(&source, edit.clone()).unwrap_err().contains("locked"));
    }
    for (key, value) in [
        ("seed", json!("missing")),
        ("radius", json!(0)),
        ("new_part", json!("root")),
        ("tolerance", json!(443)),
    ] {
        let mut invalid = extract();
        invalid[key] = value;
        assert!(trial(&raw(), invalid).is_err());
    }
}

#[test]
fn a_tangent_neighbor_on_a_curve_is_not_a_backing_plane() {
    let mut source = raw();
    let points =
        &mut source["representations"]["dots"]["nodes"]["root"]["patches"]["a"]["shape"]["points"];
    points["p2"]["pos"] = json!([2.5, 0, -0.04]);
    let mut edit = extract();
    edit["radius"] = json!(0.4);
    let doc: Document =
        serde_json::from_value(trial(&source, edit).unwrap()["candidate"].clone()).unwrap();
    let patches = &dots(&doc).nodes["root"].patches;
    assert!(patches["target_inferred"].point("p3").is_ok());
    assert!(patches["a"].point("p2").is_ok());
}

#[test]
fn a_split_cannot_detach_an_erased_point_or_guess_another_views_membership() {
    let mut source = raw();
    source["representations"]["dots"]["nodes"]["root"]["patches"]["a"]["strokes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"erase","region":{"kind":"point","id":"p3"},"effect":{"kind":"erase"}}));
    assert!(trial(&source, extract())
        .unwrap_err()
        .contains("erased seed"));
    let mut mixed = raw();
    mixed["representations"]["other"] = mixed["representations"]["dots"].clone();
    assert!(trial(&mixed, extract())
        .unwrap_err()
        .contains("single surface"));
}
