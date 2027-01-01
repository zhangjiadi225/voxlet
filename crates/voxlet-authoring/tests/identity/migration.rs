use super::{fixture, lookup, pixel, point, table};
use serde_json::{json, Value};
use voxlet_authoring::{
    guard::{Mutation, Policy},
    identity::migration::Scope,
    portable::Session,
    query::Query,
};
use voxlet_compiler::entity::Document;

fn editable() -> Document {
    let mut raw = fixture();
    raw["parts"]["face"]["locked"] = json!([]);
    for id in ["p0_0", "p1_0"] {
        raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"][id]
            ["radius"] = json!(0.63);
    }
    serde_json::from_value(raw).unwrap()
}

fn bindings(doc: &Document) -> Value {
    let mut t = table(doc);
    t["links"] = json!({"kind":"groups","groups":[
        {"id":"edge","cells":[[0,0],[1,0]],"particles":[point("p0_0"),point("p1_0")]}
    ]});
    json!({"kind":"bindings","table":t})
}

fn surface(doc: &Document, patch: &str, track: Value) -> Value {
    json!({"kind":"surface","entity_id":doc.entity_id,"revision":doc.revision().unwrap(),"surface":"solid","part":"face","patch":patch,"track":track})
}

fn inspect(doc: &Document, scope: &Value, transition: Value) -> Result<Value, String> {
    let query: Query = serde_json::from_value(
        json!({"op":"identity_migration","scope":scope,"transition":transition}),
    )
    .unwrap();
    Ok(query.run(doc, &Policy::default())?["evidence"]["identity_migration"].take())
}

fn edits(ops: Value) -> Value {
    json!({"kind":"edits","changes":[{"rep":"solid","ops":ops}]})
}

fn refine(prefix: &str, spacing: f32) -> Value {
    json!({"op":"sculpt","part":"face","patch":"ink","seed":"p0_0","radius":2.5,
        "tool":{"kind":"refine","prefix":prefix,"spacing":spacing}})
}

fn change(doc: &Document, transition: &Value) -> voxlet_authoring::guard::Trial {
    let changes: Vec<Mutation> = serde_json::from_value(transition["changes"].clone()).unwrap();
    Policy::default().trial(doc, &changes).unwrap()
}

#[test]
fn actual_refinement_edges_carry_groups_through_multiple_passes() {
    let doc = editable();
    let scope = bindings(&doc);
    let mut transition = edits(json!([refine("fine", 0.7), refine("finer", 0.3)]));
    transition["changes"].as_array_mut().unwrap().insert(
        0,
        json!({"rep":"front","ops":[
            {"op":"shift_layer","part":"face","action":"pulse","beat":1,"delta_px":[1,0]}
        ]}),
    );
    let trial = change(&doc, &transition);
    transition["candidate_revision"] = json!(trial.after.revision);
    let report = inspect(&doc, &scope, transition.clone()).unwrap();
    let result = &report["patches"]["ink"];
    assert_eq!(result["retained"], 3);
    assert_eq!(result["added"], 3);
    let edges = result["derivations"].as_array().unwrap();
    assert_eq!(edges.len(), 3);
    assert_eq!(edges[0]["operation"], 1);
    assert_eq!(edges[0]["child"], "fine.0");
    assert_eq!(edges[0]["parents"], json!(["p0_0", "p1_0"]));
    assert_eq!(edges[0]["weights"], json!([0.5, 0.5]));
    assert!(edges[1..].iter().all(
        |e| e["operation"] == 2 && e["parents"].as_array().unwrap().contains(&json!("fine.0"))
    ));
    assert!(edges
        .iter()
        .all(|e| e["inheritance"] == json!({"kind":"inherited","group":"edge"})));
    let typed: Scope = serde_json::from_value(scope.clone()).unwrap();
    let from_trial = typed.for_trial(&doc, &Policy::default(), &trial).unwrap();
    assert_eq!(report, json!(from_trial));
    let next = &report["next_table"];
    assert_eq!(next["revision"], trial.candidate.revision().unwrap());
    let from = json!({"kind":"surface","particle":point("finer.0")});
    let linked = lookup(&trial.candidate, next, from, Some([1, 2, 3])).unwrap();
    assert_eq!(linked["group"]["particles"].as_array().unwrap().len(), 5);
    assert_eq!(linked["group"]["cells"], json!([[0, 0], [1, 0]]));
    transition["candidate_revision"] = json!("0000000000000000");
    assert!(inspect(&doc, &scope, transition)
        .unwrap_err()
        .contains("mismatch"));
}

