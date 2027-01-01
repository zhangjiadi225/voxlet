use super::{expand, Document, Task};
use serde_json::json;
use voxlet_compiler::entity::AUTHORING_VERSION;

fn strip() -> Document {
    serde_json::from_value(json!({
        "schema_version":AUTHORING_VERSION,"entity_id":"strip","parts":{"panel":{"role":"panel"}},
        "params":{"phase":{"kind":"scalar","min":-1,"max":1,"default_value":0}},
        "actions":{"raise":{"beats_ms":[0,400],"param_tracks":{"phase":[
            {"ms":0,"value":0},{"ms":400,"value":1}
        ]}}},
        "representations":{"solid":{"kind":"surface","spacing":0.5,"nodes":{"panel":{"patches":{
            "line":{"material":{"rgb":[100,110,120]},"shape":{"kind":"points","points":{
                "a":{"pos":[0,0,0],"normal":[0,0,1],"radius":0.5},
                "b":{"pos":[1,0,0],"normal":[0,0,1],"radius":0.5}
            }}}
        }}}}}
    }))
    .unwrap()
}

fn shift(point: &str, dx: f32, end: f32) -> Task {
    serde_json::from_value(json!({
        "kind":"deform","input":{
            "target":{"rep":"solid","part":"panel","patch":"line","region":{"kind":"points","ids":[point]}},
            "name":point,"steps":[{"field":{"kind":"translate","delta":[dx,0,0]}}],
            "binding":{"param":"phase","end":end,"segments":1},
            "edge_guard":{"min_ratio":0.4,"pairs":[[
                {"patch":"line","point_id":"a"},{"patch":"line","point_id":"b"}
            ]]}
        }
    })).unwrap()
}

#[test]
fn checking_each_side_alone_does_not_rule_out_a_combined_collapse() {
    let doc = strip();
    let tasks = [shift("a", 0.5, 1.), shift("b", -0.5, 1.)];
    for task in &tasks {
        let one = expand(&doc, "base", std::slice::from_ref(task)).unwrap();
        assert_eq!(one.summary[0]["edge_guard"]["minimum"]["ratio"], 0.5);
    }
    let err = expand(&doc, "base", &tasks).err().unwrap();
    assert!(
        err.contains("combined edge guard failed at phase=1"),
        "{err}"
    );
}

#[test]
fn descending_bindings_share_a_breakpoint_and_have_no_matching_positive_key() {
    let doc = strip();
    let tasks = [shift("a", 0.25, -1.), shift("b", -0.25, -0.5)];
    let result = expand(&doc, "base", &tasks).unwrap();
    let entry = &result.summary[0];
    let joint = &entry["combined_edge_guard"];
    assert!(joint["knots"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k["parameter"] == -0.5));
    assert_eq!(joint["report"]["minimum"]["ratio"], 0.5);
    assert_eq!(joint["included_targets"], 2);
    assert_eq!(entry["scope"]["binding"]["keyed_actions"], 1);
    assert_eq!(entry["scope"]["binding"]["actions_toward_end"], 0);
    assert_eq!(entry["scope"]["basis"], "source_only");
}

fn unguarded_shift(point: &str, dx: f32, end: f32) -> Task {
    let mut task = shift(point, dx, end);
    if let Task::Deform { input } = &mut task {
        input.edge_guard = None;
    }
    task
}

#[test]
fn a_held_target_is_still_present_while_its_neighbor_moves() {
    // At phase 0.5 the remaining gap is 0.4375. At 1 it is 0.25.
    let tasks = [shift("a", 0.375, 0.5), unguarded_shift("b", -0.375, 1.)];
    let error = expand(&strip(), "base", &tasks).err().unwrap();
    assert!(
        error.contains("combined edge guard failed at phase=1"),
        "{error}"
    );
}

#[test]
fn two_equal_speeds_can_disagree_on_whether_the_offset_is_active() {
    use voxlet_compiler::{entity::Representation, pipelines::surface::Shape};
    let mut doc = strip();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        unreachable!()
    };
    let node = model.nodes.get_mut("panel").unwrap();
    let Shape::Points { points } = &mut node.patches.get_mut("line").unwrap().shape else {
        unreachable!()
    };
    points.get_mut("b").unwrap().pos[0] = 1. / 1_048_576.;
    // At p=2^-20 the weight p is suppressed, but the weight 2p is not.
    // Both points then lie at zero despite their otherwise equal velocities.
    let tasks = [shift("a", -1., 1.), unguarded_shift("b", -0.5, 0.5)];
    let error = expand(&doc, "base", &tasks).err().unwrap();
    assert!(error.contains("combined edge guard failed"), "{error}");
}

