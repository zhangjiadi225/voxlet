use super::assembly;
use crate::{guard::Policy, query::Query};
use serde_json::{json, Value};
use voxlet_compiler::entity::{Action, DirectionVariantMap};

fn request() -> Value {
    let view = |name: &str, yaw: i32| {
        json!({
            "rep":"solid","action":"cycle",
            "camera":{"target":[0,0,0],"yaw_deg":yaw,"pitch_deg":0,"ortho_height":32,"size":[64,64]},
            "markers":{(name):{"part":"arm","anchor":"end"}}
        })
    };
    json!({"op":"shape_math","task":{"kind":"coordination","input":{
        "times_ms":[0,100,200,400,500],
        "axes":[{"name":"amount","start":1,"range":[0,1]}],
        "signals":{
            "forward":{"pose":"front","clock":"progress"},
            "reverse_view":{"pose":"back","clock":"progress"},
            "hold":{"pose":"once","clock":"progress"}
        },
        "channels":[
            {"name":"turn","terms":[
                {"factors":["forward","amount"],"gain":0.5},
                {"factors":["reverse_view","amount"],"gain":0.5}
            ],"curve":[[0,0],[1,1]],"interpolation":"smootherstep"},
            {"name":"hinge","terms":[{"factors":["hold","amount"]}]}
        ],
        "poses":{
            "front":view("tip_front",0),
            "back":view("tip_back",180),
            "once":{"rep":"solid","action":"fold","markers":{"tip":{"part":"arm","anchor":"end"}}}
        },
        "constraints":[{"id":"shift","measure":{"kind":"clip_drift","point":"tip_front"},
            "range":[0,64],"scale":1}]
    }}})
}

#[test]
fn different_view_actions_use_the_logical_clock_and_only_the_loop_wraps() {
    let mut doc = assembly();
    doc.representations.remove("art");
    for (name, duration) in [("short", 100), ("long", 800)] {
        doc.actions.insert(
            name.into(),
            Action {
                beats_ms: vec![0, duration],
                ..Default::default()
            },
        );
    }
    doc.direction_variants.insert(
        "cycle".into(),
        DirectionVariantMap {
            sectors: 4,
            variants: [(0, "short".into()), (2, "long".into())].into(),
        },
    );
    let query: Query = serde_json::from_value(request()).unwrap();
    let report = query.run(&doc, &Policy::default()).unwrap();
    let evidence = &report["evidence"];
    let raw = &evidence["clip_only"]["frames"];
    let measured = &evidence["start"]["frames"];
    assert_eq!(raw[1]["groups"]["front"]["resolved_clip"], "short");
    assert_eq!(raw[1]["groups"]["back"]["resolved_clip"], "long");
    for (i, progress) in [0., 0.25, 0.5, 0., 0.25].into_iter().enumerate() {
        for (signal, group) in [("forward", "front"), ("reverse_view", "back")] {
            assert_eq!(raw[i]["signals"][signal], progress);
            assert_eq!(
                raw[i]["signals"][signal],
                raw[i]["groups"][group]["progress"]
            );
            assert_eq!(measured[i]["groups"][group]["progress"], progress);
        }
    }
    // The logical clip has duration 400, even though this camera's display
    // action is already at its own nominal endpoint at 100 ms.
    assert_eq!(measured[1]["controls"]["turn"], 0.103515625);
    assert_eq!(measured[3]["controls"]["turn"], 0.);
    assert_eq!(measured[4]["controls"]["turn"], 0.103515625);
    assert_eq!(measured[3]["controls"]["hinge"], 1.);
    assert_eq!(measured[4]["controls"]["hinge"], 1.);
    assert_eq!(
        evidence["bindings"][0]["progress_signals"],
        json!(["reverse_view"])
    );

    // Doubling the action duration moves the same phase from 100 to 200 ms.
    doc.actions.get_mut("fold").unwrap().beats_ms = vec![0, 800];
    let slower = query.run(&doc, &Policy::default()).unwrap();
    let after = &slower["evidence"]["start"]["frames"];
    assert_eq!(
        after[2]["controls"]["hinge"],
        measured[1]["controls"]["hinge"]
    );
    assert_eq!(after[1]["controls"]["hinge"], 0.125);
}

#[test]
fn an_alias_cannot_mix_a_parameter_and_the_clip_clock() {
    let mut body = request();
    body["task"]["input"]["signals"]["hold"]["param"] = json!("turn");
    let query: Query = serde_json::from_value(body).unwrap();
    assert!(query.run(&assembly(), &Policy::default()).is_err());
}
