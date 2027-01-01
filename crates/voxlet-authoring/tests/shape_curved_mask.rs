//! A thin region on a circular trajectory can miss both the endpoint chord
//! and every regular quarter-step sample.
use serde_json::{json, Value};
use std::f64::consts::FRAC_PI_8;
use voxlet_authoring::query::Query;
use voxlet_compiler::entity::{Document, AUTHORING_VERSION};

fn measurement(steps: Value) -> Value {
    let doc: Document = serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION, "entity_id":"arc", "parts":{"strip":{"role":"strip"}},
        "params":{"phase":{"kind":"scalar","min":-1,"max":1,"default_value":0}},
        "representations":{"solid":{"kind":"surface","spacing":0.5,"nodes":{"strip":{"patches":{
            "sheet":{"material":{"rgb":[100,110,120]},"shape":{"kind":"points","points":{
                "a":{"pos":[1,0,0],"normal":[0,0,1],"radius":0.5}
            }}}
        }}}}}
    }))
    .unwrap();
    let query: Query = serde_json::from_value(json!({
        "op":"shape_math", "task":{"kind":"deform","input":{
            "target":{"rep":"solid","part":"strip","patch":"sheet","region":{"kind":"all"}},
            "steps":steps,"anchors":["a"],
            "binding":{"param":"phase","end":-1,"segments":1,"tolerance":{"position":0.3}}
        }}
    }))
    .unwrap();
    query.run(&doc, &Default::default()).unwrap()["evidence"].take()
}

#[test]
fn circular_motion_enters_masked_lifts_and_compact_landmarks_between_regular_probes() {
    for sign in [1., -1.] {
        let (y, x) = (sign * FRAC_PI_8 * 0.5).sin_cos();
        let center = [x, y, 0.];
        let rotate =
            json!({"field":{"kind":"rotate","pivot":[0,0,0],"axis":[0,0,1],"degrees":sign*90.}});
        let lift = json!({"kind":"translate","delta":[0,0,16]});
        let local = json!({"kind":"landmarks","radius":0.01,
            "controls":[{"from":center,"to":[x,y,16]}]});
        for step in [
            json!({"field":lift,"mask":{"kind":"ellipsoid","center":center,"radii":[0.01,0.01,0.01]}}),
            json!({"field":lift,"mask":{"kind":"ellipsoid","center":center,"radii":[0.02,0.01,0.01]}}),
            json!({"field":lift,"mask":{"kind":"ramp","from":[x*0.99999,y*0.99999,0],"to":center}}),
            json!({"field":local}),
        ] {
            let report = measurement(json!([rotate, step]));
            // Without the lift, 1−cos(π/4) < 0.3 and one segment suffices.
            // At t=1/8 this point is lifted two full units out of plane.
            assert_eq!(report["sampling"]["sampled_tolerance_met"], false);
            assert!(report["sampled_max_shift"].as_f64().unwrap() > 1.99);
            let witness = &report["sampled_error_witnesses"]["position"];
            assert_eq!(witness["point"], "a");
            assert_eq!(witness["segment"], 1);
            assert!(witness["error"].as_f64().unwrap() > 1.99);
            let t = witness["t"].as_f64().unwrap();
            assert!((t - 0.125).abs() < 0.001);
            assert!((witness["requested_parameter"].as_f64().unwrap() + t).abs() < 1e-10);
            assert_eq!(witness["parameter"].as_f64().unwrap() as f32, (-t) as f32);
        }
    }
}

#[test]
fn neutral_maps_do_not_lose_the_point_at_a_remote_pivot() {
    let pivot = [18_014_398_509_481_984_f64, 0., 0.];
    let report = measurement(json!([
        {"field":{"kind":"rotate","axis":[0,0,1],"pivot":pivot,"degrees":0}},
        {"field":{"kind":"stretch","axis":[0,0,1],"pivot":pivot,"factor":1}},
        {"field":{"kind":"bend","axis":[0,0,1],"toward":[1,0,0],"pivot":pivot,"length":1,"degrees":0}},
        {"field":{"kind":"bend","axis":[0,0,1],"toward":[1,0,0],"pivot":pivot,"length":1,"degrees":0,"preserve_volume":true}}
    ]));
    assert_eq!(report["sampled_max_shift"], 0.);
    assert!(report["sampled_error_witnesses"]["position"].is_null());
}

#[test]
fn strain_reports_include_support_crossings_even_when_the_midpoint_is_rigid() {
    let shift = json!({"kind":"translate","delta":[1,0,0]});
    let report = measurement(json!([
        {"field":shift},
        {"field":shift, "mask":{"kind":"ramp","from":[1.12,0,0],"to":[1.13,0,0]}}
    ]));
    // The source moves through the ramp's midpoint at 1/8. There the
    // axial stretch equals 1 + (1/8) * 1.5 / 0.01. All regular probes
    // see a translation with determinant one.
    let upper = report["sampled_determinant_range"][1].as_f64().unwrap();
    let stretch = &report["worst_tangent_aspect"];
    assert!((upper - 19.75).abs() < 1e-8);
    assert!((stretch["aspect"].as_f64().unwrap() - 19.75).abs() < 1e-8);
    assert!((stretch["t"].as_f64().unwrap() - 0.125).abs() < 1e-8);
}

#[test]
fn an_integral_spatial_period_must_not_change_the_wave() {
    for x in [0., 18_014_398_509_481_984.] {
        let report = measurement(json!([{"field":{
            "kind":"wave","origin":[x,0,0],"axis":[1,0,0],"direction":[0,1,0],
            "amplitude":1,"wavelength":8,"cycles":0.25
        }}]));
        let y = report["anchors"][0]["to"][1].as_f64().unwrap();
        assert!((y + std::f64::consts::SQRT_2).abs() < 1e-9);
    }
}