#[test]
fn an_adjacent_scalar_grid_reports_which_pose_cannot_be_represented() {
    let mut doc = strip();
    let p = doc.params.get_mut("phase").unwrap();
    p.min = 32.;
    p.max = 32.0_f32.next_up();
    p.default_value = p.min;
    let mut task = unguarded_shift("a", 1., p.max);
    doc.actions.clear();
    let Task::Deform { input } = &mut task else {
        unreachable!()
    };
    input.name = None;
    let binding = input.binding.as_mut().unwrap();
    binding.segments = 4;
    binding.tolerance = Some(crate::shape_math::Tolerance {
        position: 0.1,
        normal_deg: None,
        radius: None,
    });
    let e = task.on_source(&doc, "base").unwrap();
    assert_eq!(e["sampling"]["parameter_limited_segments"], json!([1]));
    assert_eq!(e["sampling"]["sampled_tolerance_met"], false);
    let peak = &e["sampled_error_witnesses"]["position"];
    assert_eq!(peak["parameter"], 32.);
    assert_eq!(peak["t"], 0.5);
    assert_eq!(peak["error"], 0.5);
}

#[test]
fn a_single_corrective_can_collapse_at_the_last_weight_switch() {
    // Stretch b to length 2^-20 then turn it to face -X. On the last
    // quarter at phase=1-2^-22 the preceding weight of 2^-20 is skipped.
    // (1-2^-20)*(-1-2^-20) rounds to -1, cancelling b's rest position.
    // Neither endpoint of the last chord has zero length.
    let factor = 1. / 1_048_576.;
    let task: Task = serde_json::from_value(json!({
        "kind":"deform","input":{
            "target":{"rep":"solid","part":"panel","patch":"line","region":{"kind":"all"}},
            "steps":[
                {"field":{"kind":"stretch","pivot":[0,0,0],"axis":[1,0,0],"factor":factor}},
                {"field":{"kind":"rotate","pivot":[0,0,0],"axis":[0,0,1],"degrees":180}}
            ],
            "binding":{"param":"phase","end":1,"segments":4},
            "edge_guard":{"pairs":[[
                {"patch":"line","point_id":"a"},{"patch":"line","point_id":"b"}
            ]]}
        }
    }))
    .unwrap();
    let report = task.on_source(&strip(), "base").unwrap();
    let guard = &report["edge_guard"];
    assert_eq!(guard["met"], false);
    assert_eq!(guard["minimum"]["basis"], "sampled_f32");
    assert_eq!(guard["minimum"]["segment"], 4);
    assert!(guard["minimum"]["ratio"].as_f64().unwrap() <= 1e-9);
}

