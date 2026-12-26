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
