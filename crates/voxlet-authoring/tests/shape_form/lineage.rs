//! Negative and edge-case tests for nearest-form draft identity propagation.
use super::{binding_scope, ink, open, solid, source, step};
use serde_json::{json, Value};
use voxlet_authoring::portable::Session;
use voxlet_compiler::{
    entity::{Document, Representation},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::LayerSampling;

fn stage(doc: &Document, tasks: Value) -> (Session, String, String) {
    let (mut s, base) = open(doc);
    let candidate = step(
        &mut s,
        json!({"op":"shape_trial","base_revision":base,"tasks":tasks}),
    )
    .unwrap()
    .result["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned();
    (s, base, candidate)
}

fn draft(s: &mut Session, scope: &Value, base: &str, candidate: &str) -> Value {
    super::draft_identity(s, base, scope, candidate).unwrap()["evidence"]["identity_migration"]
        .take()
}

fn query_id(s: &mut Session, revision: &str, table: &Value, from: Value) -> Value {
    super::query_identity(s, revision, table, from, None).unwrap()
}

fn with_row(rgba: &[u8]) -> Document {
    let mut doc = source();
    let tile = PngTile::from_rgba((rgba.len() / 4) as u32, 1, rgba, [5, 1]).unwrap();
    let Representation::Pixels(art) = doc.representations.get_mut("ink").unwrap() else {
        unreachable!()
    };
    art.live
        .as_mut()
        .unwrap()
        .tiles
        .insert("original".into(), tile);
    doc
}

fn two_groups(doc: &Document, a: &str, b: &str) -> Value {
    let mut scope = binding_scope(doc);
    scope["table"]["links"]["groups"] = json!([
        {"id":a,"cells":[[0,0]],"particles":[{"kind":"point","patch":"strip","point_id":"rim"}]},
        {"id":b,"cells":[[1,0]],"particles":[{"kind":"point","patch":"strip","point_id":"slope"}]}
    ]);
    scope
}

#[test]
fn linear_form_replacement_stays_blocked_when_old_coord_is_still_visible() {
    let mut doc = source();
    let Representation::Pixels(art) = doc.representations.get_mut("ink").unwrap() else {
        unreachable!()
    };
    art.live.as_mut().unwrap().layers[0].sampling = LayerSampling::Linear;

    let (mut s, base, candidate) = stage(&doc, json!([ink(), solid()]));
    let scope = binding_scope(&doc);
    // Original local [0, 0] is still visible in the candidate drawing.
    let mut on_candidate = scope["table"].clone();
    on_candidate["revision"] = json!(candidate);
    let visible = query_id(
        &mut s,
        &candidate,
        &on_candidate,
        json!({"kind":"group","id":"edge"}),
    );
    assert_eq!(visible["source_frame"], 1);
    assert!(visible["rgba"][0][3].as_u64().unwrap() > 0);

    let report = draft(&mut s, &scope, &base, &candidate);
    assert_eq!(report["issues"].as_array().unwrap().len(), 1);
    assert_eq!(
        report["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(report.get("next_table").is_none());
}

#[test]
fn identical_color_groups_split_into_disjoint_nearest_halves() {
    // Identical RGBA on both source cells rules out color-based matching.
    let same = [45u8, 46, 47, 127];
    let doc = with_row(&[same, same].concat());
    let (mut s, base, candidate) = stage(&doc, json!([ink(), solid()]));
    let scope = two_groups(&doc, "left", "right");

    let report = draft(&mut s, &scope, &base, &candidate);
    assert_eq!(report["issues"], json!([]));
    let mut expected = scope["table"].clone();
    expected["revision"] = json!(candidate);
    expected["links"]["groups"][0]["cells"] = json!([[0, 0], [1, 0], [2, 0], [3, 0]]);
    expected["links"]["groups"][1]["cells"] = json!([[4, 0], [5, 0], [6, 0], [7, 0]]);
    assert_eq!(report["next_table"], expected);

    // Adjacent cells across the seam resolve to distinct groups and materials.
    for (cell, group, rgb) in [
        ([3, 0], "left", [33, 44, 55]),
        ([4, 0], "right", [17, 23, 42]),
    ] {
        let hit = query_id(
            &mut s,
            &candidate,
            &expected,
            json!({"kind":"pixel","cell":cell}),
        );
        assert_eq!(hit["source_frame"], 1);
        assert_eq!(hit["group"]["id"], group);
        assert_eq!(hit["rgba"], json!([same, same, same, same]));
        assert_eq!(hit["materials"][0]["rgb"], json!(rgb));
    }
}

#[test]
fn nearest_shrink_dropping_a_tracked_cell_blocks_whole_table_even_when_old_coord_is_occupied() {
    // Scale 0.625 about [5, 1] maps [0,0]->[0,0], drops [1,0], and moves [2,0]->[1,0].
    let doc = with_row(&[10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255]);
    let mut shrink = ink();
    shrink["input"]["target"]["origin"] = json!([5, 1]);
    shrink["input"]["target"]["tile"] = json!("narrow");
    for k in 0..2 {
        shrink["input"]["stations"][k]["scale"] = json!([0.625, 1]);
    }
    let (mut s, base, candidate) = stage(&doc, json!([shrink]));

    // Positive control: the surviving first cell migrates on the same shrink draft.
    let kept = binding_scope(&doc);
    let ok = draft(&mut s, &kept, &base, &candidate);
    assert_eq!(ok["issues"], json!([]));
    let mut expected = kept["table"].clone();
    expected["revision"] = json!(candidate);
    assert_eq!(ok["next_table"], expected);

    // Old local [1, 0] is still occupied in the candidate (now by old [2, 0]).
    let split = two_groups(&doc, "kept", "dropped");
    let mut on_candidate = split["table"].clone();
    on_candidate["revision"] = json!(candidate);
    let occupied = query_id(
        &mut s,
        &candidate,
        &on_candidate,
        json!({"kind":"group","id":"dropped"}),
    );
    assert_eq!(occupied["source_frame"], 1);
    assert_eq!(occupied["rgba"], json!([[70, 80, 90, 255]]));

    // Losing [1, 0] withholds the whole table across two groups and inside one group.
    let mut span = binding_scope(&doc);
    span["table"]["links"]["groups"][0]["cells"] = json!([[0, 0], [1, 0]]);
    for scope in [&split, &span] {
        let report = draft(&mut s, scope, &base, &candidate);
        let issues = report["issues"].as_array().unwrap();
        assert!(!issues.is_empty());
        assert!(issues.iter().all(|i| i["reason"] == "drawing_address_lost"));
        assert!(report.get("next_table").is_none());
    }
}

#[test]
fn unrelated_hold_binding_stays_unchanged_after_static_rest_replacement() {
    let doc = source();
    let (mut s, base, candidate) = stage(&doc, json!([ink(), solid()]));

    // REST expands, while named action beats keep frame 0 ("original").
    let rest = draft(&mut s, &binding_scope(&doc), &base, &candidate);
    assert_eq!(rest["issues"], json!([]));
    assert_eq!(
        rest["next_table"]["links"]["groups"][0]["cells"],
        json!([[0, 0], [1, 0], [2, 0], [3, 0]])
    );

    for beat in [0usize, 1] {
        let mut hold = binding_scope(&doc);
        hold["table"]["action"] = json!("hold");
        hold["table"]["beat"] = json!(beat);
        let report = draft(&mut s, &hold, &base, &candidate);
        assert_eq!(report["issues"], json!([]));
        let mut expected = hold["table"].clone();
        expected["revision"] = json!(candidate);
        assert_eq!(report["next_table"], expected);

        let hit = query_id(
            &mut s,
            &candidate,
            &expected,
            json!({"kind":"group","id":"edge"}),
        );
        assert_eq!(hit["source_frame"], 0);
        assert_eq!(hit["rgba"], json!([[8, 9, 10, 127]]));
    }
}

#[test]
fn linear_rest_replacement_marks_only_rest_slot_pending_until_reconfirmed() {
    let mut doc = source();
    let Representation::Pixels(art) = doc.representations.get_mut("ink").unwrap() else {
        unreachable!()
    };
    art.live.as_mut().unwrap().layers[0].sampling = LayerSampling::Linear;

    let (mut s, base) = open(&doc);
    let mut rest_table = binding_scope(&doc)["table"].take();
    let mut hold_table = rest_table.clone();
    hold_table["action"] = json!("hold");

    let save = |s: &mut Session, rev: &str, name: &str, table: &Value| {
        let cmd = json!({"op":"save_identity","base_revision":rev,"name":name,"table":table});
        step(s, cmd).unwrap().result
    };
    let bindings = |s: &mut Session, rev: &str| {
        step(s, json!({"op":"identity_bindings","revision":rev}))
            .unwrap()
            .result
    };
    let check = |out: &Value, rev: &str, tables: Value, pending: Value| {
        assert_eq!(out["revision"], rev);
        assert_eq!(out["bindings"]["revision"], rev);
        assert_eq!(out["bindings"]["tables"], tables);
        assert_eq!(out["bindings"]["pending"], pending);
    };

    save(&mut s, &base, "rest", &rest_table);
    let saved = save(&mut s, &base, "hold", &hold_table);
    assert!(saved["identity_id"].is_string());
    check(
        &saved,
        &base,
        json!({"rest": rest_table, "hold": hold_table}),
        json!({}),
    );

    let trial = json!({"op":"shape_trial","base_revision":base,"tasks":[ink(),solid()]});
    let cand = step(&mut s, trial).unwrap().result["candidate_revision"]
        .as_str()
        .unwrap()
        .to_owned();
    step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":cand}),
    )
    .unwrap();

    // Linear REST replacement blocks only rest; hold migrates unchanged.
    let pending = json!({"rest": ["drawing_correspondence_required"]});
    hold_table["revision"] = json!(cand);
    check(
        &bindings(&mut s, &cand),
        &cand,
        json!({"hold": hold_table}),
        pending.clone(),
    );

    // Unfiltered catalog exposes pending reasons and only the confirmed hold/edge group.
    let catalog = step(&mut s, json!({"op":"identity_catalog","revision":cand}))
        .unwrap()
        .result;
    let identity_id = catalog["identity_id"].as_str().unwrap();
    let hold_target = json!({"name":"hold","group":"edge"});
    let rest_target = json!({"name":"rest","group":"edge"});
    assert_eq!(catalog["revision"], cand);
    assert_eq!(catalog["pending"], pending);
    let targets = catalog["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0]["target"], hold_target);

    // Pending rest/edge is rejected by both filtered catalog and identity_trial.
    let paint = json!({"kind":"paint","rgb":[190,80,40]});
    let rest_catalog = json!({"op":"identity_catalog","revision":cand,"target":rest_target});
    assert!(step(&mut s, rest_catalog).is_err());
    let rest_trial = json!({"op":"identity_trial","base_revision":cand,"identity_id":identity_id,
        "target":rest_target,"edit":paint});
    assert!(step(&mut s, rest_trial).is_err());

    // Valid hold/edge stages with the same pins, omits pending rest from also_affected, and discards cleanly.
    let hold_trial = json!({"op":"identity_trial","base_revision":cand,"identity_id":identity_id,
        "target":hold_target,"edit":paint});
    let staged = step(&mut s, hold_trial).unwrap().result;
    assert_eq!(staged["trial"]["eligible"], true);
    assert_eq!(staged["identity_summary"]["target"], hold_target);
    assert_eq!(staged["identity_summary"]["identity_id"], identity_id);
    assert_eq!(staged["identity_summary"]["surface_scope"], "shared");
    assert_eq!(staged["identity_summary"]["also_affected"], json!([]));
    let staged_rev = staged["candidate_revision"].as_str().unwrap();
    step(
        &mut s,
        json!({"op":"discard","candidate_revision":staged_rev}),
    )
    .unwrap();

    // An unrelated safe paint advances hold while keeping rest pending.
    let edge = json!({"kind":"group","id":"edge"});
    let recolor =
        super::query_identity(&mut s, &cand, &hold_table, edge, Some([190, 80, 40])).unwrap();
    let (painted, hold_at_painted) = super::accept_color_proposal(&mut s, &cand, &recolor);
    check(
        &bindings(&mut s, &painted),
        &painted,
        json!({"hold": hold_at_painted}),
        pending,
    );

    // Re-confirming rest clears its pending entry and preserves hold.
    rest_table["revision"] = json!(painted);
    let reconfirmed = save(&mut s, &painted, "rest", &rest_table);
    assert!(reconfirmed["identity_id"].is_string());
    let both = json!({"rest": rest_table, "hold": hold_at_painted});
    check(&reconfirmed, &painted, both, json!({}));
    assert_eq!(bindings(&mut s, &painted), reconfirmed);
}