#[test]
fn replay_cannot_promote_a_rejected_trial_or_ignore_changed_artifacts() {
    let doc = editable();
    let scope: Scope = serde_json::from_value(bindings(&doc)).unwrap();
    let mut trial = change(&doc, &edits(json!([refine("fine", 0.7)])));
    trial.eligible = false;
    let report = scope.for_trial(&doc, &Policy::default(), &trial).unwrap();
    assert!(!report.trial.unwrap().eligible);
    assert!(report.next_table.is_none());
    trial.after.artifacts.clear();
    assert!(scope
        .for_trial(&doc, &Policy::default(), &trial)
        .unwrap_err()
        .contains("recorded candidate"));
}

#[test]
fn mixed_groups_and_grid_do_not_claim_a_midpoint() {
    let doc = editable();
    let mut scope = bindings(&doc);
    scope["table"]["links"]["groups"] = json!([
        {"id":"left","cells":[[0,0]],"particles":[point("p0_0")]},
        {"id":"right","cells":[[1,0]],"particles":[point("p1_0")]}
    ]);
    let transition = edits(json!([refine("between", 0.7)]));
    let report = inspect(&doc, &scope, transition.clone()).unwrap();
    assert_eq!(
        report["patches"]["ink"]["derivations"][0]["inheritance"]["kind"],
        "different_groups"
    );
    assert_eq!(report["next_table"]["links"], scope["table"]["links"]);
    scope["table"] = table(&doc);
    let grid = inspect(&doc, &scope, transition).unwrap();
    assert_eq!(grid["next_table"]["links"], scope["table"]["links"]);
    assert_eq!(
        grid["patches"]["ink"]["derivations"][0]["inheritance"]["kind"],
        "unbound"
    );
}

#[test]
fn removed_midpoints_do_not_lend_their_group_to_a_reused_name() {
    let doc = editable();
    let scope = bindings(&doc);
    let report = inspect(
        &doc,
        &scope,
        edits(json!([
            refine("fine", 0.7),
            {"op":"remove_point","part":"face","patch":"ink","point_id":"fine.0"},
            {"op":"add_point","part":"face","patch":"ink","point_id":"fine.0",
                "point":{"pos":[0.5,0,0],"normal":[0,-1,0],"radius":0.3}}
        ])),
    )
    .unwrap();
    let patch = &report["patches"]["ink"];
    assert_eq!(patch["derivations"][0]["inheritance"]["kind"], "superseded");
    assert_eq!(patch["added"], 1);
    assert_eq!(report["next_table"]["links"], scope["table"]["links"]);
}

#[test]
fn a_split_only_removes_the_selected_point_from_the_original_part() {
    let mut raw = json!(editable());
    raw["representations"]
        .as_object_mut()
        .unwrap()
        .remove("front");
    let doc: Document = serde_json::from_value(raw).unwrap();
    let scope = surface(&doc, "ink", json!([point("p0_0"), point("p1_0")]));
    let report = inspect(
        &doc,
        &scope,
        edits(json!([{
            "op":"split","part":"face","patch":"ink","new_part":"side","ids":["p0_0"]
        }])),
    )
    .unwrap();
    let patch = &report["patches"]["ink"];
    assert_eq!(patch["retained"], 2);
    assert_eq!(patch["removed"], 1);
    assert_eq!(patch["tracked"][0]["status"], "removed");
    assert_eq!(patch["tracked"][1]["status"], "retained");
}

#[test]
fn update_is_continuous_but_recycling_the_same_name_is_not() {
    let doc = editable();
    let scope = bindings(&doc);
    let update = json!({"op":"update_point","part":"face","patch":"ink","point_id":"p0_0",
        "point":{"pos":[0.1,0,0],"normal":[0,-1,0],"radius":0.5}});
    let keep = edits(json!([update]));
    let trial = change(&doc, &keep);
    let report = inspect(&doc, &scope, keep).unwrap();
    assert_eq!(report["patches"]["ink"]["retained"], 3);
    assert!(lookup(&trial.candidate, &report["next_table"], pixel(), None).is_ok());
    assert!(lookup(&trial.candidate, &scope["table"], pixel(), None).is_err());
    let remove = json!({"op":"remove_point","part":"face","patch":"ink","point_id":"p0_0"});
    let deleted = inspect(&doc, &scope, edits(json!([remove]))).unwrap();
    assert_eq!(deleted["patches"]["ink"]["removed"], 1);
    assert_eq!(deleted["issues"][0]["reason"], "address_lost");
    assert!(deleted.get("next_table").is_none());
    let mut add = update;
    add["op"] = json!("add_point");
    let replace = edits(json!([remove, add]));
    // The final bytes alone cannot distinguish these two operations.
    assert_eq!(trial.after.revision, change(&doc, &replace).after.revision);
    let replaced = inspect(&doc, &scope, replace.clone()).unwrap();
    assert_eq!(report["candidate_revision"], replaced["candidate_revision"]);
    assert_ne!(report["transition_id"], replaced["transition_id"]);
    assert_eq!(replaced["patches"]["ink"]["replaced"], 1);
    assert_eq!(replaced["issues"][0]["particle"], point("p0_0"));
    assert_eq!(replaced["issues"][0]["reason"], "address_replaced");
    assert!(replaced.get("next_table").is_none());
    let observed = inspect(
        &doc,
        &surface(&doc, "ink", json!([point("p0_0"), point("p1_0")])),
        replace,
    )
    .unwrap();
    let tracked = &observed["patches"]["ink"]["tracked"];
    assert_eq!(tracked[0]["status"], "replaced");
    assert_eq!(tracked[1]["status"], "retained");
}

