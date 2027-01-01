//! Explicit controls can define an independent comparison for drawings
//! whose landmarks have no unforced clip equivalent.
use crate::shape_math::coordination::{example, geometry};
use serde_json::{json, Value};

fn run(input: Value) -> Result<Value, String> {
    geometry(&serde_json::from_value(input).unwrap())
}

fn setup() -> Value {
    let mut input = example();
    input["search"] = json!({});
    input["probes"] = json!({});
    input["axes"][0]["start"] = json!(1);
    input["baseline"] = json!({"lift":0, "fold":0, "reach":1});
    input
}

#[test]
fn unchanged_gap_cannot_hide_the_displacement_of_both_pieces() {
    let mut input = setup();
    input["centroids"] = json!({"c":{"a":1,"b":1}});
    input["sheets"][0]["seams"] = json!([{"id":"s","strength":0,"points":[
        {"piece":"root","vertex":2},{"piece":"tip","vertex":0}
    ]}]);
    input["constraints"] = json!([
        {"id":"gap","measure":{"kind":"seam","canvas":"joint","seam":"s","field":"max_gap"},
            "relative":{"kind":"baseline_change"},"range":[-0.001,0.001],"scale":1},
        {"id":"drift","measure":{"kind":"baseline_drift","point":"c"},
            "range":[0,0.1],"scale":1}
    ]);
    let result = run(input).unwrap();
    assert!(result["clip_only"].is_null());
    assert_eq!(result["coverage"]["attempts"], 1);
    assert_eq!(result["start"]["status"], "violated");
    let readings = &result["start"]["readings"];
    assert_eq!(readings[0]["residual"], 0.);
    assert!((readings[1]["value"].as_f64().unwrap() - 0.4).abs() < 1e-5);
    assert_eq!(result["baseline"]["readings"][1]["value"], 0.);
}

#[test]
fn an_explicit_reference_time_freezes_a_different_frame_of_the_baseline() {
    let mut input = setup();
    input["times_ms"] = json!([0, 100]);
    input["baseline"] = json!({"lift":0.25,"fold":0.25,"reach":0.5});
    input["axes"][2]["start"] = json!(0.5);
    input["channels"] = json!([{"name":"rising","terms":[{"factors":["lift"],
        "envelope":[{"ms":0,"value":0},{"ms":100,"value":1}]}]}]);
    input["sheets"][0]["pieces"][0]["controls"][0]["factors"] = json!(["rising"]);
    input["constraints"] = json!([
        {"id":"now","times_ms":[100],"measure":{"kind":"distance","points":["a","b"]},
            "relative":{"kind":"baseline_ratio"},"range":[1.49,1.51],"scale":1},
        {"id":"first","times_ms":[100],"measure":{"kind":"distance","points":["a","b"]},
            "relative":{"kind":"baseline_ratio","from_ms":0},"range":[1.99,2.01],"scale":1}
    ]);
    let out = run(input.clone()).unwrap();
    let rows = &out["start"]["readings"];
    for (i, length) in [0.4, 0.3].into_iter().enumerate() {
        assert!((rows[i]["observed"].as_f64().unwrap() - 0.6).abs() < 1e-5);
        assert!((rows[i]["reference"].as_f64().unwrap() - length).abs() < 1e-5);
        assert_eq!(rows[i]["residual"], 0.);
    }
    input["constraints"][1]["relative"]["from_ms"] = json!(50);
    assert!(run(input).unwrap_err().contains("time 50 ms missing"));
}

#[test]
fn missing_references_and_indeterminate_ratios_never_become_zero_errors() {
    let mut input = setup();
    input["baseline"] = json!({"lift":0,"fold":0,"reach":0});
    input["constraints"][0]["relative"] = json!({"kind":"baseline_ratio"});
    let out = run(input.clone()).unwrap();
    let row = &out["start"]["readings"][0];
    assert_eq!(row["unknown"], "zero_reference");
    assert_eq!(row["reference"], 0.);
    assert!(row["residual"].is_null());
    input["constraints"][0]["measure"] = json!({"kind":"baseline_drift","point":"a"});
    assert!(run(input.clone()).unwrap_err().contains("already uses"));
    input["baseline"] = Value::Null;
    input["constraints"][0]["relative"] = Value::Null;
    assert!(run(input)
        .unwrap_err()
        .contains("needs an explicit baseline"));
}

#[test]
fn a_collapsed_baseline_does_not_substitute_the_valid_start() {
    let mut input = setup();
    // Only the baseline moves the tip onto the opposite vertical edge.
    input["sheets"][0]["pieces"][1]["controls"][0]["translate"] = json!([5, 0]);
    input["constraints"] = json!([
        {"id":"span","measure":{"kind":"distance","points":["a","b"]},
            "relative":{"kind":"baseline_change"},"range":[-1,1],"scale":1},
        {"id":"tip","measure":{"kind":"baseline_drift","point":"b"},
            "range":[0,1],"scale":1}
    ]);
    let out = run(input).unwrap();
    assert_eq!(out["start"]["status"], "unknown");
    let rows = &out["start"]["readings"];
    assert!(rows[0]["observed"].is_number());
    assert!(rows[0]["reference"].is_null());
    assert_eq!(rows[0]["unknown"], "missing_marker");
    assert_eq!(rows[1]["unknown"], "missing_baseline_origin");
    assert!(rows[1]["residual"].is_null());
}
