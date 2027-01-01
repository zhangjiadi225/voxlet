//! Native repository tests for named binding table persistence across history.
use super::{binding_scope, ink, solid, source};
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::{
    guard::Policy,
    identity::NamedTarget,
    query::Query,
    repository::{Entry, Index, State},
};
use voxlet_compiler::{entity::Document, media::storage::ScratchDir};

fn apply(root: &Path, command: Value) -> Entry {
    Index::apply(root, &serde_json::from_value(command).unwrap()).unwrap()
}

fn accept(op: &str, base: &str, candidate: &str) -> Value {
    json!({"mode":"accept","operation_id":op,"base_revision":base,"candidate_revision":candidate})
}

fn shape_trial(op: &str, base: &str, tasks: Value) -> Value {
    json!({"mode":"shape_trial","operation_id":op,"base_revision":base,"tasks":tasks})
}

fn bindings(root: &Path, generation: Option<usize>) -> Value {
    Index::identity_bindings(root, generation).unwrap()
}

fn current_doc(root: &Path) -> Document {
    Index::open(root)
        .unwrap()
        .current(root)
        .unwrap()
        .source(root)
        .unwrap()
}

fn query_identity(
    doc: &Document,
    table: &Value,
    from: Value,
    rgb: Option<[u8; 3]>,
) -> Result<Value, String> {
    let mut req = json!({"op":"identity","table":table,"from":from});
    if let Some(rgb) = rgb {
        req["rgb"] = json!(rgb);
    }
    let query: Query = serde_json::from_value(req).unwrap();
    query
        .run(doc, &Policy::default())
        .map(|mut out| out["evidence"]["identity"].take())
}

