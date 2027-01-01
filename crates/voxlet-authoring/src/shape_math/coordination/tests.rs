//! Authoring requests only. No external artwork or renderer is needed.
use super::*;

fn query(body: Value) -> Result<Value, String> {
    let task = serde_json::from_value::<crate::shape_math::Task>(json!({
        "kind":"coordination","input":body
    }))
    .map_err(|e| e.to_string())?;
    task.geometry()
}

fn witness<'a>(coverage: &'a Value, id: &Value) -> &'a Value {
    coverage["witnesses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| &t["id"] == id)
        .unwrap()
}

#[test]
fn a_joint_tear_is_invisible_in_every_two_control_slice() {
    let mut input = example();
    for (id, a, b) in [
        ("lf", "lift", "fold"),
        ("lr", "lift", "reach"),
        ("fr", "fold", "reach"),
    ] {
        input["probes"][id] = json!({(a):1,(b):1});
    }
    let evidence = query(input).unwrap();
    let log = &evidence["coverage"];
    for id in ["lf", "lr", "fr"] {
        assert_eq!(witness(log, &log["probes"][id])["status"], "satisfied");
    }
    let trial = &log["probes"]["fully_open"];
    assert_eq!(witness(log, trial)["status"], "violated");
    let peak = &log["ranges"][0]["samples"]["max"];
    assert_eq!(&peak["trial"], trial);
    assert!((peak["value"].as_f64().unwrap() - 1.2).abs() < 1e-5);
    assert_eq!(evidence["selected"]["trial"], 0);
    assert_eq!(evidence["continuous_guarantee"], false);
    assert!(evidence["clip_only"].is_null());
}

