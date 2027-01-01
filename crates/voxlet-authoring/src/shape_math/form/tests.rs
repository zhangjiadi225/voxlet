use super::*;
use crate::shape_math::Task;

fn design(stations: Value) -> Request {
    serde_json::from_value(json!({"stations":stations})).unwrap()
}

#[test]
fn free_lengths_keep_their_ratio_between_pins() {
    let r = design(json!([
        {"id":"a","at":-2},{"id":"b","at":1,"to":2},
        {"id":"c","at":2,"length_scale":3},{"id":"d","at":4},
        {"id":"e","at":5,"to":8},{"id":"f","at":11}
    ]));
    let (form, _) = r.design().unwrap();
    // Span [2,8] is allocated as 3:2:1; outer pins stay put.
    let ys: Vec<_> = form.axis.0.iter().map(|p| p.to).collect();
    assert_eq!(ys, [-2., 2., 5., 7., 8., 11.]);
    assert_eq!(r.geometry().unwrap()["stations"][2]["pinned"], false);
    let task: Task = serde_json::from_value(json!({"kind":"form","input":example()})).unwrap();
    let result = task.geometry().unwrap();
    assert_eq!(result["landmarks"][0]["to"], json!([0.56, 1.2]));
}

#[test]
fn analytic_gradient_matches_finite_differences_across_pins_and_tails() {
    let r = design(json!([
        {"id":"a","at":0,"to":-1},
        {"id":"b","at":1,"to":1.5,"scale":[1.5,0.7],"shift":[0.5,-1]},
        {"id":"c","at":3,"to":1.8,"scale":[0.5,1.4]},{"id":"d","at":5}
    ]));
    let (form, _) = r.design().unwrap();
    let map = |p: DVec3| form.axis.slice(p.y).unwrap().map(p).unwrap();
    let mut last = f64::NEG_INFINITY;
    for i in -60..600 {
        let p = DVec3::new(-1.3, i as f64 / 100., 2.1);
        let (q, j) = map(p);
        assert!(q.y > last && j.determinant() > 0.);
        last = q.y;
        for v in [DVec3::X, DVec3::Y, DVec3::Z] {
            let eps = 1e-7;
            let finite = (map(p + v * eps).0 - map(p - v * eps).0) / (2. * eps);
            assert!(
                (finite - j * v).length() < 2e-6,
                "{p} {v} {finite} {:?}",
                j * v
            );
        }
    }
}

#[test]
fn bad_or_unobservable_controls_fail_before_any_edit() {
    for bad in [
        json!([{"id":"a","at":1}]),
        json!([{"id":"a","at":1},{"id":"a","at":2}]),
        json!([{"id":"a","at":1},{"id":"b","at":1}]),
        json!([{"id":"a","at":1},{"id":"b","at":2,"to":0}]),
        json!([{"id":"a","at":1},{"id":"b","at":2,"scale":[1,0]}]),
        json!([{"id":"a","at":1},{"id":"b","at":2,"length_scale":2}]),
        json!([{"id":"a","at":1},{"id":"b","at":2,"length_scale":-1},{"id":"c","at":3}]),
    ] {
        assert!(design(bad).geometry().is_err());
    }
}

#[test]
fn tuning_one_pin_does_not_pop_the_neighboring_shape() {
    for end in [299.99, 300., 300.01] {
        let r = design(json!([{"id":"a","at":0},{"id":"b","at":100,"to":200},
            {"id":"c","at":200,"to":end},{"id":"d","at":400}]));
        let form = r.design().unwrap().0;
        assert!((form.axis.slice(150.).unwrap().height - 250.).abs() <= 0.01);
    }
}

#[test]
fn a_decimal_translation_has_no_internal_stretch() {
    let r = design(json!([{"id":"a","at":0},{"id":"b","at":0.1,"to":0.2},
        {"id":"c","at":0.2,"to":0.3},{"id":"d","at":0.4}]));
    let form = r.design().unwrap().0;
    for h in [0.1, 0.15, 0.2] {
        let band = form.axis.slice(h).unwrap();
        assert!((band.height - h - 0.1).abs() < 1e-15 && (band.slope - 1.).abs() < 1e-15);
    }
}

#[test]
fn untouched_segments_do_not_borrow_vertical_motion() {
    let r = design(json!([{"id":"a","at":0},{"id":"b","at":1,"to":1},{"id":"c","at":2,"to":1.5}]));
    let form = r.design().unwrap().0;
    for h in [0., 0.25, 0.5, 0.9, 1.] {
        let band = form.axis.slice(h).unwrap();
        assert_eq!((band.height, band.slope), (h, 1.));
    }
}

