use serde_json::{json, Value};
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_8, TAU};
use voxlet_authoring::query::Query;
use voxlet_compiler::entity::{Document, AUTHORING_VERSION};

fn deform(input: &Value) -> Result<Value, String> {
    let doc: Document = serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION,"entity_id":"strip","parts":{"panel":{"role":"panel"}},
        "params":{"phase":{"kind":"scalar","min":0,"max":1,"default_value":0}},
        "representations":{"solid":{"kind":"surface","spacing":0.5,"nodes":{"panel":{"patches":{
            "line":{"material":{"rgb":[100,110,120]},"shape":{"kind":"points","points":{
                "a":{"pos":[1,0,0],"normal":[0,0,1],"radius":0.5},
                "b":{"pos":[2,0,0],"normal":[0,0,1],"radius":0.5}
            }}}
        }}}}}
    }))
    .unwrap();
    let query: Query = serde_json::from_value(json!({
        "op":"shape_math","task":{"kind":"deform","input":input}
    }))
    .unwrap();
    Ok(query.run(&doc, &Default::default())?["evidence"].take())
}

fn step(field: Value) -> Value {
    json!({
        "target":{"rep":"solid","part":"panel","patch":"line","region":{"kind":"all"}},
        "steps":[{"field":field}]
    })
}

fn edge(min_ratio: f64) -> Value {
    json!({"min_ratio":min_ratio,"pairs":[[
        {"patch":"line","point_id":"a"},{"patch":"line","point_id":"b"}
    ]]})
}

#[track_caller]
fn near(actual: &Value, expected: f64) {
    assert!(
        (actual.as_f64().unwrap() - expected).abs() < 1e-6,
        "{actual} != {expected}"
    );
}

#[test]
fn edge_compression_alone_splits_a_quarter_turn() {
    let mut input = step(json!({"kind":"rotate","pivot":[0,0,0],"axis":[0,0,1],"degrees":90}));
    input["binding"] = json!({"param":"phase","end":1,"segments":4,"tolerance":{"position":1}});
    assert_eq!(deform(&input).unwrap()["segments"], 1);

    // The chord midpoint retains cos(45°) of the edge, or cos(22.5°) after splitting.
    input["edge_guard"] = edge(0.85);
    let report = deform(&input).unwrap();
    assert_eq!(report["segments"], 2);
    assert_eq!(report["edge_guard"]["met"], true);
    near(&report["edge_guard"]["minimum"]["ratio"], FRAC_PI_8.cos());
}

#[test]
fn crossing_a_fixed_point_between_samples_blocks_the_edit() {
    let mut input = step(json!({"kind":"translate","delta":[3,0,0]}));
    input["target"]["region"] = json!({"kind":"points","ids":["a"]});
    input["edge_guard"] = edge(0.);
    let report = deform(&input).unwrap();
    let guard = &report["edge_guard"];
    assert_eq!(guard["boundary_links"], 1);
    assert_eq!(guard["met"], false);
    near(&guard["minimum"]["t"], 1. / 3.);
    near(&guard["minimum"]["ratio"], 0.);

    input["name"] = json!("slide");
    assert!(deform(&input).is_err_and(|err| err.contains("edge guard")));
}

#[test]
fn one_wave_cycle_uses_three_spans_and_returns_both_weights_to_zero() {
    let mut input = step(json!({"kind":"wave","origin":[0,0,0],"axis":[0,0,1],
        "direction":[1,0,0],"amplitude":1,"wavelength":8,"cycles":1}));
    input["name"] = json!("wave");
    input["binding"] = json!({"param":"phase","end":1,"segments":3,"tolerance":{"position":2}});
    let report = deform(&input).unwrap();
    assert_eq!(report["segments"], 3);
    assert_eq!(report["targets"], json!(["wave.1", "wave.2"]));
    let ops = report["mutation"]["ops"].as_array().unwrap();
    assert_eq!(ops.len(), 4);
    for (name, peak, sign) in [("wave.1", 1usize, -1.), ("wave.2", 2, 1.)] {
        let target = ops.iter().find(|op| op["name"] == name).unwrap();
        near(
            &target["spec"]["deltas"][0]["pos_delta"][0],
            sign * 3_f64.sqrt() / 2.,
        );
        let driver = ops
            .iter()
            .find(|op| op["spec"]["target"]["target"] == name)
            .unwrap();
        let samples = driver["spec"]["samples"].as_array().unwrap();
        assert_eq!(samples.len(), 4);
        for (i, sample) in samples.iter().enumerate() {
            near(&sample["input"], i as f64 / 3.);
            near(&sample["value"]["value"], if i == peak { 1. } else { 0. });
        }
    }
}

#[test]
fn volume_preserving_bend_transports_the_disc_at_a_quarter_turn() {
    // Radius 4 and inward offset 1.5 give a bent offset of 2 and double the tangent area.
    let mut input = step(json!({"kind":"bend","pivot":[0.5,0,-TAU],"axis":[0,0,1],
        "toward":[1,0,0],"length":TAU,"degrees":90}));
    input["anchors"] = json!(["b"]);
    let plain = deform(&input).unwrap();
    near(&plain["anchors"][0]["jacobian_determinant"], 1. - 1.5 / 4.);

    input["steps"][0]["field"]["preserve_volume"] = json!(true);
    let report = deform(&input).unwrap();
    let b = &report["anchors"][0];
    near(&b["to"][0], 4.5);
    near(&b["to"][2], 2. - TAU);
    near(&b["normal"][0], 1.);
    near(&b["radius"], FRAC_1_SQRT_2);
    near(&b["jacobian_determinant"], 1.);
}

#[test]
fn refitting_a_rotated_triaxial_shell_preserves_radial_thickness() {
    // Cycling the principal axes puts the old Z radius on X. Both layers move by two.
    let mut input = step(json!({"kind":"refit",
        "from":{"center":[0,0,0],"radii":[1,2,3]},
        "to":{"center":[0,1,0],"radii":[1,2,3],"rotation_xyzw":[0.5,0.5,0.5,0.5]}}));
    input["anchors"] = json!(["a", "b"]);
    let report = deform(&input).unwrap();
    let anchors = &report["anchors"];
    near(&anchors[0]["to"][0], 3.);
    near(&anchors[1]["to"][0], 4.);
    near(&anchors[1]["to"][1], 1.);
    near(&anchors[1]["jacobian_determinant"], 4.);
}
