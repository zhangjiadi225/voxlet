use serde_json::{json, Value};
use voxlet_authoring::{
    guard::Policy,
    portable::{Request, Session},
    query::Query,
};
use voxlet_compiler::{
    entity::{Document, SourceMap, REST},
    pipelines::sprite::parts::PngTile,
};

fn fixture() -> Value {
    json!({
        "schema_version":5,"entity_id":"tile","parts":{"face":{"role":"panel","locked":["shape"]}},
        "actions":{"pulse":{"beats_ms":[0,100,200],"looped":true}},
        "representations":{
            "front":{"kind":"pixels","canvas":[8,8],"palette":{"aa":"#102030","bb":"#10203080"},
                "layers":[{"part":"face","offset":[3,2],"frames":[["aaaa","bb.."]]}]},
            "solid":{"kind":"surface","spacing":1,"nodes":{"face":{"patches":{
                "ink":{"material":{"rgb":[16,32,48],"roughness":0.75},
                    "shape":{"kind":"points","points":{
                        "p0_0":{"pos":[0,0,0],"normal":[0,-1,0],"radius":0.5},
                        "p1_0":{"pos":[1,0,0],"normal":[0,-1,0],"radius":0.5},
                        "p0_1":{"pos":[0,0,-1],"normal":[0,-1,0],"radius":0.25}
                    }},
                    "strokes":[{"id":"prior","region":{"kind":"point","id":"p0_1"},
                        "effect":{"kind":"paint","material":{"rgb":[7,8,9],"metallic":0.5,"emissive":0.25}}}]},
                "back":{"center":[0,1,0],"material":{"rgb":[20,30,40]},"shape":{"kind":"plane","size":[2,2]}}
            }}}}
        }
    })
}

fn table(doc: &Document) -> Value {
    json!({"entity_id":doc.entity_id,"revision":doc.revision().unwrap(),
        "part":"face","pixels":"front","surface":"solid","action":REST,"beat":0,
        "links":{"kind":"grid","patch":"ink"}})
}

fn point(id: &str) -> Value {
    json!({"kind":"point","patch":"ink","point_id":id})
}

fn pixel() -> Value {
    json!({"kind":"pixel","cell":[0,0]})
}

fn lookup(
    doc: &Document,
    table: &Value,
    from: Value,
    rgb: Option<[u8; 3]>,
) -> Result<Value, String> {
    let query: Query =
        serde_json::from_value(json!({"op":"identity","table":table,"from":from,"rgb":rgb}))
            .unwrap();
    Ok(query.run(doc, &Policy::default())?["evidence"]["identity"].take())
}

fn apply(doc: &Document, proposal: &Value) -> Document {
    let request: Request = serde_json::from_value(json!({
        "op":"trial","source":doc,"policy":{},"changes":proposal["changes"]
    }))
    .unwrap();
    let result = request.run().unwrap().result;
    let candidate: Document = serde_json::from_value(result["candidate"].clone()).unwrap();
    assert_eq!(result["trial"]["eligible"], true);
    assert_eq!(proposal["base_revision"], doc.revision().unwrap());
    assert_eq!(
        proposal["candidate_revision"],
        candidate.revision().unwrap()
    );
    assert_eq!(
        proposal["next_table"]["revision"],
        proposal["candidate_revision"]
    );
    candidate
}

#[test]
fn both_directions_share_one_source_and_rest_edits_preserve_existing_actions() {
    let doc: Document = serde_json::from_value(fixture()).unwrap();
    let binding = table(&doc);
    let other = json!({"kind":"surface","particle":point("p0_0")});
    let before = lookup(&doc, &binding, pixel(), None).unwrap();
    assert_eq!(before, lookup(&doc, &binding, other.clone(), None).unwrap());
    assert!(before.get("proposal").is_none());
    assert_eq!(before["group"]["id"], "p0_0");
    let paint = Some([30, 60, 90]);
    let proposal = &lookup(&doc, &binding, other, paint).unwrap()["proposal"];
    assert_eq!(
        proposal,
        &lookup(&doc, &binding, pixel(), paint).unwrap()["proposal"]
    );
    let next = apply(&doc, proposal);
    assert!(lookup(&next, &binding, pixel(), None).is_err());
    let carry = &proposal["next_table"];
    let after = lookup(&next, carry, pixel(), None).unwrap();
    assert_eq!(after["group"], before["group"]);
    assert_eq!(after["rgba"], json!([[30, 60, 90, 255]]));
    assert_eq!(after["materials"][0]["rgb"], json!([30, 60, 90]));
    assert_eq!(after["materials"][0]["roughness"], 0.75);
    assert!(lookup(&next, carry, pixel(), paint).is_err());
    let adjacent = lookup(&next, carry, json!({"kind":"pixel","cell":[1,0]}), None).unwrap();
    assert_eq!(adjacent["rgba"], before["rgba"]);
    assert_eq!(adjacent["materials"], before["materials"]);
    assert_eq!(
        next.source_cells("front", "face", "pulse", 1, &[[0, 0]])
            .unwrap()
            .1,
        [[16, 32, 48, 255]]
    );
    assert_eq!(lookup(&doc, &binding, pixel(), None).unwrap(), before);
}

