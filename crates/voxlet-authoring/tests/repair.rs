use serde_json::json;
use voxlet_authoring::guard::{Mutation, Policy, Status};
use voxlet_compiler::entity::Document;

fn fixture() -> (Document, Policy) {
    (
        serde_json::from_str(include_str!(
            "../../../examples/authoring/inspector/entity.json"
        ))
        .unwrap(),
        serde_json::from_str(include_str!(
            "../../../examples/authoring/inspector/checks.json"
        ))
        .unwrap(),
    )
}

fn shift(ops: serde_json::Value) -> Mutation {
    serde_json::from_value(json!({"rep":"front","ops":[ops]})).unwrap()
}

#[test]
fn repairs_only_the_bad_frame_axis_and_joint_and_preserves_the_policy() {
    let (source, policy) = fixture();
    let damage = vec![
        shift(
            json!({"op":"shift_layer","part":"hand.r","action":"wave.r","beat":3,"delta_px":[2,0]}),
        ),
        serde_json::from_value(json!({"rep":"solid","ops":[
            {"op":"move_patch","part":"shaft.r","patch":"pin","delta":[0.4,0,0]},
            {"op":"angle","part":"forearm.r","action":"wave.r","beat":3,"degrees":55}
        ]}))
        .unwrap(),
    ];
    let broken = policy.trial(&source, &damage).unwrap();
    assert!(!broken.eligible);
    for (key, c) in &broken.before.checks {
        if c.status != Status::Pass {
            panic!("{key} {:?}", c.evidence);
        }
    }
    let limited = policy.repair(&broken.candidate, 1).unwrap();
    assert!(!limited.eligible);
    assert_eq!(limited.stop, "budget_exhausted");
    let fixed = policy.repair(&broken.candidate, 8).unwrap();
    let failures: Vec<_> = fixed
        .after
        .checks
        .iter()
        .filter(|(_, v)| v.status != Status::Pass)
        .map(|(k, v)| (k, v.error))
        .collect();
    assert!(fixed.eligible, "{failures:?} {:?}", fixed.attempts);
    assert_eq!(fixed.before.policy_id, fixed.after.policy_id);
    assert_eq!(fixed.mutations.len(), 3);
    assert!(fixed
        .attempts
        .iter()
        .any(|a| !a.improved && a.reason.contains("limit")));
    let value = |report: &voxlet_authoring::guard::Report, k: &str, field: &str| {
        report.checks[k].evidence[field].as_f64().unwrap()
    };
    assert!((value(&fixed.before, "wrist", "distance") - 2.).abs() < 1e-4);
    assert!(value(&fixed.after, "wrist", "distance") < 0.5);
    assert!((value(&fixed.before, "axle", "design_gap") - 0.2).abs() < 1e-4);
    assert!((value(&fixed.after, "axle", "design_gap") - 0.6).abs() < 1e-4);
    assert_eq!(value(&fixed.after, "axle", "blocked_rays"), 0.);
    assert_eq!(fixed.before.revision, broken.candidate.revision().unwrap());
}

#[test]
fn reuse_untouched_package_and_reject_sacrificing_a_cycle() {
    let (source, policy) = fixture();
    let changed = shift(
        json!({"op":"shift_layer","part":"hand.l","action":"wave.r","beat":5,"delta_px":[1,0]}),
    );
    let trial = policy.trial(&source, &[changed]).unwrap();
    assert!(trial.eligible);
    assert_ne!(
        trial.before.artifacts["front"],
        trial.after.artifacts["front"]
    );
    assert_eq!(
        trial.before.artifacts["solid"],
        trial.after.artifacts["solid"]
    );
    let one =
        shift(json!({"op":"angle","part":"forearm.r","action":"wave.r","beat":7,"degrees":0}));
    let failed = policy.trial(&source, &[one]).unwrap();
    assert!(!failed.eligible);
    assert_eq!(failed.after.checks["front_motion"].status, Status::Fail);
    assert_eq!(failed.after.checks["solid_motion"].status, Status::Fail);
    assert!(!policy.repair(&failed.candidate, 2).unwrap().eligible);
}

