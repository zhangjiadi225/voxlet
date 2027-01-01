//! Public regression tests for opt-in Linear coverage lineage on 2D form edits.
use super::{
    assert_no_form_traces, binding_scope, draft_identity, export, ink, open, query_identity,
    source, step,
};
use serde_json::{json, Value};
use voxlet_authoring::{guard::Mutation, portable::Session};
use voxlet_compiler::{
    entity::{Change, Document, DrawingChange, DrawingEdit, Edit, Representation, REST},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::LayerSampling;

fn linear_row(rgba: &[u8]) -> Document {
    let mut doc = source();
    let tile = PngTile::from_rgba((rgba.len() / 4) as u32, 1, rgba, [5, 1]).unwrap();
    let Representation::Pixels(art) = doc.representations.get_mut("ink").unwrap() else {
        unreachable!()
    };
    let live = art.live.as_mut().unwrap();
    live.tiles.insert("original".into(), tile);
    live.layers[0].sampling = LayerSampling::Linear;
    doc
}

fn shrink_task(kind: &str) -> Value {
    let mut task = ink();
    task["input"]["stations"] = json!([
        {"id":"a","at":0,"scale":[0.5,1]},
        {"id":"b","at":1,"scale":[0.5,1]}
    ]);
    task["input"]["target"]["kind"] = json!(kind);
    task["input"]["target"]["origin"] = json!([5, 1]);
    task["input"]["target"]["tile"] = json!("merged");
    task
}

fn pair_scope(doc: &Document) -> Value {
    let mut scope = binding_scope(doc);
    scope["table"]["links"]["groups"][0]["cells"] = json!([[0, 0], [1, 0]]);
    scope
}

fn stage(s: &mut Session, base: &str, tasks: Value) -> Result<String, String> {
    let out = step(
        s,
        json!({"op":"shape_trial","base_revision":base,"tasks":tasks}),
    )?
    .result;
    assert_no_form_traces(&out);
    Ok(out["candidate_revision"].as_str().unwrap().to_owned())
}

fn draft(s: &mut Session, base: &str, scope: &Value, cand: &str) -> Value {
    let out = draft_identity(s, base, scope, cand).unwrap();
    assert_no_form_traces(&out);
    out["evidence"]["identity_migration"].clone()
}

#[test]
fn linear_coverage_migrates_blended_same_group_and_ignores_all_unbound() {
    // Two distinct opaque colors in group "edge" merge into [0,0]; two unbound cells merge into [1,0].
    let c0 = [220u8, 20, 10, 255];
    let c1 = [20u8, 40, 220, 255];
    let c2 = [10u8, 200, 30, 255];
    let c3 = [200u8, 180, 10, 255];
    let doc = linear_row(&[c0, c1, c2, c3].concat());
    let (mut s, base) = open(&doc);
    let scope = pair_scope(&doc);

    let cand = stage(&mut s, &base, json!([shrink_task("coverage")])).unwrap();
    let report = draft(&mut s, &base, &scope, &cand);
    assert_eq!(report["issues"], json!([]));
    assert_eq!(report["trial"]["eligible"], true);
    let next = &report["next_table"];
    assert_eq!(next["revision"], cand);
    assert_eq!(next["links"]["groups"][0]["cells"], json!([[0, 0]]));

    // Destination [0,0] has a blended opaque RGBA different from either source pixel.
    let hit = query_identity(
        &mut s,
        &cand,
        next,
        json!({"kind":"pixel","cell":[0,0]}),
        None,
    )
    .unwrap();
    assert_eq!(hit["group"]["id"], "edge");
    assert_eq!(hit["source_frame"], 1);
    let blended = &hit["rgba"][0];
    assert_eq!(blended[3], 255);
    assert_ne!(blended, &json!(c0));
    assert_ne!(blended, &json!(c1));

    // Legacy "drawing" target on the same Linear layer emits identical pixels but stays blocked.
    step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();
    let plain = stage(&mut s, &base, json!([shrink_task("drawing")])).unwrap();
    assert_eq!(plain, cand);
    let blocked = draft(&mut s, &base, &scope, &plain);
    assert_eq!(
        blocked["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(blocked.get("next_table").is_none());
}

#[test]
fn linear_coverage_rejects_mixed_ownership_and_nearest_layer() {
    // Identical source RGBA rules out color-based matching across distinct owners.
    let same = [45u8, 46, 47, 255];
    let doc = linear_row(&[same, same].concat());
    let (mut s, base) = open(&doc);
    let cand = stage(&mut s, &base, json!([shrink_task("coverage")])).unwrap();

    let mut split = binding_scope(&doc);
    split["table"]["links"]["groups"] = json!([
        {"id":"left","cells":[[0,0]],"particles":[{"kind":"point","patch":"strip","point_id":"rim"}]},
        {"id":"right","cells":[[1,0]],"particles":[{"kind":"point","patch":"strip","point_id":"slope"}]}
    ]);
    let partial = binding_scope(&doc);

    for scope in [&split, &partial] {
        let report = draft(&mut s, &base, scope, &cand);
        let issues = report["issues"].as_array().unwrap();
        assert!(!issues.is_empty());
        assert!(issues
            .iter()
            .all(|i| i["reason"] == "drawing_mixed_ownership"));
        assert!(report.get("next_table").is_none());
    }

    // Nearest layers must reject opt-in coverage targets.
    let nearest = source();
    let (mut ns, nbase) = open(&nearest);
    assert!(stage(&mut ns, &nbase, json!([shrink_task("coverage")])).is_err());
}

#[test]
fn arbitrary_replace_without_coverage_trace_cannot_forge_migration() {
    // Four opaque pixels keep both bound coordinates [0,0] and [1,0] occupied after the 0.5x shrink,
    // so the forged replace is blocked specifically for missing correspondence rather than lost cells.
    let doc = linear_row(&[
        220, 20, 10, 255, 20, 40, 220, 255, 10, 200, 30, 255, 200, 180, 10, 255,
    ]);
    let (mut s, base) = open(&doc);
    let scope = pair_scope(&doc);

    let cand = stage(&mut s, &base, json!([shrink_task("coverage")])).unwrap();
    let tile_val =
        export(&mut s, &cand)["representations"]["ink"]["live"]["tiles"]["merged"].clone();
    let drawing: PngTile = serde_json::from_value(tile_val).unwrap();
    step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();

    let mutation = Mutation {
        rep: "ink".into(),
        ops: vec![Edit {
            part: "panel".into(),
            change: Change::EditDrawing(DrawingEdit {
                action: REST.into(),
                beat: 0,
                expected_tile: "original".into(),
                tile: "merged".into(),
                change: DrawingChange::Replace { drawing },
            }),
        }],
    };
    let forged = step(
        &mut s,
        json!({"op":"trial","base_revision":base,"changes":[mutation]}),
    )
    .unwrap()
    .result["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(forged, cand);

    let report = draft(&mut s, &base, &scope, &forged);
    assert_eq!(
        report["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(report.get("next_table").is_none());
}

#[test]
fn linear_coverage_checkpoint_accept_and_reopen_preserves_blended_group() {
    let c0 = [220u8, 20, 10, 255];
    let c1 = [20u8, 40, 220, 255];
    let doc = linear_row(&[c0, c1].concat());
    let (mut s, base) = open(&doc);

    // Save both an unambiguous same-group table and a partial-unbound table.
    let pair = pair_scope(&doc)["table"].clone();
    let partial = binding_scope(&doc)["table"].clone();
    step(
        &mut s,
        json!({"op":"save_identity","base_revision":base,"name":"panel","table":pair}),
    )
    .unwrap();
    step(
        &mut s,
        json!({"op":"save_identity","base_revision":base,"name":"partial","table":partial}),
    )
    .unwrap();

    let cand = stage(&mut s, &base, json!([shrink_task("coverage")])).unwrap();
    let accepted = step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":cand}),
    )
    .unwrap()
    .result;
    let checkpoint = step(&mut s, json!({"op":"identity_bindings","revision":cand}))
        .unwrap()
        .result;
    let ck_id = checkpoint["identity_id"].as_str().unwrap();
    let ck = &checkpoint["bindings"];
    assert_eq!(accepted["identity_id"], ck_id);
    assert_eq!(
        ck["pending"],
        json!({"partial": ["drawing_mixed_ownership"]})
    );
    assert_eq!(ck["tables"]["panel"]["revision"], cand);
    assert_eq!(
        ck["tables"]["panel"]["links"]["groups"][0]["cells"],
        json!([[0, 0]])
    );

    // Export, reopen in a fresh session, restore checkpoint, and read back blended cell.
    let exported: Document = serde_json::from_value(export(&mut s, &cand)).unwrap();
    let (mut fresh, reopened) = open(&exported);
    assert_eq!(reopened, cand);
    let restored = step(
        &mut fresh,
        json!({"op":"restore_identity","base_revision":cand,"identity_id":ck_id,"bindings":ck}),
    )
    .unwrap()
    .result;
    assert_eq!(restored, checkpoint);

    let hit = query_identity(
        &mut fresh,
        &cand,
        &restored["bindings"]["tables"]["panel"],
        json!({"kind":"pixel","cell":[0,0]}),
        None,
    )
    .unwrap();
    assert_eq!(hit["group"]["id"], "edge");
    assert_eq!(hit["group"]["cells"], json!([[0, 0]]));
    assert_eq!(hit["rgba"][0][3], 255);
    assert_ne!(hit["rgba"][0], json!(c0));
    assert_ne!(hit["rgba"][0], json!(c1));
    assert_eq!(hit["materials"][0]["rgb"], json!([33, 44, 55]));
}
