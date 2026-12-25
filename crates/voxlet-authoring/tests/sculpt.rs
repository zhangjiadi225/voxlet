use serde_json::{json, Value};
use voxlet_authoring::{query::Query, scene::Cast};
use voxlet_compiler::entity::{Document, Lock, Representation};

fn sample(x: f32, y: f32, z: f32, facing: i32) -> Value {
    json!({"pos":[x,y,z],"normal":[0,0,facing],"radius":0.62})
}

fn sheet() -> Document {
    let mut points = serde_json::Map::new();
    for x in -2..=2 {
        for y in -2..=2 {
            points.insert(format!("p{x}_{y}"), sample(x as f32, y as f32, 0., 1));
            points.insert(
                format!("back{x}_{y}"),
                sample(x as f32, y as f32, -0.08, -1),
            );
        }
    }
    points.insert(
        "corner".into(),
        json!({"pos":[0.3,0,0],"normal":[1,0,0],"radius":0.6}),
    );
    points.insert("island".into(), sample(3.6, 0., 0., 1));
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"sheet","parts":{"panel":{"role":"panel"}},
        "representations":{
            "paper":{"kind":"pixels","canvas":[8,8],"palette":{"x":"#123456"},"layers":[
                {"part":"panel","offset":[1,2],"frames":[[".xx","xxx"],["x..",".xx"]]}]},
            "space":{"kind":"surface","spacing":0.5,"nodes":{"panel":{"offset":[0,0,1],"patches":{
                "sheet":{"center":[0,0,2],"material":{"rgb":[100,110,120]},"shape":{"kind":"points","points":points}}
            }}}}
        }
    })).unwrap()
}

fn change(doc: &Document, op: Value) -> Result<Document, String> {
    doc.edited("space", &[serde_json::from_value(op).unwrap()])
}

fn sculpt(tool: Value) -> Value {
    json!({"op":"sculpt","part":"panel","patch":"sheet","seed":"p0_0","radius":2.8,"tool":tool})
}

fn query(doc: &Document, q: Value) -> Value {
    let q: Query = serde_json::from_value(q).unwrap();
    q.run(doc, &Default::default()).unwrap()["evidence"].take()
}

fn point(doc: &Document, id: &str) -> Value {
    query(
        doc,
        json!({"op":"source","rep":"space","part":"panel","patch":"sheet","point_id":id}),
    )["source"]["data"]
        .take()
}

#[test]
fn point_address_survives_insert_erase_compile_and_instancing() {
    let doc = sheet();
    let pick = json!({"op":"pick","rep":"space","origin":[0,0,6],"direction":[0,0,-1]});
    let hit = query(&doc, pick.clone());
    assert_eq!(hit["hit"]["point_id"], "p0_0");
    let op = json!({"op":"add_point","part":"panel","patch":"sheet","point_id":"a","point":sample(12.,0.,0.,1)});
    let doc = change(&doc, op.clone()).unwrap();
    assert!(change(&doc, op).unwrap_err().contains("already exists"));
    let doc = change(
        &doc,
        json!({"op":"draw","part":"panel","patch":"sheet",
        "stroke":{"id":"hide","region":{"kind":"point","id":"a"},"effect":{"kind":"erase"}}}),
    )
    .unwrap();
    assert_eq!(point(&doc, "a")["visible"], false);
    let now = query(&doc, pick);
    assert_ne!(now["hit"]["section"], hit["hit"]["section"]);
    assert_eq!(now["hit"]["point_id"], "p0_0");
    let cast: Cast = serde_json::from_value(
        json!({"id":"placed","actors":{"one":{"asset":"sheet","position":[7,0,0]}},
        "assets":{"sheet":{"directory":"src","rep":"space"}}}),
    )
    .unwrap();
    let scene = cast.compile_sources(&[("src".into(), doc)].into()).unwrap();
    let result = scene
        .inspect(
            &serde_json::from_value(json!({"probes":{
                "probe":{"kind":"ray","origin":[7,0,6],"direction":[0,0,-1]}
            }}))
            .unwrap(),
        )
        .unwrap();
    let hit = &result["samples"][0]["probes"]["probe"]["hit"];
    assert_eq!(hit["point_id"], "p0_0");
    assert_eq!(hit["actor"], "one");
}

