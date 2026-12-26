use serde_json::{json, Value};
use voxlet_authoring::scene::{Cast, Scene};
use voxlet_compiler::entity::Document;

fn assemble(doc: Document, rep: &str, actors: Value) -> Scene {
    let cast:Cast=serde_json::from_value(json!({"id":"bench","actors":actors,
        "assets":{"item":{"directory":"fixture","rep":rep}},
        "cameras":[{"id":"front","name":"South","target":[0,0,4],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":50},
                   {"id":"back","name":"North","target":[0,0,4],"yaw_rad":std::f32::consts::PI,"pitch_rad":0,"ortho_height_voxels":50}]
    })).unwrap();
    cast.compile_sources(&[("fixture".into(), doc)].into())
        .unwrap()
}

#[test]
fn same_color_cards_have_separate_ownership_and_occlusion_reverses_with_view() {
    let doc=serde_json::from_value(json!({
        "schema_version":2,"entity_id":"plate","parts":{"signal":{"role":"lamp"}},
        "representations":{"pixel":{"kind":"pixels","canvas":[8,8],"palette":{"x":"#00ffaa"},"layers":[
            {"part":"signal","offset":[2,2],"anchors":{"foot":[2,6]},"frames":[["xxxx","xxxx","xxxx","xxxx"]]}
        ]}}
    })).unwrap();
    let scene = assemble(
        doc,
        "pixel",
        json!({"a":{"asset":"item","position":[0,-4,0]},"b":{"asset":"item","position":[0,4,0]}}),
    );
    let result=scene.inspect(&serde_json::from_value(json!({"probes":{
        "lamp":{"kind":"visibility","actor":"b","part":"signal"},
        "foot":{"kind":"support","actor":"b","feet":[{"part":"signal","anchor":"foot"}],"floor_z":0,"tolerance":0.01},
        "unknown":{"kind":"span","subject":{"actor":"a"},"axis":[1,0,0]}
    }})).unwrap()).unwrap();
    let a = &result["samples"][0]["probes"];
    let b = &result["samples"][1]["probes"];
    for sample in result["samples"].as_array().unwrap() {
        // The two actors share one decoded drawing even when their visible order reverses.
        assert_eq!(sample["work"]["drawings_decoded"], 1);
    }
    assert_eq!(a["lamp"]["visible_in_frame"], 16);
    assert_eq!(a["lamp"]["visible_in_scene"], 0);
    assert_eq!(a["lamp"]["blocked_by_actor"]["a"], 16);
    assert_eq!(b["lamp"]["visible_in_scene"], 16);
    assert_eq!(b["foot"]["supported"], true);
    assert_eq!(b["unknown"]["status"], "unknown");
}

fn gate(offset: f32) -> Scene {
    let patch = |size: [f32; 3], center: [f32; 3]| json!({"center":center,"material":{"rgb":[128,155,224]},"shape":{"kind":"box","size":size}});
    let doc=serde_json::from_value(json!({
        "schema_version":2,"entity_id":"gauge",
        "parts":{"frame":{"role":"fixture"},"arm":{"role":"turning","parent":"frame","limits_deg":[0,90]}},
        "actions":{"turn":{"beats_ms":[0,500,1000],"angles_deg":{"arm":[0,90,0]}}},
        "representations":{"s":{"kind":"surface","spacing":0.16,"nodes":{
            "frame":{"patches":{
                "first":patch([2.,8.,10.],[-10.,0.,5.]),"second":patch([2.,8.,10.],[10.,0.,5.]),
                "base":patch([26.,10.,1.],[0.,0.,-0.5]),"crossbar":patch([26.,10.,2.],[0.,0.,10.])
            }},
            "arm":{"axis":[0,0,1],"offset":[offset,0,2],"anchors":{"foot":[0,0,-2],"beyond":[0,6,-2]},
                "patches":{"bar":patch([16.,8.,4.],[0.;3])}}
        }}}
    })).unwrap();
    assemble(doc, "s", json!({"meter":{"asset":"item","action":"turn"}}))
}

fn evaluate(scene: &Scene) -> Value {
    let platform = json!({"actor":"meter","part":"frame","patch":"base"});
    scene.inspect(&serde_json::from_value(json!({"times_ms":[0,150,500,1000],"probes":{
        "distance":{"kind":"separation","first":{"actor":"meter","part":"arm"},"second":{"actor":"meter","part":"frame","patch":"crossbar"},"margin":0.5},
        "unclear":{"kind":"separation","first":{"actor":"meter","part":"arm"},"second":{"actor":"meter","part":"frame"},"margin":0.5},
        "passage":{"kind":"passage","axis":[1,0,0],"margin":0.6,"body":{"actor":"meter","part":"arm"},
            "first":{"actor":"meter","part":"frame","patch":"first"},"second":{"actor":"meter","part":"frame","patch":"second"}},
        "support":{"kind":"support","actor":"meter","feet":[{"part":"arm","anchor":"foot"}],"platform":platform,"tolerance":0.02},
        "edge":{"kind":"support","actor":"meter","feet":[{"part":"arm","anchor":"beyond"}],"platform":platform,"tolerance":0.02},
        "pick":{"kind":"ray","origin":[7,-20,2],"direction":[0,1,0],"subject":{"actor":"meter","part":"arm"}}
    }})).unwrap()).unwrap()
}

#[test]
fn intermediate_swing_blocks_the_opening_and_an_off_center_fit_can_be_repaired() {
    let result = evaluate(&gate(0.));
    let at = |i: usize| &result["samples"][i]["probes"];
    for t in [0, 2, 3] {
        assert_eq!(at(t)["passage"]["fits_here"], true, "{}", at(t));
    }
    assert_eq!(at(1)["passage"]["feasible"], false);
    assert!(at(1)["passage"]["shortfall"].as_f64().unwrap() > 0.8);
    assert!(at(1)["passage"]["suggested_shift"].is_null());
    assert_eq!(at(0)["distance"]["status"], "pass");
    assert!(at(0)["distance"]["axis_gaps"][2].as_f64().unwrap() > 4.5);
    assert_eq!(at(0)["unclear"]["status"], "unknown");
    assert_eq!(at(0)["support"]["supported"], true);
    assert_eq!(at(0)["edge"]["supported"], false);
    assert_eq!(at(0)["pick"]["hit"]["patch"], "bar");
    assert_eq!(
        at(0)["pick"]["marker"]["particle"]["uv"],
        at(0)["pick"]["hit"]["uv"]
    );
    assert_eq!(at(0)["pick"]["marker"]["part"], "arm");
    assert!(at(2)["pick"]["marker"].is_null());
    assert!(at(2)["pick"]["hit"].is_null());
    for i in 0..4 {
        assert_eq!(at(i), at(i + 4));
    }
    let shifted = evaluate(&gate(0.75));
    let passage = &shifted["samples"][0]["probes"]["passage"];
    assert_eq!(passage["fits_here"], false);
    assert_eq!(passage["feasible"], true);
    assert!(passage["suggested_shift"][0].as_f64().unwrap() < -0.3);
}

#[test]
fn visibility_uses_composited_alpha_but_keeps_source_contributors() {
    use voxlet_authoring::guard::Policy;
    let doc: Document=serde_json::from_value(json!({
        "schema_version":2,"entity_id":"swatches","parts":{"inks":{"role":"ink"},"wash":{"role":"overlay"}},
        "representations":{"front":{"kind":"pixels","canvas":[8,8],
        "palette":{"a":"#ffffff01","b":"#ffffff7f","c":"#ffffff80","d":"#ffffffff","e":"#ffffff60"},
        "layers":[{"part":"inks","offset":[1,2],"frames":[[".abcde"]]},
                  {"part":"wash","offset":[1,2],"frames":[[".....e"]]}]}}
    })).unwrap();
    let policy: Policy = serde_json::from_value(json!({"rules":{
        "ink":{"rep":"front","kind":"visible","action":"__rest","part":"inks","min_pixels":4},
        "overlay":{"rep":"front","kind":"visible","action":"__rest","part":"wash","min_pixels":1}
    }}))
    .unwrap();
    let report = policy.inspect(&doc).unwrap();
    assert_eq!(report.checks["ink"].evidence["visible"], 3);
    assert_eq!(report.checks["overlay"].evidence["visible"], 1);
    assert!(!report.passed());
    let scene = assemble(doc, "front", json!({"card":{"asset":"item"}}));
    let result = scene
        .inspect(
            &serde_json::from_value(json!({"probes":{
                "ink":{"kind":"visibility","actor":"card","part":"inks"}
            }}))
            .unwrap(),
        )
        .unwrap();
    let ink = &result["samples"][0]["probes"]["ink"];
    assert_eq!(ink["visible_in_frame"], 3);
    assert_eq!(ink["visible_in_scene"], 3);
    assert_eq!(ink["below_alpha_cutoff"], 2);
}

#[test]
fn world_rays_include_off_camera_actors() {
    let doc = serde_json::from_value(json!({
        "schema_version":2,"entity_id":"stage","parts":{"board":{"role":"plate"}},
        "representations":{"solid":{"kind":"surface","spacing":1,"nodes":{
            "board":{"patches":{"surface":{"material":{"rgb":[1,2,3]},"shape":{"kind":"plane","size":[5,5]}}}}
        }}}
    })).unwrap();
    let scene = assemble(
        doc,
        "solid",
        json!({"left":{"asset":"item"},"other":{"asset":"item","position":[20,0,0]},"far":{"asset":"item","position":[1000,0,0]}}),
    );
    let result = scene
        .inspect(
            &serde_json::from_value(json!({"probes":{
                "wall":{"kind":"ray","origin":[1000,0,10],"direction":[0,0,-1]},
                "near":{"kind":"ray","origin":[0,0,10],"direction":[0,0,-1]},
                "miss":{"kind":"ray","origin":[-20,0,10],"direction":[0,0,-1]},
                "edge":{"kind":"span","axis":[1,0,0],"subject":{"actor":"far"}},
                "gap":{"kind":"separation","first":{"actor":"left"},"second":{"actor":"other"},"margin":1},
                "missing":{"kind":"ray","subject":{"actor":"left","part":"board","patch":"missing"},"origin":[-20,0,10],"direction":[0,0,-1]}
            }}))
            .unwrap(),
        )
        .unwrap();
    for frame in result["samples"].as_array().unwrap() {
        assert_eq!(frame["probes"]["wall"]["hit"]["actor"], "far");
        assert_eq!(frame["probes"]["near"]["hit"]["actor"], "left");
        assert_eq!(frame["probes"]["miss"]["hit"], Value::Null);
        assert_eq!(frame["probes"]["missing"]["status"], "unknown");
        assert_eq!(frame["probes"]["gap"]["status"], "pass");
        let work = &frame["work"];
        assert_eq!(work["draws_posed"], 3);
        assert_eq!(work["bounds_rejections"], 7);
        assert!(
            work["ray_disc_tests"].as_u64().unwrap() < work["particles_posed"].as_u64().unwrap()
        );
    }
}