#[test]
fn a_sparse_morph_keeps_the_same_base_addresses() {
    let doc = editable();
    let scope = bindings(&doc);
    let transition = edits(json!([{
        "op":"upsert_morph_target","part":"face","name":"lift",
        "spec":{"part":"face","base_geometry_revision":doc.revision().unwrap(),
            "deltas":[{"address":{"kind":"named","patch":"ink","point_id":"p0_0"},
                "pos_delta":[0,0,0.1]}]}
    }]));
    let report = inspect(&doc, &scope, transition).unwrap();
    assert_eq!(report["patches"]["ink"]["retained"], 3);
    assert_eq!(report["next_table"]["links"], scope["table"]["links"]);
}

#[test]
fn reimport_checks_the_full_source_sample_even_when_the_name_survives() {
    use voxlet_compiler::pipelines::mesh::SurfelSourceSample;
    let sample: SurfelSourceSample = serde_json::from_value(json!({
        "tri":{"node_idx":0,"mesh_idx":0,"primitive_idx":0,"triangle_idx":0,"vertex_indices":[0,1,2]},
        "barycentric":[0.5,0.25,0.25],"joints":[0,0,0,0],"weights":[1,0,0,0]
    })).unwrap();
    let id = sample.point_id();
    let mut raw = json!(editable());
    let points = raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]
        ["points"]
        .as_object_mut()
        .unwrap();
    let source = points.remove("p0_0").unwrap();
    points.insert(id.clone(), source);
    raw["model_provenance"] = json!({"samples":[sample],"source_content_id":"1111111111111111",
        "topology_fingerprint":"2222222222222222","units_scale":1,"origin_offset":[0,0,0],
        "coord_transform":"test","joint_names":["face"],"joint_parents":[null]});
    let doc: Document = serde_json::from_value(raw.clone()).unwrap();
    let mut scope = bindings(&doc);
    scope["table"]["links"]["groups"][0]["particles"] = json!([point(&id)]);
    let compare = |candidate: &Value| {
        inspect(
            &doc,
            &scope,
            json!({"kind":"reimport","candidate":candidate}),
        )
        .unwrap()
    };
    raw["display_name"] = json!("fresh import");
    let same = compare(&raw);
    assert_eq!(same["topology"]["same_topology"], true);
    assert_eq!(same["patches"]["ink"]["retained"], 1);
    assert_eq!(same["patches"]["ink"]["unconfirmed"], 2);
    assert_eq!(same["next_table"]["links"], scope["table"]["links"]);
    raw["model_provenance"]["samples"][0]["tri"]["vertex_indices"] = json!([0, 2, 1]);
    let ambiguous = compare(&raw);
    assert_eq!(ambiguous["issues"][0]["reason"], "origin_unconfirmed");
    assert_eq!(ambiguous["issues"][0]["particle"], point(&id));
    assert!(ambiguous.get("next_table").is_none());
    raw["model_provenance"]["samples"][0] = json!(sample);
    raw["model_provenance"]["topology_fingerprint"] = json!("3333333333333333");
    let changed = compare(&raw);
    assert_eq!(changed["topology"]["same_topology"], false);
    assert_eq!(changed["issues"][0]["reason"], "import_origin_changed");
    assert!(changed.get("next_table").is_none());
    raw["model_provenance"]["joint_names"] = json!(["other"]);
    let other: Document = serde_json::from_value(raw.clone()).unwrap();
    let mut wrong_owner = bindings(&other);
    wrong_owner["table"]["links"]["groups"][0]["particles"] = json!([point(&id)]);
    let foreign = inspect(
        &other,
        &wrong_owner,
        json!({"kind":"reimport","candidate":raw}),
    )
    .unwrap();
    assert_eq!(foreign["issues"][0]["reason"], "origin_unconfirmed");
}