#[test]
fn a_valid_corner_does_not_prevent_a_small_repair() {
    let mut input = example();
    input["constraints"][0]["range"] = json!([0.01, 3]);
    input["search"] = json!({"axes":true,"fit":128});
    input["proposal_ms"] = json!(0);
    let out = query(input).unwrap();
    assert_eq!(out["selected"]["satisfies_measured"], true);
    let q = &out["selected"]["controls"];
    for key in ["lift", "fold", "reach"] {
        assert!(q[key].as_f64().unwrap() < 0.03);
    }
    let gap = out["selected"]["observation"]["readings"][0]["value"]
        .as_f64()
        .unwrap();
    assert!((0.01..0.0101).contains(&gap));
    assert_eq!(
        out["proposal"]["sheets"][0]["warps"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn polynomial_cross_terms_turn_on_only_during_a_selected_motion_phase() {
    let mut input = example();
    input["times_ms"] = json!([0, 100, 200]);
    input["channels"] = json!([{"name":"fan","terms":[{"factors":["lift","reach"],
        "envelope":[{"ms":0,"value":0},{"ms":200,"value":1}]}]}]);
    input["sheets"][0]["pieces"][0]["controls"][0]["factors"] = json!(["fan"]);
    input["constraints"][0]["times_ms"] = json!([100, 200]);
    input["constraints"][0]["relative"] = json!({"kind":"change","from_ms":0});
    input["constraints"][0]["range"] = json!([0., 0.3]);
    let out = query(input).unwrap();
    let log = &out["coverage"];
    let peak = |i: usize| {
        log["ranges"][i]["samples"]["max"]["value"]
            .as_f64()
            .unwrap()
    };
    assert!((peak(0) - 0.2).abs() < 1e-5);
    assert!((peak(1) - 0.4).abs() < 1e-5);
    let extra = &out["contrasts"]["endpoints"][1]["non_additive_motion"][0];
    assert!((extra["max_displacement"].as_f64().unwrap() - 0.4).abs() < 1e-5);
    assert_eq!(extra["time_ms"], 200);
}

#[test]
fn invalid_domains_are_excluded_and_never_rewrite_the_named_vector() {
    let mut input = example();
    input["limits"] = json!({"mix":{"coefficients":{"lift":1,"fold":1},"range":[0,1]}});
    input["axes"][0]["start"] = json!(0.8);
    input["axes"][1]["start"] = json!(0.2);
    assert!(query(input.clone())
        .unwrap_err()
        .contains("outside control limit mix"));
    input["limits"]["mix"]["tolerance"] = json!(1e-7);
    let out = query(input).unwrap();
    let log = &out["coverage"];
    let t = witness(log, &log["probes"]["fully_open"]);
    assert_eq!(t["status"], "excluded");
    assert_eq!(t["values"], json!([1., 1., 1.]));
    assert!(out["contrasts"]["endpoints"][1]["non_additive_motion"].is_null());
}

#[test]
fn seam_limits_can_prevent_a_forced_weld_from_concealing_a_gap() {
    let mut input = example();
    input["sheets"][0]["seams"] = json!([{"id":"w","points":[
        {"piece":"root","vertex":2},{"piece":"tip","vertex":0}
    ]}]);
    for i in 0..3 {
        input["axes"][i]["start"] = json!(1);
    }
    let mut rules = input["constraints"].as_array().unwrap().clone();
    rules.push(
        json!({"id":"pull","measure":{"kind":"seam","canvas":"joint","seam":"w",
        "field":"max_adjustment"},"range":[0,0.25],"scale":0.1}),
    );
    input["constraints"] = Value::Array(rules);
    input["proposal_ms"] = json!(0);
    let out = query(input).unwrap();
    assert_eq!(out["start"]["status"], "violated");
    assert_eq!(out["start"]["readings"][0]["value"], 0.);
    assert!(out["start"]["readings"][1]["value"].as_f64().unwrap() > 0.59);
    assert!(out["proposal"]["blocked"].is_string());
}

#[test]
fn different_canvases_and_invalid_cross_products_are_rejected() {
    let mut input = example();
    let tip = input["sheets"][0]["pieces"]
        .as_array_mut()
        .unwrap()
        .pop()
        .unwrap();
    input["sheets"]
        .as_array_mut()
        .unwrap()
        .push(json!({"canvas":"another","size":[16,16],"pieces":[tip]}));
    assert!(query(input).unwrap_err().contains("co-registered"));
    let mut input = example();
    input["channels"] = json!([{"name":"echos","terms":[{"factors":["echos"]}]}]);
    assert!(query(input).unwrap_err().contains("earlier channels"));
}

#[test]
fn unknown_angle_and_zero_ratio_denominators_cannot_win_a_fit() {
    let mut input = example();
    input["constraints"] = json!([
        {"id":"hinge","measure":{"kind":"angle","points":["a","a","b"]},"range":[0,90],"scale":1},
        {"id":"width","measure":{"kind":"proportion","points":["a","b","a","a"]},"range":[0.5,2],"scale":1}
    ]);
    input["search"] = json!({"fit":16});
    let out = query(input).unwrap();
    assert_eq!(out["start"]["readings"][0]["unknown"], "zero_arm");
    assert_eq!(out["start"]["readings"][1]["unknown"], "zero_reference");
    assert_eq!(out["fit"]["no_complete_seed"], true);
    assert!(out["selected"].is_null());
}

#[test]
fn a_deliberate_contact_search_does_not_select_a_bad_pose() {
    let mut input = example();
    input["search"] = json!({"seek":{"constraint":"seam","time_ms":0,"target":1.1,"budget":96}});
    let out = query(input).unwrap();
    assert!(out["seek"]["absolute_error"].as_f64().unwrap() < 1e-4);
    assert_eq!(out["seek"]["observation"]["status"], "violated");
    assert_eq!(out["selected"]["same_as_start"], true);
}

#[test]
fn narrow_support_is_probed_even_when_every_stratified_sample_misses() {
    let mut input = example();
    input["channels"] = json!([{"name":"correct","terms":[{"factors":[],"window":{
        "lift":[0.25,0.001],"fold":[0.375,0.001],"reach":[0.875,0.001]
    }}]}]);
    input["sheets"][0]["pieces"][0]["controls"] = json!([{
        "factors":["correct"],"vertices":[2],"translate":[1,0]
    }]);
    input["sheets"][0]["pieces"][1]["controls"] = json!([]);
    input["constraints"][0]["range"] = json!([0.99, 1.01]);
    input["search"] = json!({"strata":128,"fit":16});
    let report = query(input).unwrap();
    let window = &report["coverage"]["windows"][0];
    let first = witness(&report["coverage"], &window["center_probe"]);
    assert_eq!(first["values"], json!([0.25, 0.375, 0.875]));
    assert_eq!(first["status"], "satisfied");
    assert!(window["complete_nonzero_vectors"].as_u64().unwrap() >= 1);
    assert_eq!(report["selected"]["satisfies_measured"], true);
}

#[test]
fn strata_that_contract_to_the_same_boundary_do_not_imply_coverage() {
    let mut input = example();
    input["limits"] =
        json!({"closed":{"coefficients":{"lift":1,"fold":1,"reach":1},"range":[0,0]}});
    input["search"] = json!({"strata":16});
    input["probes"] = json!({});
    let report = query(input).unwrap();
    assert_eq!(report["coverage"]["unique_complete_vectors"], 1);
    assert_eq!(report["contracted_strata"], 16);
}

#[test]
fn compact_pose_response_has_finite_support_and_a_known_midpoint() {
    let mut input = example();
    input["channels"] =
        json!([{"name":"correction","terms":[{"factors":[],"window":{"lift":[0,1]}}]}]);
    input["sheets"][0]["pieces"][0]["controls"][0]["factors"] = json!(["correction"]);
    input["axes"][0]["start"] = json!(0.5);
    let report = query(input).unwrap();
    assert_eq!(
        report["start"]["frames"][0]["controls"]["correction"],
        0.1875
    );
}

#[test]
fn cross_frame_controls_need_one_common_solution() {
    let mut input = example();
    input["times_ms"] = json!([0, 200]);
    input["constraints"] = json!([
        {"id":"still","measure":{"kind":"distance","points":["a","b"]},"range":[0,0.1],"scale":1,"times_ms":[0]},
        {"id":"apart","measure":{"kind":"distance","points":["a","b"]},"range":[1,2],"scale":1,"times_ms":[200]}
    ]);
    input["search"] = json!({"fit":32});
    input["proposal_ms"] = json!(200);
    let report = query(input).unwrap();
    assert_eq!(report["selected"]["satisfies_measured"], false);
    assert!(report["proposal"]["blocked"].is_string());
}

#[test]
fn weighted_centers_use_the_solved_sheet_and_reject_recursive_inputs() {
    let mut input = example();
    input["axes"][0]["start"] = json!(1.);
    input["centroids"] = json!({"center":{"a":3,"b":1}});
    input["constraints"] = json!([{"id":"near","measure":{"kind":"distance","points":["center","a"]},
        "range":[0.099,0.101],"scale":0.01}]);
    let report = query(input.clone()).unwrap();
    assert_eq!(report["bindings"][0]["centroids"], json!(["center"]));
    assert_eq!(report["start"]["status"], "satisfied");
    let position = &report["start"]["frames"][0]["centroids"]["center"];
    assert!((position[0].as_f64().unwrap() - 5.3).abs() < 1e-5);
    input["centroids"]["later"] = json!({"center":1,"a":1});
    assert!(query(input.clone()).is_err());
    input["centroids"] = json!({"center":{"a":0,"b":1}});
    assert!(query(input).is_err());
}

#[test]
fn repeated_unmarked_pieces_have_an_evidence_budget_before_mesh_binding() {
    let mut input = example();
    let piece = input["sheets"][0]["pieces"][0].clone();
    let mut duplicate = piece.clone();
    duplicate["mesh"]["anchors"] = json!([]);
    input["sheets"][0]["pieces"] = json!(vec![duplicate; 256]);
    input["sheets"][0]["pieces"][0] = piece;
    input["sheets"][0]["pieces"][0]["follow"] = json!([{
        "vertices":[0],"points":["missing"],"from_ms":0
    }]);
    input["times_ms"] = json!((0..32).collect::<Vec<_>>());
    assert!(query(input)
        .unwrap_err()
        .contains("piece and follow reports"));
}

#[test]
fn a_reusable_response_drives_two_parts_and_a_downstream_window() {
    let mut input = example();
    input["axes"][0]["start"] = json!(0.25);
    input["channels"] = json!([
        {"name":"base","terms":[{"factors":["lift"]}],"curve":[[0,0],[0.5,1]]},
        {"name":"left","terms":[{"factors":["base","base"]}]},
        {"name":"right","terms":[{"factors":["base"],"window":{"base":[0.5,0.01]}}]}
    ]);
    input["sheets"][0]["pieces"][0]["controls"][0]["factors"] = json!(["left"]);
    input["sheets"][0]["pieces"][1]["controls"][0]["factors"] = json!(["right", "reach"]);
    input["axes"][2]["start"] = json!(1.);
    let out = query(input.clone()).unwrap();
    let controls = &out["start"]["frames"][0]["controls"];
    assert_eq!(controls["base"], 0.5);
    assert_eq!(controls["left"], 0.25);
    assert_eq!(controls["right"], 0.5);
    assert_eq!(out["coverage"]["windows"][0]["center_probe"], 0);
    assert!((out["start"]["readings"][0]["value"].as_f64().unwrap() - 0.3).abs() < 1e-5);
    input["channels"][0]["terms"][0]["factors"] = json!(["right"]);
    assert!(query(input).unwrap_err().contains("earlier channels"));
}

fn geared() -> Value {
    let mut input = example();
    input["limits"] = json!({
        "gear":{"coefficients":{"lift":1,"fold":-8},"range":[0,0],"tolerance":1e-7},
        "fixed":{"coefficients":{"reach":1},"range":[0,0]}
    });
    input["probes"] = json!({"unpaired":{"lift":0.75}});
    input["constraints"][0]["range"] = json!([0.337, 0.338]);
    input["search"] = json!({"fit":64});
    input
}

#[test]
fn geared_axes_move_together_even_if_no_individual_probe_can_move() {
    let out = query(geared()).unwrap();
    assert_eq!(out["free_axes"], json!([0]));
    assert_eq!(out["fit"]["rounds"][0]["variables"], json!([0]));
    let log = &out["coverage"];
    let excluded = witness(log, &log["probes"]["unpaired"]);
    assert_eq!(excluded["values"], json!([0.75, 0., 0.]));
    assert_eq!(excluded["status"], "excluded");
    assert_eq!(out["selected"]["satisfies_measured"], true);
    let q = &out["selected"]["controls"];
    let x = q["lift"].as_f64().unwrap();
    let y = q["fold"].as_f64().unwrap();
    assert!((x - 0.75).abs() < 0.002);
    assert_eq!(x, 8. * y);
    assert_eq!(q["reach"], 0.);
}

#[test]
fn target_a_narrow_window_on_a_dependent_axis() {
    let mut input = geared();
    input["channels"] = json!([{"name":"peak","terms":[
        {"factors":[],"window":{"fold":[0.09375,0.00001]}}
    ]}]);
    input["sheets"][0]["pieces"][0]["controls"][0]["factors"] = json!(["lift", "peak"]);
    let out = query(input).unwrap();
    let coverage = &out["coverage"];
    let window = &coverage["windows"][0];
    let seed = witness(coverage, &window["center_probe"]);
    assert_eq!(seed["values"], json!([0.75, 0.09375, 0.]));
    assert_eq!(seed["status"], "satisfied");
    assert!(window["complete_nonzero_vectors"].as_u64().unwrap() > 0);
}

#[test]
fn cost_guides_which_control_absorbs_a_shared_budget() {
    let mut input = example();
    input["axes"][0]["cost"] = json!(1e6);
    for (i, value) in [0.5, 0.25, 0.25].into_iter().enumerate() {
        input["axes"][i]["start"] = json!(value);
    }
    input["limits"] = json!({"sum":{"coefficients":{"lift":1,"fold":1,"reach":1},
        "range":[1,1],"tolerance":1e-7}});
    input["constraints"] = json!([{"id":"tip","measure":{"kind":"target","point":"b",
        "target":[4.84,5]},"range":[0,0.001],"scale":0.1}]);
    input["search"] = json!({"fit":96});
    let out = query(input).unwrap();
    assert_eq!(out["free_axes"], json!([0, 2]));
    assert_eq!(out["selected"]["satisfies_measured"], true);
    let q = &out["selected"]["controls"];
    assert!((q["lift"].as_f64().unwrap() - 0.5).abs() < 0.00001);
    assert!((q["reach"].as_f64().unwrap() - 0.4).abs() < 0.003);
    assert!((q["fold"].as_f64().unwrap() - 0.1).abs() < 0.003);
}

#[test]
fn cancelling_large_terms_do_not_erase_a_unit_in_a_hard_limit() {
    let mut input = example();
    // Keys are sorted as fold, lift, reach. Straight summation drops lift.
    input["limits"] = json!({"balance":{"coefficients":{
        "fold":18014398509481984.,"lift":1.,"reach":-18014398509481984.
    },"range":[0,0]}});
    input["search"] = json!({});
    let out = query(input).unwrap();
    let log = &out["coverage"];
    assert_eq!(
        witness(log, &log["probes"]["fully_open"])["status"],
        "excluded"
    );
}

#[test]
fn baseline_does_not_inherit_start_values_or_clamp_unknown_controls() {
    let mut input = example();
    for (vector, cause) in [
        (json!({"lift":0,"fold":0}), "every master"),
        (json!({"lift":0,"fold":0,"typo":0}), "expects a master"),
        (json!({"lift":0,"fold":0,"reach":2}), "excluded baseline"),
    ] {
        input["baseline"] = vector;
        assert!(query(input.clone()).unwrap_err().contains(cause));
    }
}

#[test]
fn short_retreat_keeps_room_to_restore_an_unrelated_control() {
    let mut input = example();
    input["probes"] = json!({"overcorrected":{"lift":1,"fold":1,"reach":1}});
    input["axes"][2]["cost"] = json!(100.);
    input["constraints"] = json!([{"id":"only_root","measure":{"kind":"target","point":"a",
        "target":[5.8,5]},"range":[0,0.016],"scale":0.01},
        {"id":"nonzero","measure":{"kind":"proportion","points":["a","b","a","b"]},
         "range":[0.99,1.01],"scale":0.01}
    ]);
    // The coincident start cannot seed a ratio. The only complete seed is
    // far from neutral, and a ray alone cannot remove the irrelevant reach.
    input["search"] = json!({"fit":12});
    let out = query(input).unwrap();
    assert_eq!(out["selected"]["satisfies_measured"], true);
    assert!(out["fit"]["axis_restore_trials"].as_u64().unwrap() > 0);
    assert_eq!(out["selected"]["controls"]["reach"], 0.);
}

fn check_fit_budget(out: &Value) {
    let fit = &out["fit"];
    let rounds: u64 = fit["rounds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["report"]["observations"].as_u64().unwrap())
        .sum();
    let accounted = fit["crossing_trials"].as_array().unwrap().len() as u64
        + fit["intervals"]["observations"].as_u64().unwrap()
        + rounds
        + fit["retreat_trials"].as_u64().unwrap()
        + fit["unused"].as_u64().unwrap();
    assert_eq!(fit["budget"], accounted);
}

#[test]
fn a_short_budget_still_leaves_room_for_each_restart() {
    let mut input = example();
    input["constraints"][0]["range"] = json!([0.01, 0.03]);
    input["search"] = json!({"axes":true,"fit":3,"restarts":2});
    let out = query(input).unwrap();
    check_fit_budget(&out);
    assert!(out["fit"]["crossing_trials"].as_array().unwrap().is_empty());
    assert_eq!(out["fit"]["rounds"].as_array().unwrap().len(), 3);
}

#[test]
fn two_independent_crossings_are_replayed_together_under_one_budget() {
    let mut input = example();
    input.as_object_mut().unwrap().remove("probes");
    input["sheets"][0]["pieces"][0]["controls"][1]["translate"] = json!([0, 0.4]);
    input["limits"] = json!({"fixed":{"coefficients":{"lift":1},"range":[0,0]}});
    input["constraints"] = json!([
        {"id":"dx","measure":{"kind":"offset","points":["b","a"],"axis":[1,0]},
         "range":[0.11,0.13],"scale":0.01},
        {"id":"dy","measure":{"kind":"offset","points":["b","a"],"axis":[0,1]},
         "range":[0.27,0.29],"scale":0.01}
    ]);
    input["search"] = json!({"axes":true,"fit":32});
    let out = query(input).unwrap();
    check_fit_budget(&out);
    let trials = out["fit"]["crossing_trials"].as_array().unwrap();
    assert_eq!(trials.len(), 3);
    let joint = witness(&out["coverage"], &trials[2]);
    assert_eq!(joint["origin"], "joint_crossing");
    assert_eq!(joint["status"], "satisfied");
    assert_eq!(out["selected"]["satisfies_measured"], true);
    assert_eq!(out["selected"]["controls"]["lift"], 0.);
}

#[test]
fn three_master_controls_reach_two_disks_without_prescribed_seeds() {
    let mut input = example();
    input.as_object_mut().unwrap().remove("probes");
    input["sheets"][0]["pieces"][0]["controls"][1]["translate"] = json!([0, 0.4]);
    input["constraints"] = json!([
        {"id":"end_a","measure":{"kind":"target","point":"a","target":[5.2,5.3]},
         "range":[0,0.01],"scale":0.01},
        {"id":"end_b","measure":{"kind":"target","point":"b","target":[4.9,5]},
         "range":[0,0.01],"scale":0.01}
    ]);
    input["search"] = json!({"fit":64});
    let out = query(input).unwrap();
    check_fit_budget(&out);
    assert!(out["fit"]["intervals"]["models"].as_u64().unwrap() > 0);
    assert_eq!(out["selected"]["satisfies_measured"], true);
    let q = &out["selected"]["controls"];
    for (key, target) in [("lift", 0.5), ("fold", 0.75), ("reach", 0.25)] {
        assert!((q[key].as_f64().unwrap() - target).abs() < 0.026);
    }
}