#[test]
fn a_sampled_minimum_updates_only_a_real_key_and_never_renumbers_a_beat() {
    let source: Document = serde_json::from_value(json!({
        "schema_version":2,"entity_id":"hinge",
        "parts":{"arm":{"role":"pivot"},"tip":{"role":"tip","parent":"arm"},"stop":{"role":"stop"}},
        "actions":{"lift":{"beats_ms":[0,100,200,300,400],"angles_deg":{"arm":[0,0,0,0,0]}}},
        "representations":{"model":{"kind":"surface","spacing":0.5,"nodes":{
            "arm":{"axis":[0,0,1]},"tip":{"offset":[3,0,0],"patches":{
                "plate":{"material":{"rgb":[2,8,80]},"shape":{"kind":"plane","size":[2,2]}}}},
            "stop":{"offset":[0,3,0]}
        }}}
    }))
    .unwrap();
    let rule = json!({"rep":"model","kind":"separation","action":"lift",
        "a":{"part":"tip"},"b":{"part":"stop"},"minimum":0.25,
        "search":[{"part":"arm","deltas_deg":[-90]}]});
    let mut fixed = rule.clone();
    fixed["beat"] = json!(3);
    let policy: Policy =
        serde_json::from_value(json!({"rules":{"range":rule,"fixed":fixed}})).unwrap();
    let insert = |degrees: i32| {
        serde_json::from_value::<Mutation>(json!({
            "rep":"model","ops":[{"op":"insert_key","action":"lift","part":"arm",
            "key":{"ms":250,"deg":degrees}}]
        }))
        .unwrap()
    };
    let trial = policy.trial(&source, &[insert(90)]).unwrap();
    assert!(!trial.eligible);
    let fixed = &trial.after.checks["fixed"];
    assert_eq!(fixed.status, Status::Pass);
    assert_eq!(fixed.evidence["time_ms"], 300);
    assert_eq!(fixed.evidence["beat"], 3);
    let failure = &trial.after.checks["range"];
    assert_eq!(failure.status, Status::Fail);
    assert_eq!(failure.evidence["time_ms"], 250);
    assert!(failure.evidence.get("beat").is_none());
    assert_eq!(failure.evidence["source_keys"], json!(["arm"]));
    let repair = policy.repair(&trial.candidate, 1).unwrap();
    assert!(repair.eligible);
    let edit = serde_json::to_value(&repair.mutations[0].ops[0]).unwrap();
    assert_eq!(edit["op"], "update_key");
    assert_eq!(edit["key"]["ms"], 250);
    assert_eq!(
        repair.candidate.actions["lift"].beats_ms,
        [0, 100, 200, 300, 400]
    );

    // With a 180 degree turn the arm meets the stop only in the
    // interior of a segment. Neither neighbour may be moved implicitly.
    let between = policy.trial(&source, &[insert(180)]).unwrap();
    let finding = &between.after.checks["range"];
    assert_eq!(finding.status, Status::Fail);
    assert_eq!(finding.evidence["extra"], true);
    let suggestion = &finding.evidence["suggested_insertions"][0];
    assert_eq!(suggestion["op"], "insert_key");
    assert!(matches!(suggestion["key"]["ms"].as_u64(), Some(225 | 275)));
    assert!(!finding.retryable && finding.allowed_edits.is_empty());
    let repair = policy.repair(&between.candidate, 1).unwrap();
    assert!(!repair.eligible && repair.attempts.is_empty());

    // Removal creates a collision at the former key (72 degrees), outside
    // both the surviving source times and their regular midpoints.
    let mut value = serde_json::to_value(&source).unwrap();
    value["actions"]["lift"]["angles_deg"]["arm"] = json!([0, 0, 0, 120, 0]);
    value["representations"]["model"]["nodes"]["stop"]["offset"] = json!([0.927051, 2.85317, 0]);
    let initial: Document = serde_json::from_value(value).unwrap();
    let safe = initial
        .edited(
            "model",
            &[serde_json::from_value(json!({
                "op":"insert_key","part":"arm","action":"lift","key":{"ms":260,"deg":0}
            }))
            .unwrap()],
        )
        .unwrap();
    let deletion = policy
        .trial(
            &safe,
            &[serde_json::from_value(json!({
                "rep":"model","ops":[{"op":"remove_key","action":"lift","part":"arm","ms":260}]
            }))
            .unwrap()],
        )
        .unwrap();
    assert!(deletion.before.passed() && deletion.after.passed());
    assert!(!deletion.eligible);
    let extra = &deletion.tracks[0].supplemental_checks["range"];
    assert_eq!(extra.status, Status::Fail);
    assert_eq!(extra.evidence["time_ms"], 260);
}
