//! One static design registered to two distinct source coordinate systems.
use serde_json::{json, Value};
use voxlet_authoring::portable::{Output, Session};
use voxlet_compiler::{
    entity::{Document, Lock, AUTHORING_VERSION, REST},
    pipelines::sprite::parts::PngTile,
};

fn source() -> Document {
    let tile = PngTile::from_rgba(2, 1, &[8, 9, 10, 127, 45, 46, 47, 255], [5, 1]).unwrap();
    serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION,"entity_id":"sample",
        "parts":{"panel":{"role":"panel"}},
        "actions":{"hold":{"beats_ms":[0,100]}},
        "representations":{
            "ink":{"kind":"pixels","canvas":[12,6],"live":{
                "tiles":{"original":tile},
                "layers":[{"part":"panel","pivot":[6,1],"sampling":"nearest",
                    "anchors":{"peg":[6,1]},"frames":["original"]}]
            }},
            "solid":{"kind":"surface","spacing":0.5,"nodes":{"panel":{
                "offset":[7,9,11],"anchors":{"peg":[1,2,3]},
                "patches":{"strip":{"center":[1,2,3],"rotation_deg":[0,0,90],
                    "material":{"rgb":[33,44,55]},"shape":{"kind":"points","points":{
                        "rim":{"pos":[2,-2,-1],"normal":[0,0,1],"radius":0.5},
                        "slope":{"pos":[1,1,-1],"normal":[1,1,0],"radius":0.25,
                            "material":{"rgb":[17,23,42]}},
                        "fixed":{"pos":[3,2,1],"normal":[1,0,0],"radius":0.125}
                    }}
                }}
            }}}
        }
    }))
    .unwrap()
}

fn form(target: Value) -> Value {
    json!({"kind":"form","input":{
        "stations":[{"id":"a","at":0,"scale":[4,0.25]},{"id":"b","at":1,"scale":[4,0.25]}],
        "landmarks":[{"id":"rim","point":[1,0.5,-1]}],"target":target
    }})
}

fn ink() -> Value {
    form(
        json!({"kind":"drawing","rep":"ink","part":"panel","origin":[6,1],
        "expected_tile":"original","tile":"wide"}),
    )
}

fn solid() -> Value {
    form(
        json!({"kind":"surface","origin":[1,2,3],"unit":2,"right":[1,0,0],"down":[0,0,-1],
        "source":{"rep":"solid","part":"panel","patch":"strip",
            "region":{"kind":"points","ids":["rim","slope"]}},"anchors":["rim"]}),
    )
}

fn step(s: &mut Session, command: Value) -> Result<Output, String> {
    s.execute(serde_json::from_value(command).unwrap())
}

fn open(doc: &Document) -> (Session, String) {
    let mut s = Session::default();
    let base = doc.revision().unwrap();
    step(
        &mut s,
        json!({"op":"append","sequence":0,"text":serde_json::to_string(doc).unwrap()}),
    )
    .unwrap();
    step(&mut s, json!({"op":"open","revision":base})).unwrap();
    (s, base)
}

fn binding_scope(doc: &Document) -> Value {
    json!({"kind":"bindings","table":{
        "entity_id":doc.entity_id,"revision":doc.revision().unwrap(),
        "pixels":"ink","surface":"solid","part":"panel","action":REST,"beat":0,
        "links":{"kind":"groups","groups":[{"id":"edge","cells":[[0,0]],
            "particles":[{"kind":"point","patch":"strip","point_id":"rim"}]}]}
    }})
}

fn assert_no_form_traces(value: &Value) {
    assert!(!value.to_string().contains("\"form_traces\""), "{value}");
}

fn expected_table(scope: &Value, candidate: &str, cells: Option<Value>) -> Value {
    let mut table = scope["table"].clone();
    table["revision"] = json!(candidate);
    if let Some(cells) = cells {
        table["links"]["groups"][0]["cells"] = cells;
    }
    table
}

fn check_report(report: &Value, scope: &Value, candidate: &str, cells: Option<Value>) {
    assert_eq!(report["patches"]["strip"]["retained"], 3);
    assert_eq!(report["issues"], json!([]));
    assert_eq!(report["trial"]["eligible"], true);
    assert_eq!(
        report["next_table"],
        expected_table(scope, candidate, cells)
    );
}

fn draft_identity(s: &mut Session, base: &str, scope: &Value, cand: &str) -> Result<Value, String> {
    let cmd =
        json!({"op":"identity_draft","scope":scope,"base_revision":base,"candidate_revision":cand});
    step(s, cmd).map(|o| o.result)
}