// Preserve the target names and deltas from the same expansion used by
// the editor. Only morph and driver operations are expected in this fixture.
fn install_morphs(
    doc: &mut Document,
    old: super::Expansion,
    combine: voxlet_format::RigDriverCombine,
) {
    use voxlet_compiler::entity::{Change, Representation};
    for edit in old.changes.into_iter().flat_map(|m| m.ops) {
        match edit.change {
            Change::UpsertMorphTarget { name, spec } => {
                let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap()
                else {
                    unreachable!()
                };
                model.morph_targets.insert(name, spec);
            }
            Change::UpsertDriver {
                driver_id,
                mut spec,
            } => {
                spec.combine = combine;
                doc.drivers.insert(driver_id, spec);
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn an_additive_driver_only_excludes_links_it_can_move() {
    use crate::shape_math::Endpoint;
    use voxlet_compiler::{entity::Representation, pipelines::surface::Shape};
    use voxlet_format::RigDriverCombine;

    let mut doc = strip();
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        unreachable!()
    };
    let node = model.nodes.get_mut("panel").unwrap();
    let Shape::Points { points } = &mut node.patches.get_mut("line").unwrap().shape else {
        unreachable!()
    };
    let mut c = points["a"].clone();
    c.pos[1] = 1.;
    points.insert("c".into(), c);

    // Simulate an existing, independently authored driver on the same part.
    let old = expand(&doc, "base", &[unguarded_shift("c", 0.125, 1.)]).unwrap();
    install_morphs(
        &mut doc,
        old,
        RigDriverCombine::Additive {
            order: 0,
            clamp: None,
        },
    );
    let mut a = shift("a", 0.5, 1.);
    let Task::Deform { input } = &mut a else {
        unreachable!()
    };
    let pairs = input.edge_guard.as_mut().unwrap().pairs.as_mut().unwrap();
    let endpoint = |id: &str| Endpoint {
        patch: "line".into(),
        point_id: id.into(),
    };
    pairs.push([endpoint("a"), endpoint("c")]);
    let single = expand(&doc, "base", std::slice::from_ref(&a)).unwrap();
    let joint = &single.summary[0]["combined_edge_guard"];
    assert_eq!(joint["excluded_drivers"], 1);
    assert_eq!(joint["unresolved_links"], 1);
    assert_eq!(joint["report"]["links"], 1);
    assert_eq!(joint["complete_for_scalar"], false);
    let error = expand(&doc, "base", &[a, unguarded_shift("b", -0.5, 1.)])
        .err()
        .unwrap();
    assert!(error.contains("combined edge guard failed"), "{error}");
}

fn two_axes(b: [f32; 3], first: f32, second: [f64; 3]) -> Document {
    use voxlet_compiler::{entity::Representation, pipelines::surface::Shape};
    let mut doc = strip();
    let extra = doc.params["phase"].clone();
    doc.params.insert("fold".into(), extra);
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        unreachable!()
    };
    let node = model.nodes.get_mut("panel").unwrap();
    let Shape::Points { points } = &mut node.patches.get_mut("line").unwrap().shape else {
        unreachable!()
    };
    points.get_mut("b").unwrap().pos = b;
    let mut other = unguarded_shift("b", -1., 1.);
    let Task::Deform { input } = &mut other else {
        unreachable!()
    };
    input.binding.as_mut().unwrap().param = "fold".into();
    input.steps[0].field = crate::shape_math::Field::Translate { delta: second };
    let changes = expand(&doc, "base", &[unguarded_shift("a", first, 1.), other]).unwrap();
    install_morphs(
        &mut doc,
        changes,
        voxlet_format::RigDriverCombine::Exclusive,
    );
    doc
}

fn sweep(x: [f32; 2], y: [f32; 2]) -> Task {
    serde_json::from_value(json!({
        "kind":"coupling","input":{
            "target":{"rep":"solid","part":"panel","patch":"line","region":{"kind":"all"}},
            "axes":[{"param":"phase","range":x},{"param":"fold","range":y}],
            "edge_guard":{"min_ratio":0.3,"pairs":[[
                {"patch":"line","point_id":"a"},{"patch":"line","point_id":"b"}
            ]]}
        }
    }))
    .unwrap()
}

#[test]
fn independent_parameters_can_collide_off_the_diagonal() {
    // Edge (1-2u, 1-4v). Sweeping u=v gives a minimum ratio sqrt(0.1),
    // and checking the corners alone gives 1. Both exceed the chosen 0.3.
    let doc = two_axes([1., 1., 0.], 2., [0., -4., 0.]);
    let full = sweep([0., 1.], [0., 1.]).on_source(&doc, "base").unwrap();
    assert_eq!(full["status"], "sampled_violation");
    assert_eq!(full["joint_links"], 1);
    assert_eq!(full["varying_joint_links"], 1);
    assert_eq!(full["sampled"]["minimum"]["parameters"], json!([0.5, 0.25]));
    assert_eq!(full["sampled"]["minimum"]["ratio"], 0.);
    let options = full["tuning"]["options"].as_array().unwrap();
    assert_eq!(options.len(), 4);
    for option in options {
        let axis = option["axis"].as_u64().unwrap() as usize;
        let distance = option["delta"].as_f64().unwrap().abs();
        let expected = 0.3 * 2f64.sqrt() / [2., 4.][axis];
        assert!((distance - expected).abs() < 1e-6);
        assert_eq!(option["parameters"][1 - axis], [0.5, 0.25][1 - axis]);
        assert!(option["ratio"].as_f64().unwrap() >= 0.3);
        assert_eq!(option["violating_resolved_links"], 0);
    }
    let short = sweep([0., 0.25], [0., 1.]).on_source(&doc, "base").unwrap();
    assert_eq!(short["status"], "no_violation_sampled");
    let ratio = short["model"]["minimum"]["ratio"].as_f64().unwrap();
    assert!((ratio - 0.5 / 2f64.sqrt()).abs() < 1e-10);
}

#[test]
fn parallel_offsets_still_have_a_boundary_minimum() {
    let doc = two_axes([1., 0., 0.], 0.75, [-0.5, 0., 0.]);
    let e = sweep([0., 1.], [0., 1.]).on_source(&doc, "base").unwrap();
    assert_eq!(e["status"], "sampled_violation");
    assert_eq!(e["sampled"]["minimum"]["ratio"], 0.);
    assert!(sweep([0.5, 0.5], [0., 1.]).on_source(&doc, "base").is_err());
}

#[test]
fn adjacent_values_do_not_create_an_unreachable_midpoint() {
    let mut doc = two_axes([1., 0., 0.], 2., [0., 1., 0.]);
    // An interval across the final two floats of a legal track has no
    // interior even when the line between its endpoint vectors crosses zero.
    let p = doc.params.get_mut("phase").unwrap();
    let driver = doc.drivers.get_mut("solid.a.weight").unwrap();
    // Put the adjacent pair at a large value where the driver interpolation
    // span is above its 1e-6 minimum.
    let start = 32_f32;
    let end = start.next_up();
    p.max = end;
    driver.samples[0].input = start;
    driver.samples[1].input = end;
    let e = sweep([start, end], [0., 1.])
        .on_source(&doc, "base")
        .unwrap();
    assert_eq!(e["status"], "no_violation_sampled");
    assert!(e["model"]["minimum"]["ratio"].as_f64().unwrap() >= 1.);
}

#[test]
fn inactive_axes_do_not_imply_measured_joint_motion() {
    let doc = two_axes([1., 1., 0.], 2., [0., -4., 0.]);
    let rest = sweep([-1., 0.], [-1., 0.]).on_source(&doc, "base").unwrap();
    assert_eq!(rest["status"], "no_joint_variation");
    assert_eq!(rest["joint_links"], 1);
    assert_eq!(rest["varying_joint_links"], 0);
}

#[test]
fn tuning_rechecks_neighboring_edges_before_offering_a_nearby_value() {
    use crate::shape_math::Endpoint;
    use voxlet_compiler::{entity::Representation, pipelines::surface::Shape};
    // A=(2u,0), B=(1,v). Fixing AB at the nearest u values of 0.35
    // and 0.65 would put A almost on C or D. The ends remain feasible.
    let mut doc = two_axes([1., 0., 0.], 2., [0., 1., 0.]);
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        unreachable!()
    };
    let node = model.nodes.get_mut("panel").unwrap();
    let Shape::Points { points } = &mut node.patches.get_mut("line").unwrap().shape else {
        unreachable!()
    };
    let mut query = sweep([0., 1.], [0., 0.01]);
    let Task::Coupling { input } = &mut query else {
        unreachable!()
    };
    let pairs = input.edge_guard.pairs.as_mut().unwrap();
    let endpoint = |id: &str| Endpoint {
        patch: "line".into(),
        point_id: id.into(),
    };
    for (name, x) in [("c", 0.7), ("d", 1.3)] {
        let mut c = points["a"].clone();
        c.pos = [x, 0.01, 0.];
        points.insert(name.into(), c);
        pairs.push([endpoint("a"), endpoint(name)]);
    }
    let report = query.on_source(&doc, "base").unwrap();
    assert_eq!(report["sampled"]["minimum"]["ratio"], 0.);
    let options = report["tuning"]["options"].as_array().unwrap();
    assert_eq!(options.len(), 2);
    for (i, option) in options.iter().enumerate() {
        assert_eq!(option["axis"], 0);
        assert_eq!(option["parameters"][0], i as f64);
        assert_eq!(option["violating_resolved_links"], 0);
    }
}

#[test]
fn upper_bound_tuning_keeps_the_other_input_fixed() {
    let doc = two_axes([1., 0., 0.], -2., [1., 0., 0.]);
    let mut task = sweep([0., 1.], [0., 1.]);
    let Task::Coupling { input } = &mut task else {
        unreachable!()
    };
    input.edge_guard.max_ratio = Some(2.5);
    let result = task.on_source(&doc, "base").unwrap();
    assert_eq!(result["sampled"]["maximum"]["ratio"], 4.);
    assert_eq!(result["tuning"]["extremum"], "maximum");
    // The other input alone can remove at most one unit of extension.
    let options = result["tuning"]["options"].as_array().unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0]["axis"], 0);
    assert_eq!(options[0]["parameters"][1], 1.);
    assert!((options[0]["parameters"][0].as_f64().unwrap() - 0.25).abs() < 1e-6);
    assert!(options[0]["ratio"].as_f64().unwrap() <= 2.5);
}