#[test]
fn groups_preserve_alpha_prior_strokes_and_distinct_material_channels() {
    let doc: Document = serde_json::from_value(fixture()).unwrap();
    let mut t = table(&doc);
    t["action"] = json!("pulse");
    t["links"] = json!({"kind":"groups","groups":[
        {"id":"edge","cells":[[0,0],[0,1]],"particles":[point("p0_0"),point("p0_1"),point("p1_0")]}
    ]});
    let from = json!({"kind":"group","id":"edge"});
    let request = lookup(&doc, &t, from.clone(), Some([1, 2, 3])).unwrap();
    let proposal = &request["proposal"];
    assert_eq!(proposal["changes"][0]["ops"].as_array().unwrap().len(), 1);
    assert_eq!(proposal["changes"][1]["ops"].as_array().unwrap().len(), 2);
    let next = apply(&doc, proposal);
    let after = lookup(&next, &proposal["next_table"], from, None).unwrap();
    assert_eq!(after["rgba"], json!([[1, 2, 3, 255], [1, 2, 3, 128]]));
    assert_eq!(after["materials"][1]["metallic"], 0.5);
    assert_eq!(after["materials"][1]["emissive"], 0.25);
    assert!(after["materials"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["rgb"] == json!([1, 2, 3])));
    for (beat, expected) in [
        (0, [1, 2, 3, 128]),
        (1, [16, 32, 48, 128]),
        (2, [1, 2, 3, 128]),
    ] {
        assert_eq!(
            next.source_cells("front", "face", "pulse", beat, &[[0, 1]])
                .unwrap()
                .1,
            [expected]
        );
    }
    assert_eq!(
        next.source_cells("front", "face", REST, 0, &[[0, 1]])
            .unwrap()
            .1,
        [[16, 32, 48, 128]]
    );
}

#[test]
fn procedural_samples_use_the_exact_current_address_and_only_that_address() {
    let doc: Document = serde_json::from_value(fixture()).unwrap();
    let SourceMap::Surface { parts } = doc.compile("solid").unwrap().locations else {
        panic!()
    };
    let map = &parts["face"];
    let samples: Vec<_> = map
        .points
        .iter()
        .filter(|a| map.patches[a.patch as usize] == "back")
        .map(|a| json!({"kind":"sample","patch":"back","section":a.section,"uv":a.uv}))
        .collect();
    let mut t = table(&doc);
    t["links"] = json!({"kind":"groups","groups":[
        {"id":"a","cells":[[0,0]],"particles":[samples[0]]},
        {"id":"b","cells":[[1,0]],"particles":[samples[1]]}
    ]});
    let from = json!({"kind":"surface","particle":samples[0]});
    let request = lookup(&doc, &t, from.clone(), Some([80, 90, 100])).unwrap();
    let next = apply(&doc, &request["proposal"]);
    let pinned = &request["proposal"]["next_table"];
    assert_eq!(
        lookup(&next, pinned, from, None).unwrap()["materials"][0]["rgb"],
        json!([80, 90, 100])
    );
    assert_eq!(
        lookup(&next, pinned, json!({"kind":"group","id":"b"}), None).unwrap()["materials"][0]
            ["rgb"],
        json!([20, 30, 40])
    );
    t["links"]["groups"][0]["particles"][0]["uv"] = json!([0.0, 0.0]);
    assert!(lookup(&doc, &t, pixel(), None).is_err());
}