fn stage_and_inspect(s: &mut Session, base: &str, scope: &Value, tasks: Value) -> (String, Value) {
    let trial = step(
        s,
        json!({"op":"shape_trial","base_revision":base,"tasks":tasks}),
    )
    .unwrap()
    .result;
    assert!(trial["trial"].get("mutations").is_none());
    assert_no_form_traces(&trial);
    let cand = trial["candidate_revision"].as_str().unwrap().to_owned();
    let result = draft_identity(s, base, scope, &cand).unwrap();
    assert_no_form_traces(&result);
    (cand, result["evidence"]["identity_migration"].clone())
}

fn surface_point(s: &mut Session, rev: &str, point_id: &str) -> Value {
    let req =
        json!({"op":"source","rep":"solid","part":"panel","patch":"strip","point_id":point_id});
    step(s, json!({"op":"query","revision":rev,"request":req}))
        .unwrap()
        .result["evidence"]["source"]["data"]
        .take()
}

fn query_identity(
    s: &mut Session,
    rev: &str,
    table: &Value,
    from: Value,
    rgb: Option<[u8; 3]>,
) -> Result<Value, String> {
    let mut req = json!({"op":"identity","table":table,"from":from});
    if let Some(rgb) = rgb {
        req["rgb"] = json!(rgb);
    }
    step(s, json!({"op":"query","revision":rev,"request":req}))
        .map(|mut o| o.result["evidence"]["identity"].take())
}

#[test]
fn compact_form_drafts_preserve_and_discard_bindings() {
    let doc = source();
    let (mut s, base) = open(&doc);
    let before = export(&mut s, &base);
    let scope = binding_scope(&doc);
    let widened = json!([[0, 0], [1, 0], [2, 0], [3, 0]]);

    // Surface-only preserves links; reverse mixed order widens to four cells; both discard cleanly.
    for (tasks, cells) in [
        (json!([solid()]), None),
        (json!([solid(), ink()]), Some(widened)),
    ] {
        let (cand, report) = stage_and_inspect(&mut s, &base, &scope, tasks);
        check_report(&report, &scope, &cand, cells);
        assert!(draft_identity(&mut s, &base, &scope, &base).is_err());
        assert!(draft_identity(&mut s, &cand, &scope, &cand).is_err());
        assert_eq!(export(&mut s, &base), before);
        step(&mut s, json!({"op":"discard","candidate_revision":cand})).unwrap();
        assert!(draft_identity(&mut s, &base, &scope, &cand).is_err());
    }
}

fn accept_color_proposal(s: &mut Session, base: &str, recolor: &Value) -> (String, Value) {
    let proposal = &recolor["proposal"];
    assert_eq!(proposal["base_revision"], base);
    assert_eq!(proposal["eligible"], true);
    let candidate = proposal["candidate_revision"].as_str().unwrap().to_owned();
    let next_table = proposal["next_table"].clone();
    assert_eq!(next_table["revision"], candidate);
    let staged = step(
        s,
        json!({"op":"trial","base_revision":base,"changes":proposal["changes"]}),
    )
    .unwrap()
    .result;
    assert_eq!(staged["candidate_revision"], candidate);
    assert_eq!(staged["trial"]["eligible"], true);
    step(
        s,
        json!({"op":"accept","base_revision":base,"candidate_revision":candidate}),
    )
    .unwrap();
    (candidate, next_table)
}