#[test]
fn a_continuous_minimum_between_scalar_values_is_only_a_model_risk() {
    // Four scalar steps sample x offsets 0, 0.75, 1.5, 2.25 and 3.
    // The continuous zero at 1/3 is not a possible input.
    let mut doc = two_axes([1., 0., 0.], 3., [0., 1., 0.]);
    let start = 32_f32;
    let end = start.next_up().next_up().next_up().next_up();
    doc.params.get_mut("phase").unwrap().max = end;
    let driver = doc.drivers.get_mut("solid.a.weight").unwrap();
    driver.samples[0].input = start;
    driver.samples[1].input = end;
    let mut task = sweep([start, end], [0., 1.]);
    let Task::Coupling { input } = &mut task else {
        unreachable!()
    };
    input.edge_guard.min_ratio = Some(0.1);
    let report = task.on_source(&doc, "base").unwrap();
    assert_eq!(report["status"], "model_risk");
    assert_eq!(report["sampled"]["minimum"]["ratio"], 0.25);
    assert!(report["model"]["minimum"]["ratio"].as_f64().unwrap() < 1e-12);
    assert!(report["tuning"].is_null());
}

#[test]
fn an_unsupported_mover_cannot_certify_a_pair_or_generate_tuning() {
    let mut doc = two_axes([1., 1., 0.], 2., [0., -4., 0.]);
    doc.drivers.get_mut("solid.a.weight").unwrap().combine =
        voxlet_format::RigDriverCombine::Additive {
            order: 0,
            clamp: None,
        };
    let report = sweep([0., 1.], [0., 1.]).on_source(&doc, "base").unwrap();
    assert_eq!(report["status"], "unresolved");
    assert_eq!(report["unresolved_links"], 1);
    assert_eq!(report["links"], 0);
    assert!(report["sampled"]["minimum"].is_null());
    assert!(report["tuning"].is_null());
}