#[test]
fn moving_a_pin_reserves_rigid_bands_before_distributing_free_lengths() {
    let req = design(json!([
        {"id":"top","at":0,"to":2},
        {"id":"a","at":3,"length_scale":2,"shift":[1,2]},
        {"id":"b","at":5,"rigid_from_previous":true,"shift":[1,2]},
        {"id":"c","at":7},
        {"id":"d","at":8,"rigid_from_previous":true},
        {"id":"end","at":10,"to":20}
    ]));
    // 18 new units, of which 3 are reserved; the others split 6:2:2.
    let (form, evidence) = req.design().unwrap();
    assert_eq!(
        form.axis.0.iter().map(|s| s.to).collect::<Vec<_>>(),
        [2., 11., 13., 16., 17., 20.]
    );
    assert_eq!(evidence["stations"][2]["rigid_from_previous"], true);
    for h in [3., 3.2, 4., 4.98, 5., 7., 7.9, 8.] {
        let p = DVec3::new(7., h, 9.);
        let (q, j) = form.axis.slice(h).unwrap().map(p).unwrap();
        let shift = if h < 6. {
            DVec3::new(1., 8., 2.)
        } else {
            DVec3::new(0., 9., 0.)
        };
        assert!((q - p - shift).length() < 1e-12);
        assert_eq!(j, glam::DMat3::IDENTITY);
    }
}

#[test]
fn conflicting_or_unfunded_rigid_bands_are_rejected() {
    for bad in [
        json!([{"id":"a","at":0,"rigid_from_previous":true},{"id":"b","at":2}]),
        json!([{"id":"a","at":0},{"id":"b","at":2,"to":3,"rigid_from_previous":true}]),
        json!([{"id":"a","at":0},{"id":"b","at":2,"rigid_from_previous":true},{"id":"c","at":4,"to":2}]),
        json!([{"id":"a","at":0},{"id":"b","at":2,"rigid_from_previous":true,"scale":[1.1,1]}]),
        json!([{"id":"a","at":0,"shift":[0,2]},{"id":"b","at":2,"rigid_from_previous":true}]),
        json!([{"id":"a","at":0},{"id":"b","at":2,"rigid_from_previous":true,"length_scale":1.5},{"id":"c","at":4}]),
        json!([{"id":"a","at":0},{"id":"b","at":2,"rigid_from_previous":true},{"id":"c","at":4,"length_scale":1.1}]),
    ] {
        assert!(design(bad).geometry().is_err());
    }
}

fn mounted(inner: f64, outer: f64) -> Request {
    let mut req = design(json!([
        {"id":"top","at":0.,"scale":[0.8,0.8]},
        {"id":"middle","at":1.,"to":0.8,"scale":[0.8,0.8]},
        {"id":"bottom","at":2.,"to":1.6,"scale":[0.8,0.8]}]));
    req.attachment = Some(Attachment {
        center: [0., 1., 0.],
        inner,
        outer,
    });
    req
}

#[test]
fn attachment_matches_the_design_and_uses_the_full_gradient_in_transition() {
    let mut req = mounted(0.2, 0.5);
    req.landmarks = vec![
        Landmark {
            id: "inner".into(),
            point: Position::Space([0.1, 1., 0.]),
        },
        Landmark {
            id: "free".into(),
            point: Position::Space([1., 1., 0.]),
        },
    ];
    let (map, report) = req.design().unwrap();
    assert_eq!(report["landmarks"][0]["to"], json!([0.1, 0.8, 0.]));
    assert_eq!(report["landmarks"][1]["to"], json!([0.8, 0.8, 0.]));
    assert_eq!(
        map.map(DVec3::new(0.1, 1., 0.)).unwrap().jacobian,
        glam::DMat3::IDENTITY
    );
    for p in [
        DVec3::new(0.25, 1.1, -0.2),
        DVec3::new(-0.2, 0.85, 0.12),
        DVec3::new(0.4, 1., 0.),
    ] {
        let sample = map.map(p).unwrap();
        assert!(sample.weight > 0. && sample.weight < 1.);
        for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
            let d = axis * 1e-7;
            let derivative = (map.map(p + d).unwrap().point - map.map(p - d).unwrap().point) / 2e-7;
            assert!((derivative - sample.jacobian * axis).length() < 1e-6);
        }
    }
}

#[test]
fn attachment_rejects_a_fold_and_an_unregistered_depth() {
    let mut req = mounted(0.2, 0.201);
    req.landmarks = vec![Landmark {
        id: "bad".into(),
        point: Position::Space([0.2005, 1., 0.]),
    }];
    assert!(req.geometry().unwrap_err().contains("folds"));
    req.landmarks[0].point = Position::Plane([0.2, 1.]);
    assert!(req.geometry().unwrap_err().contains("3D"));
    assert!(mounted(0.2, 0.2).geometry().is_err());
    assert!(mounted(-1., 1.).geometry().is_err());
}