#[test]
fn brush_reaches_only_connected_points_and_records_paint_on_their_source_ids() {
    let doc = sheet();
    let selection = query(
        &doc,
        json!({"op":"neighborhood","rep":"space","target":{"part":"panel","patch":"sheet"},"seed":"p0_0","radius":5}),
    );
    let ids: Vec<_> = selection["points"].as_object().unwrap().keys().collect();
    assert_eq!(ids.len(), 25);
    assert!(ids.iter().all(|id| id.starts_with('p')));
    assert_eq!(selection["points"]["p2_2"]["distance"], 4.);
    let paint = json!({"op":"draw","part":"panel","patch":"sheet",
        "stroke":{"id":"ink","region":{"kind":"points","ids":ids},"effect":{"kind":"paint","material":{"rgb":[10,20,30]}}}});
    let painted = change(&doc, paint).unwrap();
    let pulled = change(&painted, sculpt(json!({"kind":"pull","distance":0.19}))).unwrap();
    assert_eq!(
        point(&pulled, "p1_1")["material"]["rgb"],
        json!([10, 20, 30])
    );
    for id in ["back0_0", "corner", "island", "back2_1"] {
        assert_eq!(point(&doc, id), point(&pulled, id));
    }
    let pos = |d: &Document, id: &str, k: usize| point(d, id)["point"]["pos"][k].as_f64().unwrap();
    assert!(pos(&pulled, "p0_0", 2) > 0.18);
    assert!(pos(&pulled, "p0_0", 2) > pos(&pulled, "p1_0", 2));
    assert!(
        point(&pulled, "p1_0")["point"]["normal"][0]
            .as_f64()
            .unwrap()
            > 0.02
    );
    let smoother = change(&pulled, sculpt(json!({"kind":"smooth","strength":0.75}))).unwrap();
    assert!(pos(&smoother, "p0_0", 2) < pos(&pulled, "p0_0", 2));
    let moved = change(&doc, sculpt(json!({"kind":"slide","delta":[0.1,0.,-8.]}))).unwrap();
    assert!(pos(&moved, "p0_0", 0) > 0.09);
    assert_eq!(pos(&moved, "p0_0", 2), 0.);
    let layer = query(
        &smoother,
        json!({"op":"source","rep":"paper","part":"panel","frame":1}),
    );
    assert_eq!(layer["source"]["frames"], json!([["x..", ".xx"]]));
    assert_eq!(layer["source"]["palette"]["x"], "#123456");
}

#[test]
fn refinement_respects_holes_locks_and_unavailable_coverage() {
    let mut doc = sheet();
    let mut op = sculpt(json!({"kind":"refine","spacing":0.7,"prefix":"fine"}));
    doc.parts
        .get_mut("panel")
        .unwrap()
        .locked
        .insert(Lock::Shape);
    assert!(change(&doc, op.clone()).unwrap_err().contains("locked"));
    doc.parts.get_mut("panel").unwrap().locked.clear();
    let doc=change(&doc,json!({"op":"draw","part":"panel","patch":"sheet",
        "stroke":{"id":"cut","region":{"kind":"points","ids":["p0_0","p0_1","p0_2","p0_-1","p0_-2"]},"effect":{"kind":"erase"}}})).unwrap();
    assert!(change(&doc, op.clone()).unwrap_err().contains("erased"));
    op["seed"] = json!("p1_0");
    let refined = change(&doc, op).unwrap();
    let Representation::Surface(model) = &refined.representations["space"] else {
        panic!()
    };
    let patch = &model.nodes["panel"].patches["sheet"];
    let voxlet_compiler::pipelines::surface::Shape::Points { points } = &patch.shape else {
        panic!()
    };
    assert!(points.contains_key("fine.0"));
    for (_, p) in points.iter().filter(|(id, _)| id.starts_with("fine.")) {
        assert!(p.pos[0] >= 1.);
        assert_eq!(p.pos[2], 0.);
    }
    let probe = json!({"op":"coverage","rep":"space","target":{"part":"panel","patch":"sheet"}});
    let e = serde_json::from_value::<Query>(probe)
        .unwrap()
        .run(&refined, &Default::default())
        .unwrap_err();
    assert!(e.contains("independent reference"));
    assert!(change(
        &doc,
        json!({"op":"resample","part":"panel","patch":"sheet","spacing":0.1})
    )
    .is_err());
}

#[test]
fn adverse_ray_evidence_blocks_a_trial_without_changing_the_live_source() {
    use voxlet_authoring::guard::{Policy, Status};
    let doc = sheet();
    let policy:Policy=serde_json::from_value(json!({"rules":{
        "clear":{"rep":"space","kind":"ray","origin":[0,4,5],"direction":[0,0,-1],"expect":{"kind":"clear"}},
        "color":{"rep":"space","kind":"ray","origin":[0,0,5],"direction":[0,0,-1],
            "expect":{"kind":"hit","target":{"part":"panel","patch":"sheet"},"point_id":"p0_0","rgb":[100,110,120]}}
    }})).unwrap();
    let changes = serde_json::from_value(json!({"rep":"space","ops":[
        {"op":"add_point","part":"panel","patch":"sheet","point_id":"obstruction","point":sample(0.,4.,0.,1)},
        {"op":"draw","part":"panel","patch":"sheet","stroke":{"id":"dye","region":{"kind":"point","id":"p0_0"},
            "effect":{"kind":"paint","material":{"rgb":[0,160,255]}}}}
    ]})).unwrap();
    let trial = policy.trial(&doc, &[changes]).unwrap();
    assert!(trial.before.passed());
    assert!(!trial.eligible);
    assert_eq!(trial.after.checks["clear"].status, Status::Fail);
    assert_eq!(trial.after.checks["color"].status, Status::Fail);
    assert_eq!(
        trial.after.checks["clear"].evidence["hit"]["point_id"],
        "obstruction"
    );
    assert_eq!(
        trial.after.checks["color"].evidence["hit"]["rgb"],
        json!([0, 160, 255])
    );
    assert_eq!(doc.revision().unwrap(), trial.before.revision);
}