#[test]
fn neither_axis_alone_can_restore_the_requested_fraction() {
    // R=1-(u+v)/2. At (1,1) neither axis alone can reach 0.6.
    // Returning both toward (0,0) reaches the boundary near (0.4,0.4).
    let doc = two_axes([1., 0., 0.], 0.5, [-0.5, 0., 0.]);
    let mut task = sweep([0., 1.], [0., 1.]);
    let Task::Coupling { input } = &mut task else {
        unreachable!()
    };
    input.edge_guard.min_ratio = Some(0.6);
    let report = task.on_source(&doc, "base").unwrap();
    let tune = &report["tuning"];
    assert_eq!(tune["options"], json!([]));
    assert_eq!(tune["joint"]["status"], "sampled");
    let choice = &tune["joint"]["option"];
    for i in 0..2 {
        assert!((choice["parameters"][i].as_f64().unwrap() - 0.4).abs() < 1e-6);
    }
    assert!(choice["ratio"].as_f64().unwrap() >= 0.6);
    assert_eq!(choice["violating_resolved_links"], 0);
}

#[test]
fn a_third_input_is_flagged_on_the_edge_it_can_move() {
    let mut doc = two_axes([1., 1., 0.], 2., [0., -4., 0.]);
    let extra = doc.params["phase"].clone();
    doc.params.insert("third".into(), extra);
    let mut task = unguarded_shift("a", 0.125, 1.);
    let Task::Deform { input } = &mut task else {
        unreachable!()
    };
    input.name = Some("extra".into());
    input.binding.as_mut().unwrap().param = "third".into();
    let changes = expand(&doc, "base", &[task]).unwrap();
    install_morphs(
        &mut doc,
        changes,
        voxlet_format::RigDriverCombine::Exclusive,
    );
    let short = sweep([0., 0.25], [0., 1.]).on_source(&doc, "base").unwrap();
    assert_eq!(short["status"], "other_drivers_present");
    assert_eq!(short["other_morph_links"], 1);
    assert_eq!(short["first_other_morph_link"][0]["point_id"], "a");
    assert_eq!(short["model"]["minimum"]["affected_by_other_drivers"], true);
    let full = sweep([0., 1.], [0., 1.]).on_source(&doc, "base").unwrap();
    assert_eq!(full["status"], "sampled_violation");
    assert_eq!(
        full["sampled"]["minimum"]["affected_by_other_drivers"],
        true
    );
}