#[test]
fn invalid_bindings_and_locks_never_produce_partial_edits() {
    let mut raw = fixture();
    let doc: Document = serde_json::from_value(raw.clone()).unwrap();
    let mut t = table(&doc);
    for selector in [
        json!({"kind":"surface","particle":point("p00_0")}),
        json!({"kind":"pixel","cell":[1,1]}),
        json!({"kind":"pixel","cell":[8,0]}),
        json!({"kind":"surface","particle":{"kind":"point","patch":"other","point_id":"p0_0"}}),
    ] {
        assert!(lookup(&doc, &t, selector, Some([1, 2, 3])).is_err());
    }
    for duplicate in [
        json!({"id":"a","cells":[[1,0]],"particles":[point("p1_0")]}),
        json!({"id":"b","cells":[[0,0]],"particles":[point("p1_0")]}),
        json!({"id":"b","cells":[[1,0]],"particles":[point("p0_0")]}),
    ] {
        t["links"] = json!({"kind":"groups","groups":[{"id":"a","cells":[[0,0]],"particles":[point("p0_0")]},duplicate]});
        assert!(lookup(&doc, &t, pixel(), None).is_err());
    }
    t = table(&doc);
    t["entity_id"] = json!("other");
    assert!(lookup(&doc, &t, pixel(), None).is_err());
    raw["parts"]["face"]["locked"] = json!(["color"]);
    let locked: Document = serde_json::from_value(raw.clone()).unwrap();
    assert!(lookup(&locked, &table(&locked), pixel(), None).is_ok());
    assert!(lookup(&locked, &table(&locked), pixel(), Some([1, 2, 3]))
        .unwrap_err()
        .contains("locked"));
    raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["strokes"] = json!([
        {"id":"gone","region":{"kind":"point","id":"p0_0"},"effect":{"kind":"erase"}}
    ]);
    let erased: Document = serde_json::from_value(raw).unwrap();
    assert!(lookup(&erased, &table(&erased), pixel(), None)
        .unwrap_err()
        .contains("erased"));
}

#[test]
fn one_sided_repairs_skip_the_matching_source_and_reject_reused_point_names() {
    let mut raw = fixture();
    let doc: Document = serde_json::from_value(raw.clone()).unwrap();
    let t = table(&doc);
    // This point has a previous paint stroke, while its cell still has palette color.
    let select = json!({"kind":"surface","particle":point("p0_1")});
    for (rgb, rep) in [([7, 8, 9], "front"), ([16, 32, 48], "solid")] {
        let request = lookup(&doc, &t, select.clone(), Some(rgb)).unwrap();
        let proposal = &request["proposal"];
        assert_eq!(proposal["changes"].as_array().unwrap().len(), 1);
        assert_eq!(proposal["changes"][0]["rep"], rep);
        let next = apply(&doc, proposal);
        let after = lookup(&next, &proposal["next_table"], select.clone(), None).unwrap();
        assert_eq!(after["rgba"][0], json!([rgb[0], rgb[1], rgb[2], 128]));
        assert_eq!(after["materials"][0]["rgb"], json!(rgb));
    }
    raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]["p0_1"]
        ["pos"] = json!([2, 0, -1]);
    let rebuilt: Document = serde_json::from_value(raw).unwrap();
    assert!(lookup(&rebuilt, &t, select, Some([1, 2, 3]))
        .unwrap_err()
        .contains("revision"));
}

fn live_doc() -> Document {
    let mut raw = fixture();
    let tile = PngTile::from_rgba(2, 1, &[1, 2, 3, 128, 1, 2, 3, 255], [3, 2]).unwrap();
    raw["representations"]["front"] = json!({"kind":"pixels","canvas":[8,8],"live":{
        "tiles":{"start":tile},"layers":[{"part":"face","pivot":[3,2],"frames":["start"]}]
    }});
    serde_json::from_value(raw).unwrap()
}

