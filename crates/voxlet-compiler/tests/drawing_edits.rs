use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use voxlet_compiler::entity::{Document, Edit, Representation};

fn drawing(rgb: [u8; 3], alpha: u8) -> Value {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[rgb[0], rgb[1], rgb[2], alpha, 6, 7, 8, 0])
        .unwrap();
    json!({"png":STANDARD.encode(bytes),"origin":[2,1]})
}

fn source(locks: &[&str]) -> Document {
    serde_json::from_value(json!({
        "schema_version":5,"entity_id":"shared","parts":{
            "coat":{"role":"coat","locked":locks},"badge":{"role":"badge","parent":"coat"}},
        "actions":{"idle":{"beats_ms":[0,100,200],"looped":true},
            "reach":{"beats_ms":[0,150,300],"angles_deg":{"coat":[0,10,0]}}},
        "representations":{"front":{"kind":"pixels","canvas":[8,8],"live":{
            "tiles":{"orange":drawing([6,7,8],127)},
            "layers":[{"part":"coat","pivot":[2,2],"frames":["orange"],
                "keys":{"reach":[{},{},{"hidden":true}]}},
                {"part":"badge","pivot":[4,4],"frames":["orange"]}]
        }}}
    }))
    .unwrap()
}

fn edit(action: &str, beat: usize) -> Value {
    json!({"op":"edit_drawing","part":"coat","action":action,"beat":beat,
        "expected_tile":"orange","tile":"blue","change":{"kind":"recolor","from":[6,7,8],"to":[2,3,99]}})
}

fn apply(doc: &Document, ops: Vec<Value>) -> Result<Document, String> {
    let ops: Vec<Edit> = ops
        .into_iter()
        .map(|op| serde_json::from_value(op).unwrap())
        .collect();
    doc.edited("front", &ops)
}

fn live(doc: &Document) -> &voxlet_compiler::pipelines::sprite::parts::LiveArt {
    let Representation::Pixels(art) = &doc.representations["front"] else {
        panic!()
    };
    art.live.as_ref().unwrap()
}

#[test]
fn shared_drawing_edits_keep_alpha_other_beats_and_animation_clocks() {
    let doc = source(&["shape"]);
    let after = apply(&doc, vec![edit("reach", 1)]).unwrap();
    let restored: Document = serde_json::from_slice(&serde_json::to_vec(&after).unwrap()).unwrap();
    assert_eq!(after.revision().unwrap(), restored.revision().unwrap());
    assert_eq!(
        serde_json::to_value(&doc.actions).unwrap(),
        serde_json::to_value(&after.actions).unwrap()
    );
    let art = live(&restored);
    assert_eq!(art.tiles["orange"].png, live(&doc).tiles["orange"].png);
    let replacement = &art.tiles["blue"];
    assert_eq!(replacement.origin, [2, 1]);
    let image = image::load_from_memory(&STANDARD.decode(&replacement.png).unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(image.as_raw(), &[2, 3, 99, 127, 6, 7, 8, 0]);
    assert_eq!(art.layers[1].frames, ["orange"]);
    assert_eq!(art.layers[0].frames, ["orange", "blue"]);
    let keys = &art.layers[0].keys["reach"];
    assert_eq!([keys[0].frame, keys[1].frame, keys[2].frame], [0, 1, 0]);
    assert!(keys[2].hidden);
    assert!(!art.layers[0].keys.contains_key("idle"));
    assert!(apply(&after, vec![edit("reach", 1)])
        .unwrap_err()
        .contains("expected_tile"));
}

#[test]
fn replacing_an_implicit_loop_track_pairs_seams_and_reuses_a_drawing() {
    let doc = source(&[]);
    let mut op = edit("idle", 2);
    op["change"] = json!({"kind":"replace","drawing":drawing([1,2,3],235)});
    let next = apply(&doc, vec![op.clone()]).unwrap();
    let keys = &live(&next).layers[0].keys["idle"];
    assert_eq!([keys[0].frame, keys[1].frame, keys[2].frame], [1, 0, 1]);
    op["beat"] = json!(1);
    let all = apply(&next, vec![op.clone()]).unwrap();
    assert_eq!(live(&all).layers[0].frames.len(), 2);
    assert_eq!(live(&all).layers[0].keys["idle"][1].frame, 1);
    assert!(apply(&source(&["shape"]), vec![op])
        .unwrap_err()
        .contains("shape lock"));
}

#[test]
fn rejects_locked_hidden_missing_and_conflicting_targets_without_mutating_the_source() {
    assert!(apply(&source(&["color"]), vec![edit("reach", 1)])
        .unwrap_err()
        .contains("locked"));
    let doc = source(&[]);
    let revision = doc.revision().unwrap();
    for (field, value) in [
        ("tile", json!("orange")),
        ("expected_tile", json!("stale")),
        (
            "change",
            json!({"kind":"recolor","from":[7,8,9],"to":[0,0,0]}),
        ),
        (
            "change",
            json!({"kind":"replace","drawing":{"png":"AA==","origin":[9,9]}}),
        ),
        ("beat", json!(2)),
        ("beat", json!(3)),
        ("action", json!("__rest")),
    ] {
        let mut bad = edit("reach", 1);
        bad[field] = value;
        assert!(apply(&doc, vec![edit("idle", 0), bad]).is_err(), "{field}");
    }
    assert_eq!(revision, doc.revision().unwrap());
}
