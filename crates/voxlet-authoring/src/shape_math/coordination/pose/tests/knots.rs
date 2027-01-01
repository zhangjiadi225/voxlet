use super::{assembly, axes, prepare, view_fixture, Group, Worlds};
use serde_json::json;
use voxlet_format::RigDriverSampleValue;

#[test]
fn only_the_affected_chain_splits_at_a_narrow_right_knot() {
    let mut doc = assembly();
    let key = 5e-7_f32;
    doc.drivers.get_mut("arm_turn").unwrap().samples[1].input = key;
    let product = doc.compile("solid").unwrap();
    let mut worlds = Worlds::default();
    for (marker, moves) in [
        (json!({"part":"arm","anchor":"end"}), true),
        (json!({"part":"base"}), false),
    ] {
        let group: Group = serde_json::from_value(json!({
            "rep":"solid","action":"fold","markers":{"tip":marker}
        }))
        .unwrap();
        let mut p = prepare(&group, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
        let before = p
            .observe(0, Some(&[0., key.next_down(), 0., 0.]), &mut worlds)
            .unwrap();
        let at = p.observe(0, Some(&[0., key, 0., 0.]), &mut worlds).unwrap();
        let after = p
            .observe(0, Some(&[0., key.next_up(), 0., 0.]), &mut worlds)
            .unwrap();
        let jump = before.points["tip"].unwrap()[0] - at.points["tip"].unwrap()[0];
        assert_eq!(jump > 1.4, moves);
        assert_eq!(before.branch != at.branch, moves);
        assert_eq!(at.branch, after.branch);
        assert_eq!(
            p.parameter_knots()
                .any(|k| k.axis == 1 && k.input == key && k.narrow_right && !k.discrete),
            moves
        );
    }
}

#[test]
fn a_view_driver_uses_its_measured_azimuth_when_the_morph_remains_active() {
    let (mut doc, group) = view_fixture();
    let driver = doc.drivers.get_mut("expand").unwrap();
    driver.samples[0].input = -5e-7;
    driver.samples[0].value = RigDriverSampleValue::Scalar { value: 0.25 };
    driver.samples[1].input = 0.;
    let voxlet_compiler::entity::DriverInputSpec::ViewAzimuthDeg { transition_deg, .. } =
        &mut driver.input
    else {
        panic!("missing view driver");
    };
    *transition_deg = 10.;
    let product = doc.compile("solid").unwrap();
    let mut worlds = Worlds::default();
    let mut p = prepare(&group, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
    let front = p.observe(0, None, &mut worlds).unwrap();
    let before = p
        .observe(0, Some(&[0.0001, 0., 0., 0.]), &mut worlds)
        .unwrap();
    assert_eq!(front.view_azimuth_deg["expand"], Some(0.));
    assert!(before.view_azimuth_deg["expand"].unwrap() < -5e-7);
    assert!(!front.has_uncovered() && !before.has_uncovered());
    assert!(front.active_position_morphs["arm"]["out"] > 0.);
    assert!(before.active_position_morphs["arm"]["out"] > 0.);
    assert_ne!(before.branch, front.branch);
    assert!(p.parameter_knots().all(|k| !k.narrow_right));
}

#[test]
fn visibility_uses_real_step_state_instead_of_a_spurious_interpolation_cut() {
    let mut doc = assembly();
    doc.drivers.insert(
        "show".into(),
        serde_json::from_value(json!({
            "scope":"actor_shared","input":{"kind":"param","param":"turn"},
            "target":{"kind":"part_visibility","part":"arm"},
            "samples":[{"input":0,"value":{"kind":"bool","value":true}},
                       {"input":0.0000005,"value":{"kind":"bool","value":false}}]
        }))
        .unwrap(),
    );
    let product = doc.compile("solid").unwrap();
    let mut worlds = Worlds::default();
    let group: Group = serde_json::from_value(json!({
        "rep":"solid","action":"fold","markers":{"tip":{"part":"arm","anchor":"end"}}
    }))
    .unwrap();
    let mut p = prepare(&group, &axes(), &doc, &product, &[0], &mut worlds).unwrap();
    let key = 5e-7_f32;
    let before = p
        .observe(0, Some(&[key.next_down(), 0., 0., 0.]), &mut worlds)
        .unwrap();
    let at = p.observe(0, Some(&[key, 0., 0., 0.]), &mut worlds).unwrap();
    assert!(before.points["tip"].is_some());
    assert!(at.points["tip"].is_none());
    assert_ne!(before.branch, at.branch);
    assert!(p
        .parameter_knots()
        .any(|k| k.axis == 0 && k.input == key && k.discrete && !k.narrow_right));
}