#[test]
fn persisted_bindings_follow_mixed_form_accept_paint_and_legacy_restore() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("persist");
    let doc = source();
    let base = doc.revision().unwrap();
    let scope = binding_scope(&doc);
    Index::create(&root, &doc, Policy::default()).unwrap();

    // Generation 1 has no bindings; upsert saves "panel" into generation 2.
    let initial = bindings(&root, None);
    assert_eq!(initial["generation"], 1);
    assert!(initial["identity_id"].is_null() && initial["bindings"].is_null());
    apply(
        &root,
        json!({"mode":"save_identity","operation_id":"save_panel",
        "base_revision":base,"base_generation":1,"name":"panel","table":scope["table"]}),
    );
    let saved = bindings(&root, None);
    let saved_id = saved["identity_id"].as_str().unwrap().to_owned();
    assert_eq!(saved["generation"], 2);
    assert_ne!(saved_id, saved["snapshot_id"].as_str().unwrap());
    assert_eq!(saved["bindings"]["tables"]["panel"], scope["table"]);
    assert_eq!(saved["bindings"]["pending"], json!({}));
    assert!(saved["bindings"].get("previous_id").is_none());
    assert_eq!(bindings(&root, Some(1)), initial);

    // Staging and discarding a mixed form draft never activates bindings early.
    apply(
        &root,
        shape_trial("draft_mix", &base, json!([solid(), ink()])),
    );
    assert_eq!(bindings(&root, None), saved);
    apply(
        &root,
        json!({"mode":"discard","operation_id":"draft_mix","base_revision":base}),
    );
    assert_eq!(bindings(&root, None), saved);

    // Inspect widen draft before accept, then verify idempotent accept and transition_id.
    let widened_rev = apply(
        &root,
        shape_trial("widen_mix", &base, json!([solid(), ink()])),
    )
    .candidate_revision;
    assert_eq!(bindings(&root, None), saved);
    let draft_req = serde_json::from_value(
        json!({"base_revision":base,"candidate_revision":widened_rev,"scope":scope}),
    )
    .unwrap();
    let draft = Index::identity_draft(&root, "widen_mix", &draft_req).unwrap();
    let draft_tid = draft["evidence"]["identity_migration"]["transition_id"]
        .as_str()
        .unwrap();

    let accept_widen = accept("widen_mix", &base, &widened_rev);
    let accepted = apply(&root, accept_widen.clone());
    let retried = apply(&root, accept_widen);
    assert_eq!(accepted.state, State::Accepted);
    assert_eq!(
        (retried.state, retried.candidate),
        (State::Accepted, accepted.candidate)
    );

    let after_widen = bindings(&root, None);
    let widened_id = after_widen["identity_id"].as_str().unwrap().to_owned();
    let reloaded = &after_widen["bindings"]["tables"]["panel"];
    assert_eq!(after_widen["generation"], 3);
    assert_eq!(after_widen["revision"], widened_rev);
    assert_eq!(after_widen["bindings"]["previous_id"], saved_id);
    assert_eq!(after_widen["bindings"]["transition_id"], draft_tid);
    assert_eq!(
        reloaded["links"]["groups"][0]["cells"],
        json!([[0, 0], [1, 0], [2, 0], [3, 0]])
    );

    // Reverse-paint after reopen using the stored table, then verify RGBA and material.
    let rim =
        json!({"kind":"surface","particle":{"kind":"point","patch":"strip","point_id":"rim"}});
    let paint_rgb = [190_u8, 80, 40];
    let recolor =
        query_identity(&current_doc(&root), reloaded, rim.clone(), Some(paint_rgb)).unwrap();
    let proposal = &recolor["proposal"];
    let painted_rev = proposal["candidate_revision"].as_str().unwrap().to_owned();
    assert_eq!(proposal["eligible"], true);
    apply(
        &root,
        json!({"mode":"trial","operation_id":"paint_rim",
        "base_revision":widened_rev,"changes":proposal["changes"]}),
    );
    apply(&root, accept("paint_rim", &widened_rev, &painted_rev));

    let after_paint = bindings(&root, None);
    let painted = &after_paint["bindings"]["tables"]["panel"];
    assert_eq!(after_paint["generation"], 4);
    assert_eq!(after_paint["bindings"]["previous_id"], widened_id);
    let group = json!({"kind":"group","id":"edge"});
    let read_back = query_identity(&current_doc(&root), painted, group.clone(), None).unwrap();
    let rgba = [paint_rgb[0], paint_rgb[1], paint_rgb[2], 127];
    assert_eq!(read_back["rgba"], json!([rgba, rgba, rgba, rgba]));
    assert_eq!(read_back["materials"][0]["rgb"], json!(paint_rgb));

    // Legacy restore returns to generation 2's bindings and original document revision.
    apply(
        &root,
        json!({"mode":"restore","operation_id":"restore_base",
        "base_revision":painted_rev,"revision":base}),
    );
    let restored = bindings(&root, None);
    let restored_doc = current_doc(&root);
    assert_eq!(restored["generation"], 5);
    assert_eq!(restored["revision"], base);
    assert_eq!(restored["identity_id"], saved_id);
    assert_eq!(restored["bindings"], saved["bindings"]);
    assert_eq!(
        serde_json::to_value(&restored_doc).unwrap(),
        serde_json::to_value(&doc).unwrap()
    );
    let back = query_identity(
        &restored_doc,
        &restored["bindings"]["tables"]["panel"],
        rim,
        None,
    )
    .unwrap();
    assert_eq!(back["group"]["cells"], json!([[0, 0]]));
    assert_eq!(back["rgba"], json!([[8, 9, 10, 127]]));
    assert_eq!(back["materials"][0]["rgb"], json!([33, 44, 55]));
    assert!(query_identity(&restored_doc, painted, group, None).is_err());
}