#[test]
fn parametric_resampling_requires_exact_uv_and_keeps_existing_brush_guards() {
    let doc = editable();
    let mut scope = bindings(&doc);
    let sample = json!({"kind":"sample","patch":"back","section":0,"uv":[0.25,0.25]});
    scope["table"]["links"]["groups"][0]["particles"] = json!([sample]);
    let resample = |spacing: f32| {
        edits(json!([{"op":"resample","part":"face","patch":"back","spacing":spacing}]))
    };
    let exact = inspect(&doc, &scope, resample(0.36)).unwrap();
    assert_eq!(exact["patches"]["back"]["retained"], 4);
    assert_eq!(exact["patches"]["back"]["added"], 32);
    assert_eq!(exact["next_table"]["links"], scope["table"]["links"]);
    let lost = inspect(&doc, &scope, resample(0.5)).unwrap();
    assert_eq!(lost["patches"]["back"]["removed"], 4);
    assert_eq!(lost["issues"][0]["particle"], sample);
    assert!(lost.get("next_table").is_none());
    let proposal = lookup(&doc, &scope["table"], pixel(), Some([3, 4, 5])).unwrap();
    let painted = super::apply(&doc, &proposal["proposal"]);
    scope["table"] = proposal["proposal"]["next_table"].clone();
    assert!(inspect(&painted, &scope, resample(0.5))
        .unwrap_err()
        .contains("no samples in stroke"));
}