#[test]
fn mixed_form_accept_and_reverse_paint_via_rim() {
    let doc = source();
    let (mut s, base) = open(&doc);
    let scope = binding_scope(&doc);
    let cells = json!([[0, 0], [1, 0], [2, 0], [3, 0]]);

    // First recolor via pixel [0, 0] on the original scope, then widen via mixed form.
    let first_rgb = [9_u8, 31, 120];
    let first_recolor = query_identity(
        &mut s,
        &base,
        &scope["table"],
        json!({"kind":"pixel","cell":[0,0]}),
        Some(first_rgb),
    )
    .unwrap();
    assert_eq!(first_recolor["group"]["id"], "edge");
    assert_eq!(first_recolor["group"]["cells"], json!([[0, 0]]));
    let (first_rev, first_table) = accept_color_proposal(&mut s, &base, &first_recolor);
    let first_scope = json!({"kind":"bindings","table":first_table});
    let first_val = export(&mut s, &first_rev);
    let first_layer = &first_val["representations"]["ink"]["live"]["layers"][0];
    let first_frame = first_layer["keys"][REST][0]["frame"].as_u64().unwrap() as usize;
    let expected_tile = first_layer["frames"][first_frame].as_str().unwrap();
    let mut widened_ink = ink();
    widened_ink["input"]["target"]["expected_tile"] = json!(expected_tile);

    let (mixed, report) = stage_and_inspect(
        &mut s,
        &first_rev,
        &first_scope,
        json!([widened_ink, solid()]),
    );
    check_report(&report, &first_scope, &mixed, Some(cells.clone()));
    let widened = &report["next_table"];
    step(
        &mut s,
        json!({"op":"accept","base_revision":first_rev,"candidate_revision":mixed}),
    )
    .unwrap();
    assert!(draft_identity(&mut s, &first_rev, &first_scope, &mixed).is_err());

    // Recolor via surface rim using the carried binding table.
    let [rim_before, slope_before, fixed_before] =
        ["rim", "slope", "fixed"].map(|id| surface_point(&mut s, &mixed, id));
    let rim =
        json!({"kind":"surface","particle":{"kind":"point","patch":"strip","point_id":"rim"}});
    let new_rgb = [190_u8, 80, 40];
    let recolor = query_identity(&mut s, &mixed, widened, rim.clone(), Some(new_rgb)).unwrap();
    assert_eq!(recolor["group"]["id"], "edge");
    assert_eq!(recolor["group"]["cells"], cells);
    let first_rgba = [first_rgb[0], first_rgb[1], first_rgb[2], 127];
    assert_eq!(
        recolor["rgba"],
        json!([first_rgba, first_rgba, first_rgba, first_rgba])
    );
    assert_eq!(recolor["materials"][0]["rgb"], json!(first_rgb));
    let (painted, painted_table) = accept_color_proposal(&mut s, &mixed, &recolor);

    // Verify four-cell mapping, left vs right pixels/alpha, untouched hold action, and surface points.
    let painted_val = export(&mut s, &painted);
    let painted_doc: Document = serde_json::from_value(painted_val.clone()).unwrap();
    let left = [new_rgb[0], new_rgb[1], new_rgb[2], 127];
    let right = [45_u8, 46, 47, 255];
    let all_cells = [
        [0, 0],
        [1, 0],
        [2, 0],
        [3, 0],
        [4, 0],
        [5, 0],
        [6, 0],
        [7, 0],
    ];
    let (rest_frame, rest_rgba) = painted_doc
        .source_cells("ink", "panel", REST, 0, &all_cells)
        .unwrap();
    assert_eq!(
        rest_rgba,
        [left, left, left, left, right, right, right, right]
    );
    let live = &painted_val["representations"]["ink"]["live"];
    let tile_name = live["layers"][0]["frames"][rest_frame].as_str().unwrap();
    let tile: PngTile = serde_json::from_value(live["tiles"][tile_name].clone()).unwrap();
    assert_eq!(tile.origin, [2, 1]);
    assert_eq!(
        tile.rgba([12, 6]).unwrap().2,
        [left.repeat(4), right.repeat(4)].concat()
    );
    assert!(live["layers"][0]["keys"].get("hold").is_none());
    for beat in [0, 1] {
        let (frame, hold_rgba) = painted_doc
            .source_cells("ink", "panel", "hold", beat, &[[0, 0], [1, 0]])
            .unwrap();
        assert_eq!(frame, 0);
        assert_eq!(hold_rgba, [[8, 9, 10, 127], right]);
    }
    let rim_after = surface_point(&mut s, &painted, "rim");
    assert_eq!(rim_after["point"], rim_before["point"]);
    assert_eq!(rim_after["material"]["rgb"], json!(new_rgb));
    assert_eq!(surface_point(&mut s, &painted, "slope"), slope_before);
    assert_eq!(surface_point(&mut s, &painted, "fixed"), fixed_before);

    // Reject stale table; verify identity readback by rim and by cell.
    assert!(query_identity(&mut s, &painted, widened, rim.clone(), None).is_err());
    let read_back = query_identity(&mut s, &painted, &painted_table, rim, None).unwrap();
    assert_eq!(read_back["group"]["id"], "edge");
    assert_eq!(read_back["group"]["cells"], cells);
    assert_eq!(read_back["rgba"], json!([left, left, left, left]));
    assert_eq!(read_back["materials"][0]["rgb"], json!(new_rgb));
    for ch in ["metallic", "roughness", "emissive"] {
        assert_eq!(read_back["materials"][0][ch], recolor["materials"][0][ch]);
    }
    assert_eq!(
        query_identity(
            &mut s,
            &painted,
            &painted_table,
            json!({"kind":"pixel","cell":[3,0]}),
            None
        )
        .unwrap(),
        read_back
    );
    assert!(query_identity(
        &mut s,
        &painted,
        &painted_table,
        json!({"kind":"pixel","cell":[4,0]}),
        None
    )
    .is_err());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn reopened_form_draft_replays_the_stored_drawing_replacement() {
    use voxlet_authoring::{guard::Policy, query::Query, repository::Index};
    use voxlet_compiler::media::storage::ScratchDir;

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("form");
    let doc = source();
    let base = doc.revision().unwrap();
    let scope = binding_scope(&doc);
    Index::create(&root, &doc, Policy::default()).unwrap();
    let cmd = serde_json::from_value(json!({"mode":"shape_trial","operation_id":"widen","base_revision":base,"tasks":[ink(),solid()]})).unwrap();
    let entry = Index::apply(&root, &cmd).unwrap();
    assert_no_form_traces(&json!(entry));
    let request = serde_json::from_value(
        json!({"base_revision":base,"candidate_revision":entry.candidate_revision,"scope":scope}),
    )
    .unwrap();
    let result = Index::identity_draft(&root, "widen", &request).unwrap();
    assert_no_form_traces(&result);
    let report = &result["evidence"]["identity_migration"];
    check_report(
        report,
        &scope,
        &entry.candidate_revision,
        Some(json!([[0, 0], [1, 0], [2, 0], [3, 0]])),
    );
    let stale = serde_json::from_value(
        json!({"base_revision":base,"candidate_revision":base,"scope":scope}),
    )
    .unwrap();
    assert!(Index::identity_draft(&root, "widen", &stale).is_err());

    let index = Index::open(&root).unwrap();
    assert_eq!(index.current(&root).unwrap().report.revision, base);
    assert_no_form_traces(
        index
            .trial_summary(&root, "widen")
            .unwrap()
            .shape_summary
            .as_ref()
            .unwrap(),
    );

    // Identical stored mutations without private form proof must not carry links.
    let stored = index.trial_result(&root, "widen").unwrap();
    assert!(stored["form_traces"]
        .as_array()
        .is_some_and(|t| t.len() == 1));
    let stateless_q: Query = serde_json::from_value(json!({"op":"identity_migration","scope":scope,"transition":{"kind":"edits","changes":stored["mutations"],"candidate_revision":entry.candidate_revision}})).unwrap();
    let stateless =
        stateless_q.run(&doc, &Policy::default()).unwrap()["evidence"]["identity_migration"].take();
    assert_eq!(stateless["base_revision"], base);
    assert_eq!(stateless["candidate_revision"], entry.candidate_revision);
    assert_eq!(stateless["patches"]["strip"]["retained"], 3);
    assert_eq!(
        stateless["issues"][0]["reason"],
        "drawing_correspondence_required"
    );
    assert!(stateless.get("next_table").is_none());
    assert!(report["transition_id"].is_string() && stateless["transition_id"].is_string());
    assert_ne!(report["transition_id"], stateless["transition_id"]);

    let discard = serde_json::from_value(
        json!({"mode":"discard","operation_id":"widen","base_revision":base}),
    )
    .unwrap();
    Index::apply(&root, &discard).unwrap();
    assert!(Index::identity_draft(&root, "widen", &request).is_err());

    // Re-stage, accept with a host-owned binding table, then restore the original revision.
    let again = serde_json::from_value(json!({"mode":"shape_trial","operation_id":"widen_again","base_revision":base,"tasks":[ink(),solid()]})).unwrap();
    let staged = Index::apply(&root, &again).unwrap();
    assert_eq!(staged.candidate_revision, entry.candidate_revision);
    let reopened = Index::identity_draft(&root, "widen_again", &request).unwrap();
    let widened_table: Value = reopened["evidence"]["identity_migration"]["next_table"].clone();
    assert_eq!(widened_table, report["next_table"]);
    let accept = serde_json::from_value(json!({"mode":"accept","operation_id":"widen_again","base_revision":base,"candidate_revision":staged.candidate_revision})).unwrap();
    Index::apply(&root, &accept).unwrap();
    assert!(Index::identity_draft(&root, "widen_again", &request).is_err());
    let read_identity =
        |current: &Document, table: &Value, cell: [i32; 2]| -> Result<Value, String> {
            let q: Query = serde_json::from_value(
                json!({"op":"identity","table":table,"from":{"kind":"pixel","cell":cell}}),
            )
            .unwrap();
            q.run(current, &Policy::default())
                .map(|mut o| o["evidence"]["identity"].take())
        };
    let accepted = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    assert_eq!(accepted.revision().unwrap(), staged.candidate_revision);
    assert_eq!(
        read_identity(&accepted, &widened_table, [3, 0]).unwrap()["group"]["id"],
        "edge"
    );
    assert!(read_identity(&accepted, &scope["table"], [0, 0]).is_err());
    let restore = serde_json::from_value(json!({"mode":"restore","operation_id":"undo_widen","base_revision":staged.candidate_revision,"revision":base})).unwrap();
    Index::apply(&root, &restore).unwrap();
    let restored = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    assert_eq!(restored.revision().unwrap(), base);
    assert_eq!(
        read_identity(&restored, &scope["table"], [0, 0]).unwrap()["group"]["id"],
        "edge"
    );
    assert!(read_identity(&restored, &widened_table, [3, 0]).is_err());
}

fn export(s: &mut Session, revision: &str) -> Value {
    let archive = step(s, json!({"op":"export","revision":revision})).unwrap();
    let doc: Document =
        serde_json::from_slice(&archive.files[&format!("sources/{revision}.json")]).unwrap();
    assert_eq!(doc.revision().unwrap(), revision);
    serde_json::to_value(doc).unwrap()
}

fn query(s: &mut Session, revision: &str, task: Value) -> Value {
    step(
        s,
        json!({"op":"query","revision":revision,"request":{"op":"shape_math","task":task}}),
    )
    .unwrap()
    .result["evidence"]
        .take()
}

#[track_caller]
fn near(actual: &Value, expected: f64) {
    assert!(
        (actual.as_f64().unwrap() - expected).abs() < 1e-5,
        "{actual} != {expected}"
    );
}

#[test]
fn one_design_compiles_both_sources_without_baking_the_joint_into_the_patch() {
    let (mut s, base) = open(&source());
    let before = export(&mut s, &base);
    let flat = query(&mut s, &base, ink());
    let depth = query(&mut s, &base, solid());
    assert_eq!(flat["landmarks"], depth["landmarks"]);
    assert_eq!(depth["landmarks"][0]["to"], json!([4., 0.5, -0.25]));
    let trial = step(
        &mut s,
        json!({"op":"shape_trial","base_revision":base,"tasks":[ink(),solid()]}),
    )
    .unwrap()
    .result;
    assert_eq!(trial["trial"]["generated_ops"], 3);
    assert!(trial["trial"].get("mutations").is_none());
    let summaries = &trial["shape_summary"];
    assert_eq!(summaries[0]["source"], flat["source"]);
    assert_eq!(summaries[1]["source"], depth["source"]);
    assert_eq!(summaries[0]["scope"]["action"], REST);
    assert_eq!(summaries[1]["scope"]["patch"], "strip");
    let report = &depth["source"];
    assert_eq!(report["updated"], 2);
    assert_eq!(report["actions_to_review"], 1);
    let position = &report["anchors"][0]["to"];
    near(&position[0], 9.);
    near(&position[1], 2.5);
    near(&position[2], 2.);
    // Equal tangent area is compatible with a highly elongated footprint.
    assert_eq!(report["sampled_volume_ratio"], json!([1., 1.]));
    let worst = &report["worst_disc_shortfall"];
    assert_eq!(worst["point_id"], "rim");
    near(&worst["semi_axes"][0], 0.125);
    near(&worst["semi_axes"][1], 2.);
    near(&worst["aspect"], 16.);
    near(&worst["major_shortfall"], 1.5);

    let candidate = trial["candidate_revision"].as_str().unwrap();
    let profile = json!({"kind":"layer_profile","input":{"rep":"ink","part":"panel","rows":[1]}});
    for (revision, spans) in [(&base[..], json!([[5, 7]])), (candidate, json!([[2, 10]]))] {
        assert_eq!(
            query(&mut s, revision, profile.clone())["source"]["rows"][0]["spans"],
            spans
        );
    }
    let preview = export(&mut s, candidate);
    assert_eq!(export(&mut s, &base), before);
    step(
        &mut s,
        json!({"op":"accept","base_revision":base,"candidate_revision":candidate}),
    )
    .unwrap();
    assert_eq!(export(&mut s, candidate), preview);
    let old = &before["representations"];
    let next = &preview["representations"];
    check_ink(&old["ink"]["live"], &next["ink"]["live"]);
    check_panel(
        &old["solid"]["nodes"]["panel"],
        &next["solid"]["nodes"]["panel"],
    );
}

fn check_ink(old: &Value, live: &Value) {
    assert_eq!(live["tiles"]["original"], old["tiles"]["original"]);
    let layer = &live["layers"][0];
    assert_eq!(layer["frames"], json!(["original", "wide"]));
    assert_eq!(layer["keys"][REST][0]["frame"], 1);
    assert!(layer["keys"].get("hold").is_none());
    assert_eq!(layer["anchors"]["peg"], json!([6., 1.]));
    let tile: PngTile = serde_json::from_value(live["tiles"]["wide"].clone()).unwrap();
    assert_eq!(tile.origin, [2, 1]);
    let pixels = tile.rgba([12, 6]).unwrap().2;
    assert_eq!(
        pixels,
        [[8, 9, 10, 127].repeat(4), [45, 46, 47, 255].repeat(4)].concat()
    );
}

fn check_panel(old: &Value, panel: &Value) {
    assert_eq!(panel["offset"], old["offset"]);
    assert_eq!(panel["anchors"], old["anchors"]);
    let points = &panel["patches"]["strip"]["shape"]["points"];
    let original = &old["patches"]["strip"]["shape"]["points"];
    assert_eq!(points["fixed"], original["fixed"]);
    assert_eq!(points["slope"]["material"], original["slope"]["material"]);
    // A quarter-turn exchanges X/Y. In patch coordinates the derivative
    // is diag(1/4,4,1). Transform the normal by its inverse transpose.
    let rim = &points["rim"];
    near(&rim["pos"][0], 0.5);
    near(&rim["pos"][1], -8.);
    near(&rim["pos"][2], -1.);
    near(&rim["radius"], 0.5);
    let slope = &points["slope"];
    near(&slope["normal"][0], 16. / 257_f64.sqrt());
    near(&slope["normal"][1], 1. / 257_f64.sqrt());
    near(&slope["normal"][2], 0.);
    near(&slope["radius"], 0.25 * (257_f64 / 32.).sqrt().sqrt());
}

#[test]
fn redistributing_lengths_moves_the_same_section_and_preserves_exterior_samples() {
    let (mut s, base) = open(&source());
    // Weights (4.5, 4.5, 3) divide a fixed length of four into (1.5, 1.5, 1).
    // The original tile row [0,1] now covers [0,3] in design units.
    let stations = json!([
        {"id":"top","at":0},
        {"id":"rim","at":0.5,"length_scale":9,"scale":[3,0.5],"shift":[1,0]},
        {"id":"edge","at":1,"length_scale":9},
        {"id":"bottom","at":4}
    ]);
    let mut flat = ink();
    let mut depth = solid();
    flat["input"]["stations"] = stations.clone();
    depth["input"]["stations"] = stations;
    depth["input"]["target"]["source"]["region"] = json!({"kind":"all"});
    let result = step(
        &mut s,
        json!({"op":"shape_trial","base_revision":base,"tasks":[flat,depth]}),
    )
    .unwrap()
    .result;
    let surface = &result["shape_summary"][1]["source"];
    assert_eq!(surface["selected"], 3);
    assert_eq!(surface["updated"], 2);
    let p = &surface["anchors"][0]["to"];
    // Both use (x,h,d) = (4,1.5,-0.5). The 3D frame has unit length 2.
    near(&p[0], 9.);
    near(&p[1], 3.);
    near(&p[2], 0.);
    let candidate = result["candidate_revision"].as_str().unwrap();
    let measure = json!({"kind":"layer_profile","input":{"rep":"ink","part":"panel","rows":[2]}});
    let profile = query(&mut s, candidate, measure);
    assert_eq!(profile["source"]["rows"][0]["spans"], json!([[4, 10]]));
    assert_eq!(profile["source"]["bounds"][3], 3);
    let fixed = |doc: Value| {
        doc["representations"]["solid"]["nodes"]["panel"]["patches"]["strip"]["shape"]["points"]
            ["fixed"]
            .clone()
    };
    assert_eq!(
        fixed(export(&mut s, &base)),
        fixed(export(&mut s, candidate))
    );
}

#[test]
fn discarding_both_changes_restores_the_original_and_rejects_stale_approval() {
    let (mut s, base) = open(&source());
    let before = export(&mut s, &base);
    let plan = json!({"op":"shape_trial","base_revision":base,"tasks":[ink(),solid()]});
    let candidate = step(&mut s, plan.clone()).unwrap().result["candidate_revision"].take();
    let accept = json!({"op":"accept","base_revision":base,"candidate_revision":candidate});
    let stale = json!({"op":"accept","base_revision":candidate,"candidate_revision":candidate});
    assert!(step(&mut s, stale).is_err());
    step(
        &mut s,
        json!({"op":"discard","candidate_revision":candidate}),
    )
    .unwrap();
    assert!(step(&mut s, accept.clone()).is_err());
    assert!(step(&mut s, json!({"op":"export","revision":candidate})).is_err());
    assert_eq!(export(&mut s, &base), before);
    assert_eq!(
        step(&mut s, plan.clone()).unwrap().result["candidate_revision"],
        candidate
    );
    step(&mut s, accept).unwrap();
    assert!(step(&mut s, plan).is_err_and(|e| e.contains("base revision")));
}

#[test]
fn a_conflicting_second_task_never_leaves_the_first_staged() {
    let (mut s, base) = open(&source());
    let mut outside = solid();
    outside["input"]["target"]["anchors"] = json!(["fixed"]);
    let mut stale = ink();
    stale["input"]["target"]["expected_tile"] = json!("another");
    let warp = json!({"kind":"warp","input":{
        "registered_canvas":[12,6],"positions":[[5,1],[7,1],[7,2],[5,2]],
        "triangles":[[0,1,2],[0,2,3]],"handles":[{"vertex":0,"target":[6,1]}],
        "drawing":{"rep":"ink","part":"panel","action":REST,"beat":0,
            "expected_tile":"original","tile":"offset"}
    }});
    let morph = json!({"kind":"deform","input":{
        "target":solid()["input"]["target"]["source"],"name":"move",
        "steps":[{"field":{"kind":"translate","delta":[0,0,1]}}]
    }});
    for (tasks, reason) in [
        ([ink(), ink()], "same drawing beat"),
        ([ink(), warp], "same drawing beat"),
        ([solid(), solid()], "repeated form patch"),
        ([solid(), morph], "before deriving morphs"),
        ([ink(), outside], "outside the selected points"),
        ([solid(), stale], "expected_tile"),
    ] {
        let failed = step(
            &mut s,
            json!({"op":"shape_trial","base_revision":base,"tasks":tasks}),
        );
        let message = failed.err().unwrap();
        assert!(message.contains(reason), "{message}");
    }
    step(
        &mut s,
        json!({"op":"shape_trial","base_revision":base,"tasks":[solid(),ink()]}),
    )
    .unwrap();
}

#[test]
fn disjoint_point_domains_on_one_patch_replay_from_the_same_revision() {
    let (mut s, base) = open(&source());
    let before = export(&mut s, &base);
    let on = |id: &str| {
        let mut task = solid();
        task["input"]["target"]["source"]["region"]["ids"] = json!([id]);
        task["input"]["target"]["anchors"] = json!([id]);
        task
    };
    let first = on("rim");
    let mut second = on("slope");
    for k in 0..2 {
        second["input"]["stations"][k]["scale"] = json!([1.5, 2.]);
    }
    let mut entire = solid();
    entire["input"]["target"]["source"]["region"] = json!({"kind":"all"});
    for tasks in [
        vec![first.clone(), second.clone(), solid()],
        vec![first.clone(), entire.clone()],
        vec![entire, second.clone()],
    ] {
        let result = step(
            &mut s,
            json!({"op":"shape_trial","base_revision":base,"tasks":tasks}),
        );
        assert!(result.is_err_and(|e| e.contains("repeated form patch")));
    }
    let plan = json!({"op":"shape_trial","base_revision":base,"tasks":[first, second]});
    let result = step(&mut s, plan.clone()).unwrap().result;
    let revision = result["candidate_revision"].as_str().unwrap();
    let preview = export(&mut s, revision);
    let points = "/representations/solid/nodes/panel/patches/strip/shape/points";
    let old = before.pointer(points).unwrap();
    let new = preview.pointer(points).unwrap();
    for id in ["rim", "slope"] {
        assert_ne!(old[id]["pos"], new[id]["pos"]);
        assert_eq!(old[id]["material"], new[id]["material"]);
    }
    assert_eq!(old["fixed"], new["fixed"]);
    assert_eq!(export(&mut s, &base), before);
    step(
        &mut s,
        json!({"op":"discard","candidate_revision":revision}),
    )
    .unwrap();
    let mut reversed = plan;
    reversed["tasks"].as_array_mut().unwrap().reverse();
    let replay = step(&mut s, reversed).unwrap().result;
    assert_eq!(replay["candidate_revision"], revision);
}

#[test]
fn source_locks_cover_both_forms() {
    for lock in [Lock::Shape, Lock::Color] {
        let mut doc = source();
        doc.parts.get_mut("panel").unwrap().locked.insert(lock);
        let (mut s, base) = open(&doc);
        for task in [ink(), solid()] {
            let result = step(
                &mut s,
                json!({"op":"shape_trial","base_revision":base,"tasks":[task]}),
            );
            assert!(result.is_err_and(|e| e.contains("locked")));
        }
    }
}

#[test]
fn subpixel_nearest_motion_does_not_create_a_drawing_from_empty_margins() {
    let (mut session, base) = open(&source());
    for delta in [0.1_f64, -0.1, 0.6, -0.6] {
        let mut task = ink();
        task["input"]["stations"] = json!([
            {"id":"a","at":0,"to":delta,"shift":[delta,0]},
            {"id":"b","at":1,"to":1.0+delta,"shift":[delta,0]}
        ]);
        let result = query(&mut session, &base, task);
        let moved = delta.abs() > 0.5;
        assert_eq!(result["changed"], moved, "{delta}: {result}");
        let expected = if moved { [3, 2] } else { [2, 1] };
        assert_eq!(result["source"]["size"], json!(expected));
        let start = if delta < -0.5 { [4, 0] } else { [5, 1] };
        assert_eq!(result["source"]["origin"], json!(start));
    }
}

#[test]
fn surface_sources_keeps_the_revision_and_matches_individual_patch_reads() {
    let mut doc = source();
    doc.representations.remove("ink");
    let mut other = doc.parts["panel"].clone();
    other.parent = Some("panel".into());
    doc.parts.insert("other".into(), other);
    if let voxlet_compiler::entity::Representation::Surface(model) =
        doc.representations.get_mut("solid").unwrap()
    {
        model
            .nodes
            .insert("other".into(), model.nodes["panel"].clone());
    }
    let (mut s, base) = open(&doc);
    let read = |s: &mut Session, revision: &str, parts: Value| {
        step(
            s,
            json!({"op":"query","revision":base,"request":{
                "op":"surface_sources","revision":revision,"rep":"solid","parts":parts
            }}),
        )
    };
    assert!(read(&mut s, "stale", json!(["panel"])).is_err_and(|e| e.contains("stale")));
    for invalid in [json!([]), json!(["panel", "panel"]), json!(["absent"])] {
        assert!(read(&mut s, &base, invalid).is_err());
    }
    let result = read(&mut s, &base, json!(["panel", "other"]))
        .unwrap()
        .result;
    let view = &result["evidence"];
    assert_eq!(view["node_count"], 2);
    assert_eq!(view["action_count"], 1);
    for part in ["panel", "other"] {
        let patch = step(
            &mut s,
            json!({"op":"query","revision":base,
            "request":{"op":"source","rep":"solid","part":part,"patch":"strip"}}),
        )
        .unwrap()
        .result;
        assert_eq!(
            view["nodes"][part]["source"]["patches"]["strip"],
            patch["evidence"]["source"]["data"]
        );
        assert_eq!(view["nodes"][part]["spec"], patch["evidence"]["spec"]);
    }
    let trial = step(
        &mut s,
        json!({"op":"shape_trial","base_revision":base,"tasks":[solid()]}),
    )
    .unwrap()
    .result;
    let draft = trial["candidate_revision"].as_str().unwrap();
    let changed = step(
        &mut s,
        json!({"op":"query","revision":draft,
        "request":{"op":"surface_sources","revision":draft,"rep":"solid","parts":["panel"]}}),
    )
    .unwrap()
    .result;
    assert_ne!(
        changed["evidence"]["nodes"]["panel"],
        view["nodes"]["panel"]
    );
    assert!(changed["evidence"]["nodes"].get("other").is_none());
    assert_eq!(
        read(&mut s, &base, json!(["panel", "other"]))
            .unwrap()
            .result,
        result
    );
}

#[path = "shape_form/checkpoint.rs"]
mod checkpoint;
#[path = "shape_form/coverage.rs"]
mod coverage;
#[path = "shape_form/lineage.rs"]
mod lineage;
#[cfg(not(target_arch = "wasm32"))]
#[path = "shape_form/persistence.rs"]
mod persistence;