#[test]
fn named_identity_catalog_and_trial_follow_widen_and_restore() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("named_flow");
    let doc = source();
    let base = doc.revision().unwrap();
    Index::create(&root, &doc, Policy::default()).unwrap();

    // Save "panel" at generation 2, then accept a mixed widen trial at generation 3.
    apply(
        &root,
        json!({"mode":"save_identity","operation_id":"save_panel",
        "base_revision":base,"base_generation":1,"name":"panel","table":binding_scope(&doc)["table"]}),
    );
    let widened_rev = apply(
        &root,
        shape_trial("widen_mix", &base, json!([solid(), ink()])),
    )
    .candidate_revision;
    apply(&root, accept("widen_mix", &base, &widened_rev));

    // Reopen via unfiltered catalog; verify compact metadata with no binding tables.
    let catalog = Index::identity_catalog(&root, None).unwrap();
    let text = catalog.to_string();
    assert_eq!(
        (
            &catalog["generation"],
            &catalog["revision"],
            &catalog["pending"]
        ),
        (&json!(3), &json!(widened_rev), &json!({}))
    );
    assert!(catalog.get("bindings").is_none() && catalog.get("appearance").is_none());
    assert!(!text.contains("\"tables\"") && !text.contains("\"cells\""));
    assert_eq!(catalog["targets"].as_array().unwrap().len(), 1);
    assert_eq!(
        catalog["targets"][0]["target"],
        json!({"name":"panel","group":"edge"})
    );
    assert_eq!(
        (
            &catalog["targets"][0]["cell_count"],
            &catalog["targets"][0]["particle_count"]
        ),
        (&json!(4), &json!(1))
    );
    let target: NamedTarget =
        serde_json::from_value(catalog["targets"][0]["target"].clone()).unwrap();

    // Stage a name-based paint from catalog pins, check summary/audit, verify unchanged until accept.
    let paint = |op: &str, cat: &Value, rgb: [u8; 3]| -> Value {
        let entry = &cat["targets"][0];
        let counts = (&entry["cell_count"], &entry["particle_count"]);
        let staged = apply(
            &root,
            json!({"mode":"identity_trial","operation_id":op,
            "base_revision":cat["revision"],"base_generation":cat["generation"],
            "identity_id":cat["identity_id"],"target":entry["target"],"edit":{"kind":"paint","rgb":rgb}}),
        );
        assert!(staged.state == State::Draft && staged.eligible);
        let index = Index::open(&root).unwrap();
        let summary = index
            .trial_summary(&root, op)
            .unwrap()
            .identity_summary
            .unwrap();
        assert_eq!(
            (&summary["target"], &summary["identity_id"]),
            (&entry["target"], &cat["identity_id"])
        );
        assert_eq!((&summary["cell_count"], &summary["particle_count"]), counts);
        assert_eq!(
            (&summary["changed_cells"], &summary["changed_particles"]),
            counts
        );
        assert_eq!(
            (&summary["surface_scope"], &summary["also_affected"]),
            (&json!("shared"), &json!([]))
        );
        assert!(
            !summary.to_string().contains("\"mutations\"")
                && !summary.to_string().contains("\"cells\"")
        );
        let audit = index.trial_result(&root, op).unwrap();
        assert_eq!(audit["identity_summary"], summary);
        assert!(audit["mutations"].as_array().is_some_and(|m| m.len() >= 2));
        let read_target = cat.get("appearance").is_some().then_some(&target);
        assert_eq!(&Index::identity_catalog(&root, read_target).unwrap(), cat);
        apply(
            &root,
            json!({"mode":"accept","operation_id":op,
            "base_revision":cat["revision"],"candidate_revision":staged.candidate_revision}),
        );
        let after = Index::identity_catalog(&root, Some(&target)).unwrap();
        assert_eq!(after["revision"], staged.candidate_revision);
        assert_eq!(
            (
                &after["appearance"]["pixel_rgb"],
                &after["appearance"]["surface_rgb"]
            ),
            (&json!(rgb), &json!(rgb))
        );
        after
    };

    let painted = paint("paint_edge", &catalog, [190, 80, 40]);
    assert_eq!(
        (
            &painted["generation"],
            painted["targets"].as_array().unwrap().len()
        ),
        (&json!(4), 1)
    );

    // Restore generation 2 exact, verify 1+1 source appearance, then apply paint with renewed pins.
    apply(
        &root,
        json!({"mode":"restore_history","operation_id":"restore_saved",
        "base_revision":painted["revision"],"base_generation":4,"generation":2,"revision":base}),
    );
    let restored = Index::identity_catalog(&root, Some(&target)).unwrap();
    assert_eq!(
        (&restored["generation"], &restored["revision"]),
        (&json!(5), &json!(base))
    );
    assert_eq!(
        (
            &restored["targets"][0]["cell_count"],
            &restored["targets"][0]["particle_count"]
        ),
        (&json!(1), &json!(1))
    );
    assert_eq!(
        (
            &restored["appearance"]["pixel_rgb"],
            &restored["appearance"]["surface_rgb"]
        ),
        (&json!([8, 9, 10]), &json!([33, 44, 55]))
    );

    let final_cat = paint("paint_restored", &restored, [12, 160, 210]);
    assert_eq!(
        (
            &final_cat["generation"],
            &final_cat["targets"][0]["cell_count"]
        ),
        (&json!(6), &json!(1))
    );
}