#[test]
fn a_new_drawing_or_hidden_cell_prevents_binding_carryover() {
    let doc = editable();
    let scope = bindings(&doc);
    let paint = |glyph: &str| json!({"op":"paint_pixel","action":"__rest","beat":0,"part":"face","canvas":[3,2],"glyph":glyph});
    let erase = json!({"kind":"edits","changes":[{"rep":"front","ops":[paint("..")]}]});
    let erased = inspect(&doc, &scope, erase).unwrap();
    assert_eq!(erased["issues"][0]["reason"], "drawing_address_lost");
    assert!(erased.get("next_table").is_none());
    let same_cell = json!({"kind":"edits","changes":[{"rep":"front","ops":[paint("bb")]}]});
    let changed = inspect(&doc, &scope, same_cell).unwrap();
    assert_eq!(
        changed["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(changed.get("next_table").is_none());
}

#[test]
fn whole_tile_replacement_requires_correspondence_even_at_the_paired_loop_beat() {
    use voxlet_compiler::pipelines::sprite::parts::PngTile;
    let mut raw = json!(editable());
    let tile = |r| PngTile::from_rgba(2, 1, &[r, 2, 3, 255, 4, 5, 6, 255], [3, 2]).unwrap();
    raw["representations"]["front"] = json!({"kind":"pixels","canvas":[8,8],"live":{
        "tiles":{"start":tile(1)},"layers":[{"part":"face","pivot":[3,2],"frames":["start"]}]
    }});
    let doc: Document = serde_json::from_value(raw).unwrap();
    let mut scope = bindings(&doc);
    scope["table"]["action"] = json!("pulse");
    scope["table"]["beat"] = json!(2);
    let replace = json!({"kind":"edits","changes":[{"rep":"front","ops":[{
        "op":"edit_drawing","part":"face","expected_tile":"start","tile":"warp",
        "action":"pulse","beat":0,"change":{"kind":"replace","drawing":tile(9)}
    }]}]});
    let changed = inspect(&doc, &scope, replace.clone()).unwrap();
    assert_eq!(
        changed["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(changed.get("next_table").is_none());
    scope["table"]["beat"] = json!(1);
    let unrelated = inspect(&doc, &scope, replace).unwrap();
    assert_eq!(unrelated["next_table"]["links"], scope["table"]["links"]);
    let proposal = lookup(&doc, &scope["table"], pixel(), Some([10, 20, 30])).unwrap();
    let color = inspect(
        &doc,
        &scope,
        json!({"kind":"edits","changes":proposal["proposal"]["changes"]}),
    )
    .unwrap();
    assert_eq!(color["next_table"], proposal["proposal"]["next_table"]);
}

#[test]
fn session_uses_the_real_pending_changes_and_rejects_closed_drafts() {
    let doc = editable();
    let base = doc.revision().unwrap();
    let scope = bindings(&doc);
    let transition = edits(json!([refine("fine", 0.7)]));
    let mut session = Session::default();
    let mut send = |input: Value| {
        session
            .execute(serde_json::from_value(input).unwrap())
            .map(|o| o.result)
    };
    send(json!({"op":"append","sequence":0,"text":serde_json::to_string(&doc).unwrap()})).unwrap();
    send(json!({"op":"open","revision":base})).unwrap();
    let trial =
        send(json!({"op":"trial","base_revision":base,"changes":transition["changes"]})).unwrap();
    let candidate = &trial["candidate_revision"];
    let request = json!({"op":"identity_draft","scope":scope,"base_revision":base,"candidate_revision":candidate});
    let mut stale = request.clone();
    stale["candidate_revision"] = json!(base);
    assert!(send(stale).is_err());
    let actual = send(request.clone()).unwrap();
    assert_eq!(
        actual["evidence"]["identity_migration"],
        inspect(&doc, &scope, transition).unwrap()
    );
    send(json!({"op":"discard","candidate_revision":candidate})).unwrap();
    assert!(send(request).is_err());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_draft_can_be_reopened_without_migrating_the_active_source() {
    use voxlet_authoring::repository::Index;
    use voxlet_compiler::media::storage::ScratchDir;
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("identity");
    let doc = editable();
    let base = doc.revision().unwrap();
    let transition = edits(json!([refine("fine", 0.7)]));
    Index::create(&root, &doc, Policy::default()).unwrap();
    let command = serde_json::from_value(json!({
        "mode":"trial","operation_id":"fine","base_revision":base,
        "changes":transition["changes"]
    }))
    .unwrap();
    let entry = Index::apply(&root, &command).unwrap();
    let request = serde_json::from_value(json!({
        "base_revision":base,"candidate_revision":entry.candidate_revision,
        "scope":bindings(&doc)
    }))
    .unwrap();
    let report = Index::identity_draft(&root, "fine", &request).unwrap();
    assert_eq!(
        report["evidence"]["identity_migration"]["next_table"]["revision"],
        entry.candidate_revision
    );
    let index = Index::open(&root).unwrap();
    assert_eq!(index.current(&root).unwrap().report.revision, base);
    Index::apply(
        &root,
        &serde_json::from_value(
            json!({"mode":"discard","operation_id":"fine","base_revision":base}),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(Index::identity_draft(&root, "fine", &request).is_err());
}

#[test]
fn discarded_nearest_form_proof_cannot_be_reused_by_an_ordinary_trial() {
    use voxlet_authoring::portable::SessionCommand;
    use voxlet_compiler::entity::REST;

    let mut raw = json!(super::live_doc());
    raw["parts"]["face"]["locked"] = json!([]);
    raw["representations"]["front"]["live"]["layers"][0]["sampling"] = json!("nearest");
    let doc: Document = serde_json::from_value(raw).unwrap();
    let base = doc.revision().unwrap();
    let scope = bindings(&doc);
    let grid = json!({"kind": "bindings", "table": table(&doc)});

    let mut session = Session::default();
    let mut run = |input: Value| session.execute(serde_json::from_value(input).unwrap());
    run(json!({"op": "append", "sequence": 0, "text": serde_json::to_string(&doc).unwrap()}))
        .unwrap();
    run(json!({"op": "open", "revision": base})).unwrap();

    let form = json!({"kind": "form", "input": {
        "stations": [
            {"id": "a", "at": 0, "scale": [2, 1]},
            {"id": "b", "at": 1, "scale": [2, 1]}
        ],
        "target": {
            "kind": "drawing",
            "rep": "front",
            "part": "face",
            "origin": [4, 2],
            "expected_tile": "start",
            "tile": "wide"
        }
    }});
    let staged = run(json!({"op": "shape_trial", "base_revision": base, "tasks": [form]}))
        .unwrap()
        .result;
    let candidate = staged["candidate_revision"].as_str().unwrap();
    let draft_request = |scope: &Value| json!({"op": "identity_draft", "scope": scope, "base_revision": base, "candidate_revision": candidate});

    let proven =
        run(draft_request(&scope)).unwrap().result["evidence"]["identity_migration"].take();
    assert_eq!(proven["next_table"]["revision"], candidate);
    assert_eq!(
        proven["next_table"]["links"]["groups"][0]["cells"],
        json!([[0, 0], [1, 0], [2, 0], [3, 0]])
    );

    let implicit =
        run(draft_request(&grid)).unwrap().result["evidence"]["identity_migration"].take();
    assert_eq!(
        implicit["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(implicit.get("next_table").is_none());

    let exported = run(json!({"op": "export", "revision": candidate})).unwrap();
    let candidate_doc: Document =
        serde_json::from_slice(&exported.files[&format!("sources/{candidate}.json")]).unwrap();
    let drawing = json!(candidate_doc)["representations"]["front"]["live"]["tiles"]["wide"].take();

    run(json!({"op": "discard", "candidate_revision": candidate})).unwrap();
    let replay = run(json!({
        "op": "trial",
        "base_revision": base,
        "changes": [{
            "rep": "front",
            "ops": [{
                "op": "edit_drawing",
                "part": "face",
                "expected_tile": "start",
                "tile": "wide",
                "action": REST,
                "beat": 0,
                "change": {"kind": "replace", "drawing": drawing}
            }]
        }]
    }))
    .unwrap()
    .result;
    assert_eq!(replay["candidate_revision"], candidate);

    let unproved =
        run(draft_request(&scope)).unwrap().result["evidence"]["identity_migration"].take();
    assert_eq!(unproved["candidate_revision"], candidate);
    assert_eq!(
        unproved["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(unproved.get("next_table").is_none());
    assert_ne!(unproved["transition_id"], proven["transition_id"]);

    let mut injected = draft_request(&scope);
    injected["form_traces"] = json!([]);
    assert!(serde_json::from_value::<SessionCommand>(injected)
        .is_err_and(|e| e.to_string().contains("form_traces")));
}

#[test]
fn oblique_surface_shear_transforms_oriented_normals_and_equal_area_radii() {
    let mut raw = json!(editable());
    let ink = &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
    for id in ["p0_0", "p0_1"] {
        ink["shape"]["points"][id]["normal"] = json!([1, 0, 0]);
    }
    let doc: Document = serde_json::from_value(raw).unwrap();
    let canonical_ink =
        json!(&doc)["representations"]["solid"]["nodes"]["face"]["patches"]["ink"].clone();
    let base = doc.revision().unwrap();

    let mut session = Session::default();
    let mut send = |input: Value| {
        session
            .execute(serde_json::from_value(input).unwrap())
            .map(|out| out.result)
    };
    send(json!({"op": "append", "sequence": 0, "text": serde_json::to_string(&doc).unwrap()}))
        .unwrap();
    send(json!({"op": "open", "revision": &base})).unwrap();

    let mut t = table(&doc);
    t["links"] = json!({"kind": "groups", "groups": [{
        "id": "oblique",
        "cells": [[0, 0], [0, 1]],
        "particles": [point("p0_0"), point("p0_1")]
    }]});
    let identity_id = send(json!({
        "op": "save_identity",
        "base_revision": &base,
        "name": "rest",
        "table": t
    }))
    .unwrap()["identity_id"]
        .take();

    // Pure horizontal shear on z in {0, -1} leaves p0_0 stationary while shifting p0_1 to x=1.
    // Both points still count as changed because their [1,0,0] normals and radii transform.
    let trial = send(json!({
        "op": "identity_trial",
        "base_revision": &base,
        "identity_id": identity_id,
        "target": {"name": "rest", "group": "oblique"},
        "edit": {"kind": "deform", "surface": {"delta": [0.0, 0.0, 0.0], "shear_x": 1.0}}
    }))
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    let summary = &trial["identity_summary"];
    assert_eq!(
        (
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (&json!(0), &json!(2), &json!("shared"), &json!([]))
    );

    let accepted = send(json!({
        "op": "accept",
        "base_revision": &base,
        "candidate_revision": &trial["candidate_revision"]
    }))
    .unwrap();
    let patch = send(json!({
        "op": "query",
        "revision": &accepted["revision"],
        "request": {"op": "source", "rep": "solid", "part": "face", "patch": "ink"}
    }))
    .unwrap()["evidence"]["source"]["data"]
        .take();

    let points = &patch["shape"]["points"];
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let radius_scale = 2.0_f64.powf(0.25);
    let approx = |actual: f64, expected: f64| (actual - expected).abs() < 1e-5;
    let assert_vec3 = |actual: &Value, expected: [f64; 3]| {
        let coords = actual.as_array().unwrap();
        assert_eq!(coords.len(), 3);
        for (a, e) in coords.iter().zip(expected) {
            let v = a.as_f64().unwrap();
            assert!(approx(v, e), "expected {e}, got {v}");
        }
    };

    for (id, pos, orig_radius) in [
        ("p0_0", [0.0, 0.0, 0.0], 0.63_f64),
        ("p0_1", [1.0, 0.0, -1.0], 0.25_f64),
    ] {
        let pt = &points[id];
        assert_vec3(&pt["pos"], pos);
        assert_vec3(&pt["normal"], [inv_sqrt2, 0.0, inv_sqrt2]);
        let radius = pt["radius"].as_f64().unwrap();
        let expected_radius = orig_radius * radius_scale;
        assert!(
            approx(radius, expected_radius),
            "{id}: expected radius {expected_radius}, got {radius}"
        );
    }
    assert!(
        points["p0_0"]["radius"].as_f64().unwrap() > points["p0_1"]["radius"].as_f64().unwrap()
    );
    assert_eq!(points["p1_0"], canonical_ink["shape"]["points"]["p1_0"]);
    assert_eq!(patch["strokes"], canonical_ink["strokes"]);
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "history.rs"]
mod history;

fn refine_edge(point_id: &str, parents: [&str; 2]) -> Value {
    json!({
        "op": "refine_edge",
        "part": "face",
        "patch": "ink",
        "point_id": point_id,
        "parents": parents
    })
}

#[test]
fn refine_edge_inherits_same_group_leaves_mixed_unbound_and_tracks_batch_ordinals() {
    let doc = editable();
    let scope = bindings(&doc);
    let mut transition = edits(json!([
        refine_edge("child", ["p0_0", "p1_0"]),
        refine_edge("grandchild", ["p0_0", "child"])
    ]));
    transition["changes"].as_array_mut().unwrap().insert(
        0,
        json!({"rep":"front","ops":[
            {"op":"shift_layer","part":"face","action":"pulse","beat":1,"delta_px":[1,0]}
        ]}),
    );
    let trial = change(&doc, &transition);
    transition["candidate_revision"] = json!(trial.after.revision);
    let report = inspect(&doc, &scope, transition).unwrap();
    let patch = &report["patches"]["ink"];
    assert_eq!(patch["retained"], 3);
    assert_eq!(patch["added"], 2);
    let derivations = patch["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), 2);
    assert_eq!(derivations[0]["operation"], 1);
    assert_eq!(derivations[0]["child"], "child");
    assert_eq!(derivations[0]["parents"], json!(["p0_0", "p1_0"]));
    assert_eq!(derivations[0]["weights"], json!([0.5, 0.5]));
    assert_eq!(
        derivations[0]["inheritance"],
        json!({"kind": "inherited", "group": "edge"})
    );
    assert_eq!(derivations[1]["operation"], 2);
    assert_eq!(derivations[1]["child"], "grandchild");
    assert_eq!(derivations[1]["parents"], json!(["p0_0", "child"]));
    assert_eq!(
        derivations[1]["inheritance"],
        json!({"kind": "inherited", "group": "edge"})
    );

    // Candidate geometry uses the real compiler midpoint, not caller-supplied coordinates.
    let points = &json!(&trial.candidate)["representations"]["solid"]["nodes"]["face"]["patches"]
        ["ink"]["shape"]["points"];
    assert_eq!(points["child"]["pos"], json!([0.5, 0.0, 0.0]));
    assert_eq!(points["child"]["normal"], json!([0.0, -1.0, 0.0]));
    assert_eq!(points["grandchild"]["pos"], json!([0.25, 0.0, 0.0]));

    let next = &report["next_table"];
    assert_eq!(next["revision"], trial.candidate.revision().unwrap());
    let linked = lookup(
        &trial.candidate,
        next,
        json!({"kind": "surface", "particle": point("child")}),
        None,
    )
    .unwrap();
    assert_eq!(linked["group"]["id"], "edge");
    assert_eq!(linked["group"]["particles"].as_array().unwrap().len(), 4);

    // Mixed groups do not claim the midpoint child; it stays unbound.
    let mut mixed_scope = bindings(&doc);
    mixed_scope["table"]["links"]["groups"] = json!([
        {"id": "left", "cells": [[0, 0]], "particles": [point("p0_0")]},
        {"id": "right", "cells": [[1, 0]], "particles": [point("p1_0")]}
    ]);
    let mixed = inspect(
        &doc,
        &mixed_scope,
        edits(json!([refine_edge("child", ["p0_0", "p1_0"])])),
    )
    .unwrap();
    assert_eq!(
        mixed["patches"]["ink"]["derivations"][0]["inheritance"]["kind"],
        "different_groups"
    );
    assert_eq!(mixed["next_table"]["links"], mixed_scope["table"]["links"]);
}

#[test]
fn refine_edge_rejects_invalid_or_repeated_ids_locks_and_forged_position() {
    let doc = editable();
    let scope = bindings(&doc);
    let op = refine_edge("child", ["p0_0", "p1_0"]);

    for bad_id in ["", "bad/id", ".."] {
        assert!(inspect(
            &doc,
            &scope,
            edits(json!([refine_edge(bad_id, ["p0_0", "p1_0"])]))
        )
        .is_err());
    }
    assert!(inspect(
        &doc,
        &scope,
        edits(json!([refine_edge("p0_0", ["p0_0", "p1_0"])]))
    )
    .unwrap_err()
    .contains("already exists"));
    assert!(
        inspect(&doc, &scope, edits(json!([op.clone(), op.clone()])))
            .unwrap_err()
            .contains("already exists")
    );

    for lock in ["shape", "color"] {
        let mut raw = json!(editable());
        raw["parts"]["face"]["locked"] = json!([lock]);
        let locked: Document = serde_json::from_value(raw).unwrap();
        assert!(
            inspect(&locked, &bindings(&locked), edits(json!([op.clone()])))
                .unwrap_err()
                .contains("locked")
        );
    }

    for (field, value) in [
        ("pos", json!([9.0, 0.0, 0.0])),
        (
            "point",
            json!({"pos": [9.0, 0.0, 0.0], "normal": [0.0, -1.0, 0.0], "radius": 0.5}),
        ),
    ] {
        let mut forged = op.clone();
        forged[field] = value;
        assert!(
            serde_json::from_value::<Mutation>(json!({"rep": "solid", "ops": [forged]}))
                .is_err_and(|e| e.to_string().contains(field))
        );
    }
}

#[test]
fn repair_gap_accepts_open_diamond_and_rejects_occupied_erased_or_repeated_center() {
    let pt =
        |x: f32, z: f32| json!({"pos": [x, 0.0, z], "normal": [0.0, -1.0, 0.0], "radius": 0.79});
    let build = |extra: Option<&str>, erase: bool| -> Document {
        let mut raw = json!(editable());
        let patch = &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
        let mut points = serde_json::Map::from_iter([
            ("left".to_owned(), pt(-1.0, 0.0)),
            ("right".to_owned(), pt(1.0, 0.0)),
            ("top".to_owned(), pt(0.0, 1.0)),
            ("bottom".to_owned(), pt(0.0, -1.0)),
        ]);
        if let Some(id) = extra {
            points.insert(id.to_owned(), pt(0.0, 0.0));
        }
        patch["shape"]["points"] = Value::Object(points);
        patch["strokes"] = if let (Some(id), true) = (extra, erase) {
            json!([{"id": "gone", "region": {"kind": "point", "id": id}, "effect": {"kind": "erase"}}])
        } else {
            json!([])
        };
        serde_json::from_value(raw).unwrap()
    };
    let repair = |point_id: &str| {
        json!({
            "op": "repair_gap",
            "part": "face",
            "patch": "ink",
            "point_id": point_id,
            "parents": ["left", "right"],
            "witnesses": ["top", "bottom"]
        })
    };

    let open = build(None, false);
    let open_scope = surface(&open, "ink", json!([]));
    let ok = inspect(&open, &open_scope, edits(json!([repair("center")]))).unwrap();
    assert_eq!(ok["patches"]["ink"]["retained"], 4);
    assert_eq!(ok["patches"]["ink"]["added"], 1);
    assert_eq!(ok["patches"]["ink"]["removed"], 0);

    // Repeating the same repair with a different child ID is rejected once the center is filled.
    assert!(inspect(
        &open,
        &open_scope,
        edits(json!([repair("center"), repair("center_dup")]))
    )
    .is_err());

    // Any existing sample at the center blocks repair_gap, including an erased one.
    for erase in [false, true] {
        let occupied = build(Some("existing"), erase);
        let scope = surface(&occupied, "ink", json!([]));
        assert!(inspect(&occupied, &scope, edits(json!([repair("center")]))).is_err());
    }
}

#[test]
fn collapse_edge_preserves_current_connectivity_including_after_update_point() {
    let pt = |pos: [f32; 3]| json!({"pos": pos, "normal": [0.0, -1.0, 0.0], "radius": 0.6});
    let build = |right: [f32; 3]| -> Document {
        let mut raw = json!(editable());
        let patch = &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
        patch["shape"]["points"] = json!({
            "left": pt([0.0, 0.0, 0.0]),
            "mid": pt([1.0, 0.0, 0.0]),
            "right": pt(right)
        });
        patch["strokes"] = json!([]);
        serde_json::from_value(raw).unwrap()
    };
    let collapse = json!({
        "op": "collapse_edge",
        "part": "face",
        "patch": "ink",
        "keep": "left",
        "remove": "mid"
    });

    // On a unit-spaced line with radius 0.6, removing mid disconnects right from left.
    let line = build([2.0, 0.0, 0.0]);
    let line_scope = surface(&line, "ink", json!([]));
    assert!(inspect(&line, &line_scope, edits(json!([collapse.clone()]))).is_err());

    // When right is already linked to left, collapsing mid into left succeeds.
    let triangle = build([0.5, 0.0, 0.8]);
    let tri_scope = surface(&triangle, "ink", json!([]));
    let ok = inspect(&triangle, &tri_scope, edits(json!([collapse.clone()]))).unwrap();
    assert_eq!(ok["patches"]["ink"]["retained"], 2);
    assert_eq!(ok["patches"]["ink"]["removed"], 1);

    // An intervening update_point that breaks the left-right link makes the same collapse fail.
    let move_right = json!({
        "op": "update_point",
        "part": "face",
        "patch": "ink",
        "point_id": "right",
        "point": pt([2.0, 0.0, 0.0])
    });
    assert!(inspect(&triangle, &tri_scope, edits(json!([move_right, collapse]))).is_err());
}