#[test]
fn live_rest_paint_follows_the_new_frame_and_preserves_held_actions() {
    let doc = live_doc();
    let t = table(&doc);
    let before = lookup(&doc, &t, pixel(), Some([9, 8, 7])).unwrap();
    assert_eq!(before["source_frame"], 0);
    let proposal = &before["proposal"];
    let next = apply(&doc, proposal);
    let after = lookup(&next, &proposal["next_table"], pixel(), None).unwrap();
    assert_eq!(after["source_frame"], 1);
    assert_eq!(after["rgba"], json!([[9, 8, 7, 128]]));
    assert_eq!(
        next.source_cells("front", "face", "pulse", 1, &[[0, 0]])
            .unwrap()
            .1,
        [[1, 2, 3, 128]]
    );
    assert!(next
        .source_cells("front", "face", REST, 1, &[[0, 0]])
        .is_err());
}

#[test]
fn live_named_drawing_preserves_origin_and_sibling_beats() {
    let doc = live_doc();
    let mut t = table(&doc);
    t["action"] = json!("pulse");
    t["beat"] = json!(1);
    let request = lookup(&doc, &t, pixel(), Some([9, 8, 7])).unwrap();
    let next = apply(&doc, &request["proposal"]);
    let cells = [[0, 0], [1, 0]];
    assert_eq!(
        next.source_cells("front", "face", "pulse", 1, &cells)
            .unwrap()
            .1,
        [[9, 8, 7, 128], [1, 2, 3, 255]]
    );
    assert_eq!(
        next.source_cells("front", "face", "pulse", 0, &cells)
            .unwrap()
            .1,
        [[1, 2, 3, 128], [1, 2, 3, 255]]
    );
    let source = json!(next);
    let live = &source["representations"]["front"]["live"];
    assert!(live["tiles"]
        .as_object()
        .unwrap()
        .values()
        .all(|tile| tile["origin"] == json!([3, 2])));
}

#[test]
fn session_proposal_does_not_stage_and_only_exact_accept_advances_the_binding() {
    let doc: Document = serde_json::from_value(fixture()).unwrap();
    let t = table(&doc);
    let base = &t["revision"];
    let mut session = Session::default();
    let mut send = |input: Value| {
        session
            .execute(serde_json::from_value(input).unwrap())
            .map(|out| out.result)
    };
    send(json!({"op":"append","sequence":0,"text":fixture().to_string()})).unwrap();
    send(json!({"op":"open","revision":base})).unwrap();
    let query = json!({"op":"query","revision":base,"request":{"op":"identity","table":t,"from":pixel(),"rgb":[6,7,8]}});
    let proposal = &send(query.clone()).unwrap()["evidence"]["identity"]["proposal"];
    let trial = json!({"op":"trial","base_revision":base,"changes":proposal["changes"]});
    let candidate = &proposal["candidate_revision"];
    assert_eq!(
        send(trial.clone()).unwrap()["candidate_revision"],
        *candidate
    );
    send(json!({"op":"discard","candidate_revision":candidate})).unwrap();
    assert_eq!(
        send(query.clone()).unwrap()["evidence"]["identity"]["proposal"],
        *proposal
    );
    send(trial.clone()).unwrap();
    send(json!({"op":"accept","base_revision":base,"candidate_revision":candidate})).unwrap();
    assert!(send(trial).is_err());
    assert!(send(query).is_err());
    let read = send(json!({"op":"query","revision":candidate,"request":{"op":"identity","table":proposal["next_table"],"from":pixel()}})).unwrap();
    assert_eq!(
        read["evidence"]["identity"]["rgba"],
        json!([[6, 7, 8, 255]])
    );
}

#[path = "identity/migration.rs"]
mod migration;

#[path = "identity/named.rs"]
mod named;

#[cfg(not(target_arch = "wasm32"))]
#[path = "identity/integrity.rs"]
mod integrity;

#[path = "identity/deform_guards.rs"]
mod deform_guards;

#[path = "identity/flow.rs"]
mod flow;

#[path = "identity/flow_surface.rs"]
mod flow_surface;

#[path = "identity/flow_guards.rs"]
mod flow_guards;

#[cfg(not(target_arch = "wasm32"))]
#[path = "identity/flow_history.rs"]
mod flow_history;

#[path = "identity/adapt/mod.rs"]
mod adapt;

#[path = "identity/relay.rs"]
mod relay;

#[path = "identity/action_match.rs"]
mod action_match;

#[path = "identity/action_guards.rs"]
mod action_guards;

#[path = "identity/action_live.rs"]
mod action_live;

#[path = "identity/real_actions.rs"]
mod real_actions;

#[path = "identity/action_draft.rs"]
mod action_draft;
